//! Module 07 tests in the core (docs/modules/07-capture-linux.md, Acceptance tests 2 to 7), with
//! fakes, on every operating system. A test named `tNN_…` covers bullet NN, `e_…` an error path
//! the Scope introduces, and `s_…` a Scope bullet or a Design note the numbered list leaves
//! implicit. Bullet 1 is the real X11 test in `crates/redpen-os/tests/07_linux.rs`; bullet 8 is
//! the `verify` job on `ubuntu-latest`, which compiles that file with the Linux capture.
//! Bullets 2 to 4 also keep invariants 3 and 4 (docs/ARCHITECTURE.md §7) on Linux.
//!
//! Expected values come from the spec (its Scope, Interfaces and Design notes), from
//! docs/ARCHITECTURE.md §4 and §8, and from the fixtures' construction;
//! `tests/cases/07-capture-linux/REFERENCE.md` lists them. Nothing here is taken from Redpen's own
//! output.

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use redpen_core::clock::{FakeClock, FakeSleeper};
use redpen_core::flow::deliver::{Delivered, deliver};
use redpen_core::flow::rewrite::capture_session;
use redpen_core::flow::session::Sessions;
use redpen_core::net::FakeTransport;
use redpen_core::platform::linux::{
    Accessibility, DEFAULT_BLOCKLIST_LINUX, LINUX_PASSWORD_NOTE, LinuxFacts, PASSWORD_ROLE,
    PORTAL_UNAVAILABLE, WAYLAND_COPY_FIRST, WAYLAND_ON_CLIPBOARD, foreground_from_facts,
    portal_trigger, process_name,
};
use redpen_core::platform::{
    Capture, CaptureCall, CaptureError, Env, FakeCapture, FakeEnv, Foreground, Platform, Point,
    WindowRef, check_allowed, default_blocklist, default_hotkeys, detect_platform, platform_for,
    privacy_note,
};
use redpen_core::provider::{AiClient, FixedResolver, NoopStatusSink, ResolvedProvider};
use redpen_core::store::settings::DEFAULT_BLOCKLIST;
use redpen_core::store::{Db, Settings};
use serde::Serialize;
use serde_json::{Value, json};

// ---------------------------------------------------------------------------------------------
// The spec's strings, written out here so a changed constant fails a test.

const MSG_COPY_FIRST: &str = "On Wayland, copy the text first (Ctrl+C), then press the shortcut.";
const MSG_ON_CLIPBOARD: &str =
    "On Wayland, Redpen can't type into other apps. The text is on your clipboard: press Ctrl+V.";
const MSG_PASSWORD_NOTE: &str = "On Linux, Redpen can't always detect password fields. Keep your password manager in the blocklist.";
const MSG_PORTAL: &str =
    "This desktop doesn't offer global shortcuts to apps, so the check shortcut is off.";
const MSG_PASSWORD: &str = "Redpen doesn't read or type into password fields.";
const MSG_BLOCKLISTED: &str = "Redpen is turned off for this app (Settings → Privacy).";

/// The Scope's default Linux blocklist.
const LINUX_LIST: [&str; 4] = ["1password", "bitwarden", "keepassxc", "seahorse"];
/// docs/ARCHITECTURE.md §4: the Windows list, unchanged by this module.
const WINDOWS_LIST: [&str; 8] = [
    "1password.exe",
    "bitwarden.exe",
    "keepass.exe",
    "keepassxc.exe",
    "dashlane.exe",
    "enpass.exe",
    "nordpass.exe",
    "proton pass.exe",
];

// ---------------------------------------------------------------------------------------------
// Fixtures.

/// 2026-09-21T14:13:20Z, as in modules 02 to 06.
const T0: i64 = 1_790_000_000_000;
/// An X11 window id, as `_NET_ACTIVE_WINDOW` gives one.
const XID: u32 = 0x0420_0007;
/// Bullet 2's process id.
const PID: u32 = 4242;
const CURSOR: Point = Point { x: 300, y: 200 };
const WINDOW: WindowRef = WindowRef {
    id: 0x0420_0007,
    pid: 4242,
};
/// What the clipboard held before the capture.
const CLIPBOARD: &str = "clipboard text from before the capture";
/// Corpus sentence c01 (tests/cases/01-harper-check), as the selected text.
const TEXT: &str = "I went to teh store yesterday.";

fn facts(comm: &str, accessibility: Accessibility) -> LinuxFacts {
    LinuxFacts {
        window: XID,
        pid: Some(PID),
        comm: Some(comm.to_string()),
        accessibility,
        cursor: CURSOR,
    }
}

fn role(name: &str) -> Accessibility {
    Accessibility::Role(name.to_string())
}

/// An ordinary text field in an editor, as the X11 capture would report it.
fn editor() -> Foreground {
    foreground_from_facts(&facts("gedit\n", role("text")))
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn x11_settings() -> Settings {
    Settings::for_platform(Platform::LinuxX11, None)
}

fn x11_env() -> FakeEnv {
    FakeEnv::new()
}

fn linux(env: &FakeEnv) -> Platform {
    platform_for("linux", env)
}

fn to_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("the value serialises")
}

/// A session over fakes, with no recorded answer: any request fails as unrecorded.
struct Desk {
    sessions: Sessions,
    settings: Settings,
    cap: Arc<FakeCapture>,
    net: Arc<FakeTransport>,
}

fn desk(cap: FakeCapture, settings: Settings) -> Desk {
    let cap = Arc::new(cap);
    let net = Arc::new(FakeTransport::scripted(Vec::new()));
    let clock = Arc::new(FakeClock::at(T0));
    let sleeper = Arc::new(FakeSleeper::new());
    let client = Arc::new(AiClient::new(
        net.clone(),
        Db::open_in_memory().expect("an in-memory redpen.db"),
        clock.clone(),
        sleeper.clone(),
        Arc::new(NoopStatusSink),
    ));
    let resolver = Arc::new(FixedResolver::new(ResolvedProvider::local(
        "http://localhost:11434/v1",
        "qwen2.5:14b",
    )));
    let sessions = Sessions::new(cap.clone(), client, resolver, clock, sleeper);
    Desk {
        sessions,
        settings,
        cap,
        net,
    }
}

impl Desk {
    /// The shortcut's capture and check: the session's id, or the error as the popup gets it.
    async fn open(&self) -> Result<String, Value> {
        match self.sessions.open(&self.settings).await {
            Ok(session) => Ok(to_json(&session)["id"]
                .as_str()
                .expect("a session has a string id")
                .to_string()),
            Err(e) => Err(to_json(&e)),
        }
    }

    /// Accept without a rewrite: what it did, or the error as the popup gets it.
    async fn accept(&self, id: &str) -> Result<Value, Value> {
        self.sessions
            .accept(id, None, &self.settings)
            .await
            .map(|d| to_json(&d))
            .map_err(|e| to_json(&e))
    }
}

// ---------------------------------------------------------------------------------------------
// Bullet 2: `_NET_WM_PID` 4242 with `/proc/4242/comm` `keepassxc` → the process is `keepassxc`,
// capture is refused with `Blocklisted` (the default list) and no Ctrl+C is sent.

#[tokio::test]
async fn t02_keepassxc_in_front_is_blocklisted_and_no_copy_is_sent() {
    // /proc/<pid>/comm ends with a newline.
    let fg = foreground_from_facts(&facts("keepassxc\n", role("text")));
    assert_eq!(fg.process, "keepassxc");
    assert_eq!(
        fg.window,
        WindowRef {
            id: u64::from(XID),
            pid: 4242
        }
    );

    let settings = x11_settings();
    assert_eq!(settings.privacy.blocklist, strings(&LINUX_LIST));

    let cap = FakeCapture::with_foreground(fg)
        .with_selection("a master password")
        .with_clipboard(CLIPBOARD);
    let before = cap.sequence();
    let result = capture_session(&cap, &settings, &FakeClock::at(T0), &FakeSleeper::new()).await;
    let err = result.expect_err("a password manager is refused");
    assert_eq!(
        err,
        CaptureError::Blocklisted {
            app: "keepassxc".into()
        }
    );
    assert_eq!(err.to_string(), MSG_BLOCKLISTED);
    assert_eq!(cap.count("read_selection"), 0, "no Ctrl+C was sent");
    assert_eq!(
        cap.count("modifiers_down"),
        0,
        "refused before the key wait"
    );
    assert_eq!(cap.clipboard().as_deref(), Some(CLIPBOARD));
    assert_eq!(cap.sequence(), before, "the clipboard was not touched");
}

#[tokio::test]
async fn t02_the_shortcut_opens_no_session_for_a_blocklisted_app() {
    let fg = foreground_from_facts(&facts("keepassxc\n", role("text")));
    let d = desk(
        FakeCapture::with_foreground(fg).with_selection("a master password"),
        x11_settings(),
    );
    let err = d.open().await.expect_err("refused");
    assert_eq!(err["kind"], "Blocklisted");
    assert_eq!(err["message"], MSG_BLOCKLISTED);
    assert_eq!(err["app"], "keepassxc");
    assert!(d.sessions.is_empty());
    assert_eq!(d.cap.count("read_selection"), 0);
    assert!(d.net.requests_seen().is_empty());
}

// Scope: the default Linux blocklist, each name as `/proc/<pid>/comm` holds it.
#[test]
fn t02_every_default_linux_name_is_refused() {
    let list = default_blocklist(Platform::LinuxX11);
    for name in LINUX_LIST {
        let fg = foreground_from_facts(&facts(&format!("{name}\n"), role("text")));
        assert_eq!(fg.process, name);
        assert_eq!(
            check_allowed(&fg, &list),
            Err(CaptureError::Blocklisted { app: name.into() }),
            "{name}"
        );
    }
    assert_eq!(check_allowed(&editor(), &list), Ok(()));
}

// Design notes: `process_name` trims (the trailing newline) and lower-cases.
#[test]
fn t02_process_names_are_trimmed_and_lower_case() {
    assert_eq!(process_name("keepassxc\n"), "keepassxc");
    assert_eq!(process_name("keepassxc"), "keepassxc");
    assert_eq!(process_name("KeePassXC\n"), "keepassxc");
    assert_eq!(process_name("  Bitwarden \n"), "bitwarden");
    assert_eq!(process_name("\n"), "");
}

// Design notes: no `_NET_WM_PID` and no comm give process id 0 and an empty process name, which
// no blocklist entry matches.
#[test]
fn s_a_window_without_a_process_id_has_no_process_name() {
    let fg = foreground_from_facts(&LinuxFacts {
        window: XID,
        pid: None,
        comm: None,
        accessibility: Accessibility::Unreachable,
        cursor: CURSOR,
    });
    assert_eq!(
        fg,
        Foreground {
            window: WindowRef {
                id: u64::from(XID),
                pid: 0
            },
            process: String::new(),
            is_password: false,
            secure_input: false,
            elevated: false,
            caret: None,
            cursor: CURSOR,
        }
    );
    assert_eq!(
        check_allowed(&fg, &default_blocklist(Platform::LinuxX11)),
        Ok(())
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 3: the AT-SPI role of the focused element is `password text` → `PasswordField`; no
// Ctrl+C sent.

#[tokio::test]
async fn t03_a_password_text_role_is_refused_and_no_copy_is_sent() {
    assert_eq!(PASSWORD_ROLE, "password text");
    let fg = foreground_from_facts(&facts("firefox\n", role("password text")));
    assert!(fg.is_password);
    assert_eq!(fg.process, "firefox");

    let cap = FakeCapture::with_foreground(fg)
        .with_selection("hunter2")
        .with_clipboard(CLIPBOARD);
    let before = cap.sequence();
    let err = capture_session(
        &cap,
        &x11_settings(),
        &FakeClock::at(T0),
        &FakeSleeper::new(),
    )
    .await
    .expect_err("a password field is refused");
    assert_eq!(err, CaptureError::PasswordField);
    assert_eq!(err.to_string(), MSG_PASSWORD);
    assert_eq!(cap.count("read_selection"), 0, "no Ctrl+C was sent");
    assert_eq!(
        cap.count("modifiers_down"),
        0,
        "refused before the key wait"
    );
    assert_eq!(cap.clipboard().as_deref(), Some(CLIPBOARD));
    assert_eq!(cap.sequence(), before);
}

// Design notes: `is_password` is true exactly when the role, trimmed and lower-cased, is
// `password text`; `NoFocus` and `Unreachable` give false. The other flags are always false on
// Linux, there is no caret, and the cursor is copied.
#[test]
fn t03_only_the_password_role_marks_a_password_field() {
    for name in ["password text", "Password Text", "  PASSWORD TEXT \n"] {
        assert!(
            foreground_from_facts(&facts("firefox\n", role(name))).is_password,
            "{name:?}"
        );
    }
    for other in [
        role("text"),
        role("entry"),
        role("password"),
        role("password text field"),
        role(""),
        Accessibility::NoFocus,
        Accessibility::Unreachable,
    ] {
        let fg = foreground_from_facts(&facts("firefox\n", other.clone()));
        assert!(!fg.is_password, "{other:?}");
    }
    let fg = foreground_from_facts(&facts("firefox\n", role("password text")));
    assert!(!fg.secure_input);
    assert!(!fg.elevated);
    assert_eq!(fg.caret, None);
    assert_eq!(fg.cursor, CURSOR);
}

// ---------------------------------------------------------------------------------------------
// Bullet 4: the focused element turns into a password field between capture and Accept → nothing
// pasted, Copy offered.

#[tokio::test]
async fn t04_a_field_that_became_a_password_field_is_not_typed_into() {
    let d = desk(
        FakeCapture::with_foreground(editor())
            .with_selection(TEXT)
            .with_clipboard(CLIPBOARD),
        x11_settings(),
    );
    let id = d.open().await.expect("an ordinary text field is read");
    assert_eq!(d.cap.count("read_selection"), 1);

    // The same window, the same process; focus is now on a password field.
    let now = foreground_from_facts(&facts("gedit\n", role("password text")));
    assert_eq!(now.window, WINDOW);
    d.cap
        .update_window(&WINDOW, |w| w.is_password = now.is_password);

    let err = d.accept(&id).await.expect_err("Accept is refused");
    assert_eq!(err["kind"], "PasswordField");
    assert_eq!(err["message"], MSG_PASSWORD);
    assert_eq!(d.cap.count("paste"), 0, "nothing was pasted");
    assert!(d.cap.typed().is_empty());
    assert_eq!(d.cap.count("send_undo"), 0);
    assert!(!d.sessions.can_undo(), "nothing was replaced");
    assert_eq!(d.cap.clipboard().as_deref(), Some(CLIPBOARD));

    // Copy is still there: the session is open and its text goes on the clipboard on request.
    assert!(d.sessions.is_open(&id));
    d.sessions
        .copy_result(&id, None)
        .await
        .expect("Copy still works");
    assert_eq!(d.cap.clipboard().as_deref(), Some(TEXT));
    assert!(d.net.requests_seen().is_empty());
}

// The password role is only known once the window is in front again (the popup was in front
// while the rewrite ran): the second look refuses, after the focus and before any paste.
#[tokio::test]
async fn t04_the_role_is_checked_again_once_the_window_is_in_front() {
    let target = editor();
    let popup = Foreground {
        window: WindowRef {
            id: 0x0460_0001,
            pid: 5151,
        },
        process: "redpen-app".into(),
        ..Foreground::default()
    };
    let cap = FakeCapture::with_foreground(target.clone());
    cap.set_foreground(popup.clone());
    cap.script_foreground(Ok(popup));
    cap.script_foreground(Ok(foreground_from_facts(&facts(
        "gedit\n",
        role("password text"),
    ))));

    let result = deliver(
        &cap,
        &target.window,
        "world",
        &x11_settings(),
        &FakeSleeper::new(),
    )
    .await;
    assert_eq!(result, Err(CaptureError::PasswordField));
    assert_eq!(cap.count("focus"), 1);
    assert_eq!(cap.count("paste"), 0);
    assert!(cap.typed().is_empty());
}

// A window that turned into a blocklisted process's (the id reused) is not typed into either.
#[tokio::test]
async fn t04_accept_refuses_a_blocklisted_process_on_linux() {
    let target = foreground_from_facts(&facts("seahorse\n", role("text")));
    let cap = FakeCapture::with_foreground(target.clone());
    let result = deliver(
        &cap,
        &target.window,
        "world",
        &x11_settings(),
        &FakeSleeper::new(),
    )
    .await;
    assert_eq!(
        result,
        Err(CaptureError::Blocklisted {
            app: "seahorse".into()
        })
    );
    assert_eq!(cap.count("paste"), 0);
}

// ---------------------------------------------------------------------------------------------
// Bullet 5: Wayland (`XDG_SESSION_TYPE=wayland`): `can_type()` is false; Accept puts the result
// on the clipboard and shows the Wayland message; no synthetic-input call.

/// What the Wayland capture reports as the window in front: window 0, no process.
fn wayland_desk(copied: &str) -> FakeCapture {
    let cap = FakeCapture::with_foreground(Foreground::default()).with_clipboard(copied);
    cap.set_can_type(false);
    cap
}

#[test]
fn t05_xdg_session_type_wayland_is_wayland() {
    let env = FakeEnv::new().with("XDG_SESSION_TYPE", "wayland");
    assert_eq!(linux(&env), Platform::LinuxWayland);
}

#[tokio::test]
async fn t05_deliver_on_wayland_only_sets_the_clipboard() {
    let cap = wayland_desk("something else");
    assert!(!cap.can_type());
    assert!(
        cap.calls().is_empty(),
        "can_type is a question, not a recorded call"
    );

    let result = deliver(
        &cap,
        &WindowRef::default(),
        "world",
        &Settings::for_platform(Platform::LinuxWayland, None),
        &FakeSleeper::new(),
    )
    .await;
    assert_eq!(result, Ok(Delivered::OnClipboard));
    assert_eq!(
        cap.calls(),
        vec![CaptureCall::SetClipboardText("world".into())],
        "exactly one capture call"
    );
    for synthetic in [
        "inspect",
        "focus",
        "foreground",
        "modifiers_down",
        "paste",
        "send_undo",
    ] {
        assert_eq!(cap.count(synthetic), 0, "{synthetic}");
    }
    assert!(cap.typed().is_empty());
    assert_eq!(cap.clipboard().as_deref(), Some("world"));
}

#[tokio::test]
async fn t05_accept_on_wayland_reports_on_clipboard_and_remembers_no_undo() {
    let cap = wayland_desk(TEXT);
    // The Wayland capture's `read_selection` gives the text the user copied.
    cap.script_read_selection(Ok(TEXT.to_string()));
    let d = desk(cap, Settings::for_platform(Platform::LinuxWayland, None));
    let id = d.open().await.expect("the copied text is checked");
    d.cap.clear_calls();

    let outcome = d.accept(&id).await.expect("Accept");
    assert_eq!(outcome, json!("on_clipboard"));
    assert_eq!(
        d.cap.calls(),
        vec![CaptureCall::SetClipboardText(TEXT.into())]
    );
    assert_eq!(d.cap.clipboard().as_deref(), Some(TEXT));
    assert!(d.cap.typed().is_empty());

    // Nothing is remembered for Undo.
    assert!(!d.sessions.can_undo());
    let undo = d.sessions.undo().await.expect_err("nothing to undo");
    assert_eq!(to_json(&undo)["kind"], "NothingToUndo");
    assert_eq!(d.cap.count("send_undo"), 0);
    assert!(d.sessions.is_open(&id), "the text stays open");
    assert!(d.net.requests_seen().is_empty());
}

// The message the popup shows with `on_clipboard`.
#[test]
fn t05_the_wayland_messages_are_the_spec_strings() {
    assert_eq!(WAYLAND_ON_CLIPBOARD, MSG_ON_CLIPBOARD);
    assert_eq!(WAYLAND_COPY_FIRST, MSG_COPY_FIRST);
    assert_eq!(PORTAL_UNAVAILABLE, MSG_PORTAL);
}

// Design notes: `Delivered` serialises as the `accept` command reports it.
#[test]
fn t05_delivered_serialises_as_typed_or_on_clipboard() {
    assert_eq!(to_json(&Delivered::Typed), json!("typed"));
    assert_eq!(to_json(&Delivered::OnClipboard), json!("on_clipboard"));
}

// Design notes: where Redpen can type, Accept behaves as before and says `Typed`; the fake
// answers true until told otherwise, and `can_type` adds nothing to the recorded calls.
#[tokio::test]
async fn s_where_redpen_can_type_accept_types_as_before() {
    let target = editor();
    let popup = Foreground {
        window: WindowRef {
            id: 0x0460_0001,
            pid: 5151,
        },
        process: "redpen-app".into(),
        ..Foreground::default()
    };
    let cap = FakeCapture::with_foreground(target.clone());
    cap.set_foreground(popup);
    assert!(cap.can_type());

    let settings = x11_settings();
    let result = deliver(
        &cap,
        &target.window,
        "world",
        &settings,
        &FakeSleeper::new(),
    )
    .await;
    assert_eq!(result, Ok(Delivered::Typed));
    assert_eq!(
        cap.call_names(),
        [
            "inspect",
            "foreground",
            "focus",
            "modifiers_down",
            "foreground",
            "paste"
        ]
    );
    assert_eq!(
        cap.calls()[5],
        CaptureCall::Paste {
            text: "world".into(),
            restore_delay: Duration::from_millis(250)
        }
    );
    assert_eq!(cap.typed(), vec![(target.window, "world".to_string())]);

    let d = desk(
        FakeCapture::with_foreground(editor()).with_selection(TEXT),
        x11_settings(),
    );
    let id = d.open().await.expect("read");
    assert_eq!(d.accept(&id).await.expect("Accept"), json!("typed"));
    assert!(d.sessions.can_undo());
}

// ---------------------------------------------------------------------------------------------
// Bullet 6: Linux with no AT-SPI bus → the password note is shown in Settings → Privacy.

#[test]
fn t06_the_password_note_is_for_x11_without_the_accessibility_bus() {
    assert_eq!(LINUX_PASSWORD_NOTE, MSG_PASSWORD_NOTE);
    assert_eq!(
        privacy_note(Platform::LinuxX11, false),
        Some(MSG_PASSWORD_NOTE)
    );
    assert_eq!(privacy_note(Platform::LinuxX11, true), None);
    for reachable in [false, true] {
        assert_eq!(privacy_note(Platform::LinuxWayland, reachable), None);
        assert_eq!(privacy_note(Platform::Windows, reachable), None);
    }
}

// Without the bus the capture relies on the blocklist: an unreachable bus refuses nothing by
// itself, and a blocklisted process is still refused.
#[test]
fn t06_without_the_bus_the_blocklist_still_refuses() {
    let list = default_blocklist(Platform::LinuxX11);
    let manager = foreground_from_facts(&facts("bitwarden\n", Accessibility::Unreachable));
    assert_eq!(
        check_allowed(&manager, &list),
        Err(CaptureError::Blocklisted {
            app: "bitwarden".into()
        })
    );
    let browser = foreground_from_facts(&facts("firefox\n", Accessibility::Unreachable));
    assert_eq!(check_allowed(&browser, &list), Ok(()));
}

// ---------------------------------------------------------------------------------------------
// Bullet 7: `default_hotkeys(LinuxX11)` → Ctrl+Alt+R, as on Windows; `detect_platform` with
// `WAYLAND_DISPLAY` set → `LinuxWayland`.

#[test]
fn t07_the_check_hotkey_is_ctrl_alt_r_on_every_platform() {
    for p in [
        Platform::LinuxX11,
        Platform::Windows,
        Platform::LinuxWayland,
    ] {
        assert_eq!(default_hotkeys(p).check, "Ctrl+Alt+R", "{p:?}");
    }
    assert_eq!(
        default_hotkeys(Platform::LinuxX11),
        default_hotkeys(Platform::Windows)
    );
}

#[test]
fn t07_wayland_display_set_is_wayland() {
    let env = FakeEnv::new().with("WAYLAND_DISPLAY", "wayland-0");
    assert_eq!(linux(&env), Platform::LinuxWayland);
    // `detect_platform` is `platform_for` with the operating system this build runs on.
    assert_eq!(
        detect_platform(&env),
        platform_for(std::env::consts::OS, &env)
    );
    if cfg!(target_os = "linux") {
        assert_eq!(detect_platform(&env), Platform::LinuxWayland);
        assert_eq!(detect_platform(&x11_env()), Platform::LinuxX11);
    }
    if cfg!(windows) {
        assert_eq!(detect_platform(&env), Platform::Windows);
    }
}

// Design notes, `platform_for`: Windows whatever the environment says; otherwise
// `XDG_SESSION_TYPE` (trimmed, any case) decides when it is `wayland` or `x11`; with any other
// value or none, a non-empty `WAYLAND_DISPLAY` gives Wayland; everything else is X11.
#[test]
fn t07_platform_for_follows_the_session_type_then_the_display() {
    let wayland_everything = FakeEnv::new()
        .with("XDG_SESSION_TYPE", "wayland")
        .with("WAYLAND_DISPLAY", "wayland-0");
    assert_eq!(
        platform_for("windows", &wayland_everything),
        Platform::Windows
    );
    assert_eq!(platform_for("windows", &x11_env()), Platform::Windows);

    let cases: [(&[(&str, &str)], Platform); 10] = [
        (&[], Platform::LinuxX11),
        (&[("XDG_SESSION_TYPE", "wayland")], Platform::LinuxWayland),
        (
            &[("XDG_SESSION_TYPE", " Wayland\n")],
            Platform::LinuxWayland,
        ),
        (&[("XDG_SESSION_TYPE", "x11")], Platform::LinuxX11),
        (&[("XDG_SESSION_TYPE", "X11")], Platform::LinuxX11),
        // `x11` wins over a `WAYLAND_DISPLAY` that is also set.
        (
            &[
                ("XDG_SESSION_TYPE", "x11"),
                ("WAYLAND_DISPLAY", "wayland-0"),
            ],
            Platform::LinuxX11,
        ),
        (
            &[
                ("XDG_SESSION_TYPE", "tty"),
                ("WAYLAND_DISPLAY", "wayland-0"),
            ],
            Platform::LinuxWayland,
        ),
        (&[("XDG_SESSION_TYPE", "tty")], Platform::LinuxX11),
        (
            &[("XDG_SESSION_TYPE", ""), ("WAYLAND_DISPLAY", "wayland-1")],
            Platform::LinuxWayland,
        ),
        // An empty `WAYLAND_DISPLAY` is not a Wayland session.
        (&[("WAYLAND_DISPLAY", "")], Platform::LinuxX11),
    ];
    for (vars, expected) in cases {
        let mut env = FakeEnv::new();
        for &(name, value) in vars {
            env = env.with(name, value);
        }
        assert_eq!(platform_for("linux", &env), expected, "{vars:?}");
    }
}

// Design notes: the fake environment holds only what a test gives it.
#[test]
fn s_the_fake_environment_answers_only_what_it_was_given() {
    let env = FakeEnv::new().with("XDG_SESSION_TYPE", "wayland");
    assert_eq!(env.var("XDG_SESSION_TYPE").as_deref(), Some("wayland"));
    assert_eq!(env.var("WAYLAND_DISPLAY"), None);
    assert_eq!(FakeEnv::new().var("XDG_SESSION_TYPE"), None);
    // Usable behind the trait, as `platform_for` takes it.
    let behind: &dyn Env = &env;
    assert_eq!(behind.var("XDG_SESSION_TYPE").as_deref(), Some("wayland"));
}

// Design notes: `Platform` serialises as `windows`, `linux_x11` or `linux_wayland`.
#[test]
fn s_platform_serialises_in_snake_case() {
    assert_eq!(to_json(&Platform::Windows), json!("windows"));
    assert_eq!(to_json(&Platform::LinuxX11), json!("linux_x11"));
    assert_eq!(to_json(&Platform::LinuxWayland), json!("linux_wayland"));
}

// ---------------------------------------------------------------------------------------------
// Scope: defaults per platform (`crates/redpen-core/src/store/settings.rs`).

#[test]
fn s_the_default_blocklist_depends_on_the_platform() {
    assert_eq!(DEFAULT_BLOCKLIST_LINUX, LINUX_LIST);
    assert_eq!(DEFAULT_BLOCKLIST, WINDOWS_LIST);
    assert_eq!(default_blocklist(Platform::Windows), strings(&WINDOWS_LIST));
    assert_eq!(default_blocklist(Platform::LinuxX11), strings(&LINUX_LIST));
    assert_eq!(
        default_blocklist(Platform::LinuxWayland),
        strings(&LINUX_LIST)
    );
}

#[test]
fn s_settings_for_a_platform_take_its_hotkeys_and_blocklist() {
    // `Settings::default()` and `for_locale` are unchanged.
    assert_eq!(
        Settings::default().privacy.blocklist,
        strings(&WINDOWS_LIST)
    );
    assert_eq!(
        Settings::for_locale(Some("en-GB")).privacy.blocklist,
        strings(&WINDOWS_LIST)
    );
    assert_eq!(
        Settings::for_platform(Platform::Windows, None),
        Settings::default()
    );
    assert_eq!(
        Settings::for_platform(Platform::Windows, Some("en-GB")),
        Settings::for_locale(Some("en-GB"))
    );

    for p in [Platform::LinuxX11, Platform::LinuxWayland] {
        let s = Settings::for_platform(p, Some("en-GB"));
        assert_eq!(s.privacy.blocklist, strings(&LINUX_LIST), "{p:?}");
        assert_eq!(s.hotkeys.check, "Ctrl+Alt+R");
        // As `for_locale` in everything else.
        let mut expected = Settings::for_locale(Some("en-GB"));
        expected.privacy.blocklist = strings(&LINUX_LIST);
        assert_eq!(s, expected, "{p:?}");
    }
}

#[test]
fn s_a_settings_file_without_a_blocklist_gets_the_platforms_list() {
    let dir = tempfile::tempdir().expect("a temporary directory");

    // No file yet: the platform's defaults.
    let fresh = Settings::load_for_platform(dir.path(), Platform::LinuxX11, Some("en-GB"))
        .expect("a missing file loads");
    assert_eq!(
        fresh,
        Settings::for_platform(Platform::LinuxX11, Some("en-GB"))
    );

    // A file that says nothing about the blocklist.
    let path = dir.path().join(Settings::FILE);
    fs::write(&path, r#"{"version": 1, "privacy": {"redaction": false}}"#).expect("written");
    let loaded = Settings::load_for_platform(dir.path(), Platform::LinuxX11, None).expect("loads");
    assert_eq!(loaded.privacy.blocklist, strings(&LINUX_LIST));
    assert!(!loaded.privacy.redaction, "the file's own fields are kept");
    let on_windows =
        Settings::load_for_platform(dir.path(), Platform::Windows, None).expect("loads");
    assert_eq!(on_windows.privacy.blocklist, strings(&WINDOWS_LIST));

    // A file with no `privacy` at all.
    fs::write(&path, r#"{"version": 1}"#).expect("written");
    let loaded =
        Settings::load_for_platform(dir.path(), Platform::LinuxWayland, None).expect("loads");
    assert_eq!(loaded.privacy.blocklist, strings(&LINUX_LIST));

    // The user's own list is kept, an emptied one too.
    fs::write(
        &path,
        r#"{"version": 1, "privacy": {"blocklist": ["pass-fake"]}}"#,
    )
    .expect("written");
    let loaded = Settings::load_for_platform(dir.path(), Platform::LinuxX11, None).expect("loads");
    assert_eq!(loaded.privacy.blocklist, strings(&["pass-fake"]));
    fs::write(&path, r#"{"version": 1, "privacy": {"blocklist": []}}"#).expect("written");
    let loaded = Settings::load_for_platform(dir.path(), Platform::LinuxX11, None).expect("loads");
    assert!(loaded.privacy.blocklist.is_empty());
}

// ---------------------------------------------------------------------------------------------
// Design notes: the portal's preferred trigger.

#[test]
fn s_portal_trigger_writes_modifiers_in_order_then_the_key() {
    let cases = [
        ("Ctrl+Alt+R", Some("CTRL+ALT+r")),
        ("Ctrl+Alt+r", Some("CTRL+ALT+r")),
        // CTRL, ALT, SHIFT, LOGO, in that order, however the setting lists them.
        ("Alt+Ctrl+R", Some("CTRL+ALT+r")),
        ("Shift+Alt+Ctrl+K", Some("CTRL+ALT+SHIFT+k")),
        ("Win+Shift+1", Some("SHIFT+LOGO+1")),
        ("Super+K", Some("LOGO+k")),
        ("Ctrl+Shift+F5", Some("CTRL+SHIFT+F5")),
        ("Ctrl+Alt+F1", Some("CTRL+ALT+F1")),
        ("Ctrl+Alt+F12", Some("CTRL+ALT+F12")),
        ("Ctrl+Alt+7", Some("CTRL+ALT+7")),
        // Anything but a letter, a digit or F1 to F12 has no trigger.
        ("Ctrl+Alt+F13", None),
        ("Ctrl+Alt+F0", None),
        ("Ctrl+Alt+Space", None),
        ("Ctrl+Alt+,", None),
        ("Ctrl+Alt+", None),
        ("Ctrl+Alt", None),
        ("", None),
    ];
    for (hotkey, expected) in cases {
        assert_eq!(portal_trigger(hotkey).as_deref(), expected, "{hotkey:?}");
    }
    assert_eq!(
        portal_trigger(&default_hotkeys(Platform::LinuxWayland).check).as_deref(),
        Some("CTRL+ALT+r")
    );
}

// ---------------------------------------------------------------------------------------------
// The two new errors of `CaptureError`, neither a refusal.

// `CopyFirst`: the Wayland capture's `read_selection` when the clipboard holds no text.
#[test]
fn e_copy_first_says_to_copy_the_text_first() {
    let e = CaptureError::CopyFirst;
    assert_eq!(e.to_string(), MSG_COPY_FIRST);
    assert_eq!(e.kind(), "CopyFirst");
    assert!(!e.is_refusal());
    assert_eq!(
        e.to_json(),
        json!({"kind": "CopyFirst", "message": MSG_COPY_FIRST})
    );
}

#[tokio::test]
async fn e_the_shortcut_on_wayland_with_nothing_copied_opens_no_session() {
    let cap = FakeCapture::with_foreground(Foreground::default());
    cap.set_can_type(false);
    cap.script_read_selection(Err(CaptureError::CopyFirst));
    let d = desk(cap, Settings::for_platform(Platform::LinuxWayland, None));
    let err = d.open().await.expect_err("nothing was copied");
    assert_eq!(err, json!({"kind": "CopyFirst", "message": MSG_COPY_FIRST}));
    assert!(d.sessions.is_empty());
    assert_eq!(d.cap.count("paste"), 0);
    assert_eq!(d.cap.count("set_clipboard_text"), 0);
    assert!(d.net.requests_seen().is_empty());
}

// `System(code)`: what the Linux captures use where Windows uses `Os`. The code is one of
// Redpen's own short words.
#[test]
fn e_system_names_the_part_of_the_desktop_that_refused() {
    for code in ["x11", "xtest", "clipboard", "portal", "wayland"] {
        let e = CaptureError::System(code.to_string());
        let message = format!("The desktop refused the request ({code}).");
        assert_eq!(e.to_string(), message);
        assert_eq!(e.kind(), "System");
        assert!(!e.is_refusal());
        assert_eq!(
            e.to_json(),
            json!({"kind": "System", "message": message, "code": code})
        );
    }
    // `Os` and its message are unchanged.
    assert_eq!(
        CaptureError::os(5).to_json(),
        json!({"kind": "Os", "message": "Windows refused the request (code 5).", "code": "5"})
    );
}

// A `System` error from the capture reaches the popup as it is, and nothing is typed.
#[tokio::test]
async fn e_a_system_error_at_capture_and_at_accept_types_nothing() {
    let cap = FakeCapture::with_foreground(editor()).with_selection(TEXT);
    cap.script_read_selection(Err(CaptureError::System("xtest".into())));
    let d = desk(cap, x11_settings());
    let err = d.open().await.expect_err("the copy could not be sent");
    assert_eq!(
        err,
        json!({"kind": "System",
               "message": "The desktop refused the request (xtest).",
               "code": "xtest"})
    );
    assert!(d.sessions.is_empty());

    // The second capture is read; then the paste fails.
    let id = d.open().await.expect("read");
    d.cap
        .script_paste(Err(CaptureError::System("clipboard".into())));
    let err = d.accept(&id).await.expect_err("the paste failed");
    assert_eq!(err["kind"], "System");
    assert_eq!(err["code"], "clipboard");
    assert!(d.cap.typed().is_empty());
    assert!(!d.sessions.can_undo(), "a failed replace is not remembered");
}

// On Wayland the one clipboard write can fail too: the error is reported, not `on_clipboard`.
#[tokio::test]
async fn e_a_clipboard_failure_on_wayland_is_reported() {
    let cap = wayland_desk("something else");
    cap.script_set_clipboard_text(Err(CaptureError::System("clipboard".into())));
    let result = deliver(
        &cap,
        &WindowRef::default(),
        "world",
        &Settings::for_platform(Platform::LinuxWayland, None),
        &FakeSleeper::new(),
    )
    .await;
    assert_eq!(result, Err(CaptureError::System("clipboard".into())));
    assert_eq!(cap.clipboard().as_deref(), Some("something else"));
    assert_eq!(cap.count("paste"), 0);
}
