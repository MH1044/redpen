//! Redpen's desktop shell: a thin Tauri layer that owns the tray, the windows and the hotkeys,
//! and turns commands into calls into `redpen-core` (docs/ARCHITECTURE.md §3). The logic worth
//! testing here is the publik API module (`publik.rs`, with `status.rs` and `resolver.rs`), the
//! hotkey rules (`hotkeys.rs`) and the settings commands, all written Tauri-free so tests drive
//! them with fakes. The web view never holds a key and never touches the filesystem on its own.
//!
//! - Module 00: the tray icon and `--smoke`, which exits 0 as soon as the interface reports
//!   ready, or 1 after twenty seconds.
//! - Module 03: the publik commands, the status in `status.json` and the tray's balance line,
//!   `GET /wallet` at start only while publik API is chosen and set up, and the built-app
//!   self-test that `main` runs first ([`startup_self_test`]).
//! - Module 06: the check shortcut (`tauri-plugin-global-shortcut`, registered from Rust only),
//!   the popup, Settings and welcome windows ([`windows`]), the session and settings commands,
//!   and the tray's Open Settings and Pause Redpen. `--measure-popup` times the shortcut's path
//!   on Windows ([`measure`]).
//! - Module 07: the capture of the desktop Redpen runs on ([`current_platform`]): X11 or Wayland
//!   on Linux, where the check shortcut is bound through the desktop portal on Wayland; settings
//!   start from the platform's defaults.
//! - Module 08: the personal dictionary (`dictionary.json`, [`commands::dictionary`]), read at
//!   start so the checker knows its words, and the style preset a rewrite takes.
//! - Module 09: the plagiarism check ([`commands::plagiarism`]): which web search a check uses,
//!   the search consent, the report, Open, Copy link and Copy citation.
//! - Module 10: start at sign-in ([`autostart`], opt-in), the update check ([`updates`]: one
//!   request at start and every 24 hours, never in a development build or a smoke run) with
//!   its tray item, and the About screen's list ([`commands::about`]).
//! - Module 11 (ADR-0011): in a build with an app token and outside `--smoke`, Redpen opens with
//!   Sign in with publik ([`gate`]) before any window of its own and before the shortcut
//!   registers, with the tray's signed-out menu; once the gate passes, start-up goes on as
//!   before ([`gate::start_redpen`]) and usage counting starts (`publik::UsageCounter`). Sign
//!   out returns to the gate ([`return_to_gate`]). A build without a token has no gate and
//!   counts nothing.

pub mod autostart;
pub mod commands;
pub mod gate;
pub mod hotkeys;
pub mod measure;
pub mod proof;
pub mod publik;
pub mod resolver;
pub mod status;
pub mod tray;
pub mod updates;
pub mod windows;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

use redpen_core::clock::{Clock, Sleeper, SystemClock, TokioSleeper};
use redpen_core::flow::Sessions;
use redpen_core::net::{
    HttpRequest, HttpResponse, HttpTransport, ReqwestTransport, TransportError,
};
use redpen_core::platform::{Capture, Platform, detect_platform};
use redpen_core::provider::{AiClient, PrivacyOptions};
use redpen_core::store::{Db, Settings};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, Wry};

use commands::CommandError;
use commands::dictionary::DictionaryService;
use commands::plagiarism::SearchService;
use commands::settings::SettingsService;
use gate::{GATE_VIEW_EVENT, GateService, GateStep, StartUpHost};
use publik::{PublikOptions, PublikService, PublikView, SharedSettings, UsageCounter};
use resolver::RedpenResolver;
use status::{PublikStatusSink, StatusStore};

/// How long `--smoke` waits for the interface before giving up.
const SMOKE_TIMEOUT: Duration = Duration::from_secs(20);

/// The event the interface hears when the publik status changes (docs/ARCHITECTURE.md §5).
pub const STATUS_EVENT: &str = "status://publik";

/// How the app was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The tray app.
    Normal,
    /// `--smoke`: exit 0 once the interface reports ready. No welcome window, nothing saved.
    Smoke,
}

/// Whether the app runs as a launch smoke test.
struct Smoke(bool);

/// What the commands share.
pub struct AppState {
    /// The publik commands.
    pub publik: Arc<PublikService>,
    /// The provider for chat calls.
    pub resolver: Arc<RedpenResolver>,
    /// The one chat client, its status sink reading publik API's headers.
    pub ai: Arc<AiClient>,
    /// The popup's sessions: the captured texts, in memory only.
    pub sessions: Arc<Sessions>,
    /// Settings, the hotkeys and the own key.
    pub settings: Arc<SettingsService>,
    /// The personal dictionary (`dictionary.json`), whose words the checker knows.
    pub dictionary: Arc<DictionaryService>,
    /// Which web search a plagiarism check uses, and the searches themselves.
    pub search: Arc<SearchService>,
    /// The clock (this month's usage).
    pub clock: Arc<dyn Clock>,
    /// Sign in with publik at start-up (module 11).
    pub gate: Arc<GateService>,
    /// Usage counting (module 11): the Settings switch and the events.
    pub usage: Arc<UsageCounter>,
    /// Whether this run has the sign-in gate: a build with an app token, outside `--smoke`.
    pub gated: bool,
    /// Whether Redpen is past the gate (always, in a run without one); usage counting sends
    /// only while it is.
    pub(crate) signed_in: Arc<AtomicBool>,
    /// Whether what happens once per launch after start-up has happened (the welcome window,
    /// the update check, usage counting).
    pub(crate) started: AtomicBool,
    /// A press of the shortcut is still capturing.
    pub(crate) capturing: AtomicBool,
}

/// The tray, kept so the pause state and the balance line can change.
struct TrayState(Arc<tray::Tray<Wry>>);

/// The newer release the update check found, kept so the tray item can open its page.
#[derive(Default)]
struct UpdateState(Mutex<Option<updates::UpdateInfo>>);

/// Called by the interface once it has rendered (`app/src/ipc.ts`).
#[tauri::command]
fn ui_ready(app: AppHandle, smoke: State<'_, Smoke>) {
    if smoke.0 {
        println!("redpen-app --smoke: the interface reported ready");
        app.exit(0);
    }
}

// ---------------------------------------------------------------------------------------------
// Start-up.

/// The production transport (reqwest with rustls), built on first use so a start that sends
/// nothing never loads the TLS set-up.
pub struct ProductionTransport {
    inner: OnceLock<Result<ReqwestTransport, TransportError>>,
}

/// The transport the app and the self-test use.
pub fn production_transport() -> ProductionTransport {
    ProductionTransport {
        inner: OnceLock::new(),
    }
}

#[async_trait::async_trait]
impl HttpTransport for ProductionTransport {
    async fn send(&self, req: HttpRequest) -> Result<HttpResponse, TransportError> {
        match self.inner.get_or_init(ReqwestTransport::new) {
            Ok(t) => t.send(req).await,
            Err(e) => Err(e.clone()),
        }
    }
}

/// The built-app self-test hook, the first thing `main` runs (contract §3, test 18): `None`
/// unless `flag` (`PUBLIK_SELF_TEST`) is set to something; otherwise runs
/// [`publik::self_test`] on a current-thread runtime and returns its one line. Nothing else is
/// started: no window, no tray, no hotkey.
pub fn startup_self_test(flag: Option<OsString>, t: &dyn HttpTransport) -> Option<String> {
    let flag = flag?;
    if flag.is_empty() {
        return None;
    }
    // A thread of its own, so the hook works whether or not the caller is inside a runtime.
    let line = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map(|rt| rt.block_on(publik::self_test(t, publik::APP_VERSION)))
                    .ok()
            })
            .join()
            .ok()
            .flatten()
    });
    Some(line.unwrap_or_else(|| "publik self-test: failed: the self-test could not run.".into()))
}

/// The folder name under the operating system's config and data folders.
fn app_folder() -> &'static str {
    if cfg!(windows) { "Redpen" } else { "redpen" }
}

/// The config and data directories (docs/ARCHITECTURE.md §4).
fn app_dirs(app: &AppHandle) -> (PathBuf, PathBuf) {
    let path = app.path();
    let fallback = || PathBuf::from(".");
    (
        path.config_dir()
            .unwrap_or_else(|_| fallback())
            .join(app_folder()),
        path.local_data_dir()
            .unwrap_or_else(|_| fallback())
            .join(app_folder()),
    )
}

/// The desktop Redpen runs on: Windows, or Linux with X11 or Wayland, told from the session's
/// environment.
pub fn current_platform() -> Platform {
    detect_platform(&redpen_os::SystemEnv)
}

/// The capture of this desktop: Windows (module 05), Linux X11 or Wayland (module 07); none
/// on any other system, where the shortcut says so instead of capturing
/// ([`commands::session::CAPTURE_UNAVAILABLE`]).
pub fn system_capture() -> Arc<dyn Capture> {
    #[cfg(windows)]
    {
        Arc::new(redpen_os::WindowsCapture::new())
    }
    #[cfg(target_os = "linux")]
    {
        redpen_os::linux::capture_for(current_platform())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Arc::new(NoCapture)
    }
}

/// Whether the accessibility bus answers, asked when Settings opens: without it Redpen cannot
/// tell password fields apart on Linux X11, and Settings → Privacy says so. Always true where
/// the question does not arise.
fn accessibility_probe() -> Arc<dyn Fn() -> bool + Send + Sync> {
    #[cfg(target_os = "linux")]
    {
        Arc::new(redpen_os::linux::accessibility_reachable)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Arc::new(|| true)
    }
}

/// What registers the check shortcut: the desktop portal on Wayland, where no app may grab a
/// key combination itself; the global-shortcut plugin everywhere else.
fn check_registrar(app: &AppHandle, platform: Platform) -> Arc<dyn hotkeys::HotkeyRegistrar> {
    #[cfg(target_os = "linux")]
    if platform == Platform::LinuxWayland {
        let pressed = app.clone();
        let on_press: Arc<dyn Fn() + Send + Sync> =
            Arc::new(move || commands::session::on_check_shortcut(&pressed));
        return Arc::new(hotkeys::PortalRegistrar::new(Box::new(move |trigger| {
            redpen_os::linux::bind_check_shortcut(trigger, on_press.clone())
                .map(|bound| Box::new(bound) as hotkeys::Binding)
                .map_err(|e| e.kind().to_string())
        })));
    }
    let _ = platform;
    Arc::new(hotkeys::PluginRegistrar::new(app.clone()))
}

/// The capture where there is none. It is never reached: no session opens without a capture,
/// and Accept, Copy and Undo need one.
#[cfg(not(any(windows, target_os = "linux")))]
struct NoCapture;

#[cfg(not(any(windows, target_os = "linux")))]
impl Capture for NoCapture {
    fn can_type(&self) -> bool {
        false
    }
    fn foreground(
        &self,
    ) -> Result<redpen_core::platform::Foreground, redpen_core::platform::CaptureError> {
        Err(redpen_core::platform::CaptureError::NothingCopied)
    }
    fn inspect(
        &self,
        _w: &redpen_core::platform::WindowRef,
    ) -> Result<Option<redpen_core::platform::Foreground>, redpen_core::platform::CaptureError>
    {
        Ok(None)
    }
    fn modifiers_down(&self) -> bool {
        false
    }
    fn read_selection(
        &self,
        _timeout: Duration,
    ) -> Result<String, redpen_core::platform::CaptureError> {
        Err(redpen_core::platform::CaptureError::NothingCopied)
    }
    fn focus(
        &self,
        _w: &redpen_core::platform::WindowRef,
    ) -> Result<bool, redpen_core::platform::CaptureError> {
        Ok(false)
    }
    fn paste(
        &self,
        _text: &str,
        _restore_delay: Duration,
    ) -> Result<(), redpen_core::platform::CaptureError> {
        Err(redpen_core::platform::CaptureError::WindowGone)
    }
    fn send_undo(&self) -> Result<(), redpen_core::platform::CaptureError> {
        Err(redpen_core::platform::CaptureError::WindowGone)
    }
    fn set_clipboard_text(&self, _text: &str) -> Result<(), redpen_core::platform::CaptureError> {
        Err(redpen_core::platform::CaptureError::ClipboardBusy)
    }
}

/// Builds the shared state over the production transport, with `registrar` for the hotkeys and
/// the defaults of `platform` for settings the file does not hold. `smoke`: a launch smoke run,
/// which has no sign-in gate.
fn app_state(
    config_dir: &Path,
    data_dir: &Path,
    registrar: Arc<dyn hotkeys::HotkeyRegistrar>,
    platform: Platform,
    autostart: Arc<dyn autostart::Autostart>,
    smoke: bool,
) -> AppState {
    let transport: Arc<dyn HttpTransport> = Arc::new(production_transport());
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let sleeper: Arc<dyn Sleeper> = Arc::new(TokioSleeper);
    let loaded = Settings::load_for_platform(config_dir, platform, None).unwrap_or_else(|_| {
        tracing::warn!("settings.json could not be read; the defaults are used");
        Settings::for_platform(platform, None)
    });
    let privacy = PrivacyOptions::from(&loaded.privacy);
    let settings: SharedSettings = Arc::new(RwLock::new(loaded));
    let options = PublikOptions::current();
    // The last run's status only while publik API is still set up on this computer.
    let status = Arc::new(if options.resolve(None).credential().is_some() {
        StatusStore::load(data_dir, clock.clone())
    } else {
        StatusStore::new(data_dir, clock.clone())
    });
    let db = Db::open(data_dir).unwrap_or_else(|_| {
        tracing::warn!("redpen.db could not be opened; answers are kept in memory");
        Db::open_in_memory().expect("an in-memory database opens")
    });
    let ai = Arc::new(AiClient::new(
        transport.clone(),
        db,
        clock.clone(),
        sleeper.clone(),
        Arc::new(PublikStatusSink::new(status.clone())),
    ));
    ai.set_privacy(privacy);
    let resolver = Arc::new(RedpenResolver::new(
        settings.clone(),
        config_dir.to_path_buf(),
        options.clone(),
        status.clone(),
    ));
    let sessions = Arc::new(Sessions::new(
        system_capture(),
        ai.clone(),
        resolver.clone(),
        clock.clone(),
        sleeper.clone(),
    ));
    // Read before the checker is first built, so the first popup already knows the words.
    let dictionary = Arc::new(DictionaryService::new(
        config_dir,
        sessions.clone(),
        clock.clone(),
    ));
    let settings_service = SettingsService::new(
        settings.clone(),
        config_dir,
        registrar,
        Arc::from(hotkeys::system_layout()),
    )
    .with_ai(ai.clone())
    .with_desktop(platform, accessibility_probe())
    .with_autostart(autostart);
    let gated = !smoke && options.app_token.is_some();
    let gate = Arc::new(GateService::new(
        transport.clone(),
        options.clone(),
        status.clone(),
    ));
    let usage = Arc::new(UsageCounter::new(
        transport.clone(),
        sleeper.clone(),
        clock.clone(),
        options.clone(),
        publik::publik_dir(),
    ));
    let publik = Arc::new(PublikService::new(
        transport.clone(),
        options,
        config_dir.to_path_buf(),
        settings.clone(),
        status,
    ));
    let search = SearchService::new(
        transport,
        sleeper,
        config_dir.to_path_buf(),
        settings,
        publik.clone(),
    );
    AppState {
        publik,
        resolver,
        ai,
        sessions,
        settings: Arc::new(settings_service),
        dictionary,
        search: Arc::new(search),
        clock,
        gate,
        usage,
        gated,
        signed_in: Arc::new(AtomicBool::new(!gated)),
        started: AtomicBool::new(false),
        capturing: AtomicBool::new(false),
    }
}

/// Builds Harper for `settings` in the background, so the next popup is quick.
pub fn warm_checker(state: &AppState, settings: Settings) {
    let sessions = state.sessions.clone();
    tauri::async_runtime::spawn_blocking(move || sessions.warm(&settings));
}

/// Pause Redpen (`paused`) or resume: the hotkeys, `ui.paused` and the tray.
pub fn set_paused(app: &AppHandle, paused: bool) -> Result<Settings, CommandError> {
    let state = app.state::<AppState>();
    let result = state.settings.set_paused(paused);
    show_paused(app, state.settings.get().ui.paused);
    result
}

/// The tray's pause tick and icon for `paused`.
pub fn show_paused(app: &AppHandle, paused: bool) {
    if let Some(tray) = app.try_state::<TrayState>() {
        tray.0.show_paused(paused);
    }
}

/// What a tray menu item does.
fn on_tray_item(app: &AppHandle, id: &str) {
    match id {
        tray::SETTINGS_ID => {
            let target = windows::SettingsTarget::new("general", None);
            if windows::open_settings(app, &target).is_err() {
                tracing::warn!("Settings could not be opened");
            }
        }
        tray::PAUSE_ID => {
            let paused = app.state::<AppState>().settings.get().ui.paused;
            if let Err(e) = set_paused(app, !paused) {
                tracing::warn!(error = e.kind().unwrap_or("unknown"), "pause failed");
            }
        }
        tray::UPDATE_ID => open_release_page(app),
        tray::SIGN_IN_ID => show_gate(app),
        tray::QUIT_ID => app.exit(0),
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// Sign in with publik (module 11).

/// Shows the gate window (made again if it was closed), from a task so no event handler waits
/// on a new window.
fn show_gate(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        if windows::open_gate(&handle).is_err() {
            tracing::warn!("the gate window could not be opened");
        }
    });
}

/// A run of the gate from step 1 (at start, and Retry); when it passes, Redpen starts.
pub fn spawn_gate(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let gate = handle.state::<AppState>().gate.clone();
        if gate.run().await == Some(GateStep::Passed) {
            pass_gate(&handle);
        }
    });
}

/// **Sign in with publik**: publik's sign-in page in the sign-in window, a child of the gate
/// window. When the window has gone (it reached `/embed/done`, or the person closed it), the
/// gate reads `GET /wallet` again.
pub fn open_gate_sign_in(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(url) = state.gate.begin_sign_in() else {
        return;
    };
    let parent = app.get_webview_window(windows::GATE);
    let handle = app.clone();
    let on_closed = move || {
        tauri::async_runtime::spawn(async move {
            let gate = handle.state::<AppState>().gate.clone();
            if gate.after_sign_in().await == Some(GateStep::Passed) {
                pass_gate(&handle);
            }
        });
    };
    if windows::open_sign_in(
        app,
        &url,
        &state.publik.base_url(),
        parent.as_ref(),
        on_closed,
    )
    .is_err()
    {
        tracing::warn!("the sign-in window could not be opened");
        state.gate.sign_in_not_opened();
    }
}

/// The gate has passed: its windows close and Redpen starts.
fn pass_gate(app: &AppHandle) {
    let host = DesktopStartUp(app.clone());
    host.close_window(windows::SIGN_IN);
    host.close_window(windows::GATE);
    if gate::start_redpen(&host).is_err() {
        tracing::warn!("Redpen could not start after signing in");
    }
}

/// Sign out of publik, in a run with the gate: Redpen's windows close, the shortcut is let go
/// of, the tray shows the signed-out menu, and the gate shows again from step 1.
pub fn return_to_gate(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.signed_in.store(false, Ordering::SeqCst);
    state.gate.signed_out();
    state.settings.stop();
    state.sessions.close_all();
    if let Some(tray) = app.try_state::<TrayState>() {
        tray.0.show_signed_out(app);
    }
    show_gate(app);
    for label in [
        windows::POPUP,
        windows::SETTINGS,
        windows::WELCOME,
        windows::SIGN_IN,
    ] {
        windows::close_window(app, label);
    }
    spawn_gate(app);
}

/// Usage counting for the rest of the run: `app_opened` now, then `active_session` every 30
/// minutes, nothing while signed out.
fn spawn_usage_counting(app: &AppHandle) {
    let state = app.state::<AppState>();
    let usage = state.usage.clone();
    let signed_in = state.signed_in.clone();
    tauri::async_runtime::spawn(async move {
        let now = move || signed_in.load(Ordering::SeqCst);
        usage.keep_counting(None, &now).await;
    });
}

/// Start-up's desktop ([`gate::StartUpHost`]): the real windows, the check shortcut, the tray.
struct DesktopStartUp(AppHandle);

impl gate::StartUpHost for DesktopStartUp {
    fn open_window(&self, label: &str) -> Result<(), String> {
        let app = &self.0;
        let opened = match label {
            windows::GATE => windows::open_gate(app),
            windows::POPUP if app.get_webview_window(windows::POPUP).is_some() => Ok(()),
            windows::POPUP => windows::create_popup(app).map(|_| ()),
            windows::WELCOME => windows::open_welcome(app),
            _ => return Err(format!("no window {label} opens at start")),
        };
        opened.map_err(|e| e.to_string())
    }

    fn close_window(&self, label: &str) {
        windows::close_window(&self.0, label);
    }

    /// The check shortcut, unless Redpen was paused when it last ran. A refusal (another app
    /// holds the combination) is shown in Settings → General.
    fn register_shortcut(&self) {
        let state = self.0.state::<AppState>();
        if let Err(e) = state.settings.start() {
            tracing::info!(error = e.kind(), "the check shortcut was not registered");
        }
    }

    /// The full tray menu and the checker made ready; once per launch the wallet read of a
    /// build without a token, the welcome window on the first start, the update check and
    /// usage counting.
    fn started(&self) {
        let app = &self.0;
        let state = app.state::<AppState>();
        let smoke = app.state::<Smoke>().0;
        let settings = state.settings.get();
        state.signed_in.store(true, Ordering::SeqCst);
        if state.gated
            && let Some(tray) = app.try_state::<TrayState>()
        {
            let use_line = tray::use_label(state.publik.status().current().as_ref());
            tray.0.show_signed_in(app, use_line, settings.ui.paused);
        }
        warm_checker(&state, settings.clone());
        if state.started.swap(true, Ordering::SeqCst) {
            return;
        }
        if !state.gated {
            let publik = state.publik.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(Err(e)) = publik.refresh_at_start().await {
                    tracing::info!(error = e.kind(), "the start-up wallet refresh failed");
                }
            });
        }
        if !smoke && windows::shows_welcome(&settings) {
            if self.open_window(windows::WELCOME).is_err() {
                tracing::warn!("the welcome window could not be opened");
            }
            if state.settings.mark_welcomed().is_err() {
                tracing::warn!("the welcome window could not be marked as shown");
            }
        }
        if smoke {
            arm_smoke_timeout();
        } else {
            // A smoke run sends nothing and changes nothing on the computer; neither does a
            // development build, whose program is not the installed one.
            if !cfg!(debug_assertions) {
                state.settings.sync_autostart();
            }
            spawn_update_check(app);
            if state.gated {
                spawn_usage_counting(app);
            }
        }
    }
}

/// The tray's "Redpen 0.5.0 is available": the release page, handed to the system browser.
/// Nothing is downloaded. The address is the one the update check accepted (`https` on
/// `github.com`).
fn open_release_page(app: &AppHandle) {
    let url = app
        .state::<UpdateState>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|update| update.url.clone());
    if let Some(url) = url
        && commands::publik::browser::open(&url).is_err()
    {
        tracing::warn!("the system browser could not be started");
    }
}

/// Keeps what the update check found and shows it in the tray.
fn show_update(app: &AppHandle, update: updates::UpdateInfo) {
    let label = updates::tray_label(&update.version);
    *app.state::<UpdateState>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(update);
    if let Some(tray) = app.try_state::<TrayState>() {
        tray.0.show_update(app, label);
    }
    tracing::info!("update_available");
}

/// The update check, at start and every 24 hours while "Check for updates" is on. A
/// development build sends nothing.
fn spawn_update_check(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let transport = production_transport();
        let enabled = {
            let handle = handle.clone();
            move || handle.state::<AppState>().settings.get().ui.update_check
        };
        let found = {
            let handle = handle.clone();
            move |update| show_update(&handle, update)
        };
        updates::keep_checking(
            &transport,
            &TokioSleeper,
            &updates::current_version(),
            cfg!(debug_assertions),
            enabled,
            found,
        )
        .await;
    });
}

/// Builds and runs the app. The process ends when Quit is chosen or, in [`Mode::Smoke`], when
/// the interface reports ready.
pub fn run(mode: Mode) {
    let smoke = mode == Mode::Smoke;
    let shortcuts = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                commands::session::on_check_shortcut(app);
            }
        })
        .build();
    let app = tauri::Builder::default()
        .plugin(shortcuts)
        // Start at sign-in is switched from Rust only (`autostart.rs`); the windows get no
        // permission for it.
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("Redpen")
                .build(),
        )
        .manage(Smoke(smoke))
        .manage(UpdateState::default())
        .invoke_handler(tauri::generate_handler![
            ui_ready,
            commands::publik::consent_info,
            commands::publik::publik_connect,
            commands::publik::publik_disconnect,
            commands::publik::publik_refresh,
            commands::publik::provider_status,
            commands::publik::open_account_link,
            commands::publik::set_providers,
            commands::session::session_get,
            commands::session::apply_fix,
            commands::session::rewrite,
            commands::session::accept,
            commands::session::copy_result,
            commands::session::undo_last_replace,
            commands::session::close_session,
            commands::dictionary::dictionary_list,
            commands::dictionary::dictionary_add,
            commands::dictionary::dictionary_remove,
            commands::dictionary::dictionary_import,
            commands::dictionary::dictionary_export,
            commands::dictionary::add_to_dictionary,
            commands::settings::settings_get,
            commands::settings::settings_update,
            commands::settings::own_key_save,
            commands::settings::own_key_clear,
            commands::settings::search_key_save,
            commands::settings::search_key_clear,
            commands::settings::provider_test,
            commands::settings::local_models,
            commands::settings::usage_month,
            commands::settings::sent_log_list,
            commands::settings::sent_log_clear,
            commands::settings::cache_clear,
            commands::settings::app_pause,
            commands::settings::open_settings,
            commands::settings::welcome_done,
            commands::plagiarism::plagiarism_check,
            commands::plagiarism::plagiarism_retry_failed,
            commands::plagiarism::plagiarism_cancel,
            commands::plagiarism::search_consent_info,
            commands::plagiarism::search_choose,
            commands::plagiarism::copy_citation,
            commands::plagiarism::copy_link,
            commands::plagiarism::open_result,
            commands::about::about_info,
            commands::gate::gate_view,
            commands::gate::gate_sign_in,
            commands::gate::gate_retry,
            commands::gate::quit_app,
            commands::settings::usage_counting_get,
            commands::settings::usage_counting_set,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let (config_dir, data_dir) = app_dirs(&handle);
            let platform = current_platform();
            let registrar = check_registrar(&handle, platform);
            // Managed before any window opens, so the first command a window sends finds it.
            let autostart = Arc::new(autostart::PluginAutostart::new(handle.clone()));
            app.manage(app_state(
                &config_dir,
                &data_dir,
                registrar,
                platform,
                autostart,
                smoke,
            ));
            let state = app.state::<AppState>();
            let settings = state.settings.get();

            // While signed out the tray offers only Sign in with publik and Quit Redpen.
            let status = state.publik.status().clone();
            let signed_in = (!state.gated).then(|| {
                (
                    tray::use_label(status.current().as_ref()),
                    settings.ui.paused,
                )
            });
            let tray = Arc::new(tray::Tray::build(&handle, signed_in, on_tray_item)?);
            let listener_tray = tray.clone();
            let listener_handle = handle.clone();
            status.subscribe(Box::new(move |current| {
                listener_tray.show_use(&listener_handle, tray::use_label(current));
                // What a window hears: no key and no amount of money (module 11).
                let view = current.map(PublikView::from);
                if listener_handle.emit(STATUS_EVENT, view).is_err() {
                    tracing::warn!("the publik status event could not be sent");
                }
            }));
            app.manage(TrayState(tray));
            let ai = state.ai.clone();
            tauri::async_runtime::spawn(async move { ai.keep_sweeping().await });

            if state.gated {
                // Sign in with publik before any window of Redpen's own and before the
                // shortcut registers; start-up goes on once the gate passes.
                let gate_handle = handle.clone();
                state.gate.subscribe(Box::new(move |view| {
                    if gate_handle
                        .emit_to(windows::GATE, GATE_VIEW_EVENT, view)
                        .is_err()
                    {
                        tracing::warn!("the gate event could not be sent");
                    }
                }));
                let gate = state.gate.clone();
                let host = DesktopStartUp(handle.clone());
                tauri::async_runtime::spawn(async move {
                    if gate::start_up_with(&gate, true, &host).await.is_err() {
                        tracing::warn!("the sign-in gate could not be shown");
                    }
                });
            } else {
                gate::start_redpen(&DesktopStartUp(handle.clone()))
                    .map_err(Box::<dyn std::error::Error>::from)?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Redpen could not start");

    app.run(|_app, event| {
        // A tray app keeps running when its windows close; only Quit (or the smoke test) ends it.
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
}

/// Ends a smoke run with exit code 1 if the interface never reports ready.
fn arm_smoke_timeout() {
    std::thread::spawn(|| {
        std::thread::sleep(SMOKE_TIMEOUT);
        eprintln!(
            "redpen-app --smoke: the interface did not report ready within {} s",
            SMOKE_TIMEOUT.as_secs()
        );
        std::process::exit(1);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use redpen_core::net::FakeTransport;

    #[test]
    fn the_self_test_never_runs_without_the_flag() {
        let fake = FakeTransport::scripted(Vec::new());
        assert_eq!(startup_self_test(None, &fake), None);
        assert_eq!(startup_self_test(Some(OsString::new()), &fake), None);
        assert!(fake.requests_seen().is_empty());
    }

    #[test]
    fn the_folders_are_named_as_the_architecture_says() {
        assert_eq!(
            app_folder(),
            if cfg!(windows) { "Redpen" } else { "redpen" }
        );
    }

    #[test]
    fn the_production_transport_loads_nothing_until_a_request() {
        let t = production_transport();
        assert!(t.inner.get().is_none());
    }
}
