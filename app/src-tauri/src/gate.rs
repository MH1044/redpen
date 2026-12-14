//! Sign in with publik at start-up (docs/modules/11-publik-sign-in-and-usage.md, ADR-0011): in
//! a build with an app token, and outside `--smoke`, Redpen opens with this gate before any
//! window of its own and before its shortcut registers.
//!
//! One run of the gate ([`gate_check`]):
//!
//! 1. the credential on this computer, or a new one (`POST /installs`, as module 03 provisions:
//!    the same body, the device label `Windows PC` or `Linux PC`);
//! 2. `GET /wallet` with the install key;
//! 3. `claim_state` `claimed`: the gate passes; anything else shows **Sign in with publik**.
//!
//! A transport error (offline, a timeout, TLS) or a 5xx on either request is
//! [`GateView::Unreachable`]; any other answer that is not a 2xx is [`GateView::Failed`] with
//! module 03's message for it. Each request is sent once: nothing is retried by itself
//! (invariant 9), and **Retry** runs the gate again from step 1. There is no other way past.
//!
//! A 401 (or 403 `install_revoked`) on `GET /wallet` means publik revoked this install's key:
//! the key is forgotten (the install id kept, as module 03's Disconnect does), so the Retry the
//! failed screen offers provisions again instead of meeting the same refusal.
//!
//! **Sign in with publik** shows the `embed_url` of the latest `GET /wallet` (else of the
//! `POST /installs` answer) in Redpen's sign-in window (`windows.rs`); when it reaches
//! `/embed/done`, or the person closes it, the gate reads `GET /wallet` again
//! ([`GateService::after_sign_in`]). Everything here is Tauri-free, so tests drive it with a
//! scripted transport; `lib.rs` opens and closes the windows.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use redpen_core::net::{HttpRequest, HttpResponse, HttpTransport, TransportError};
use redpen_core::provider::publik_errors::{DISCONNECTED, NO_APP_TOKEN};
use redpen_core::provider::{AiError, ClaimState};
use redpen_core::store::Settings;
use serde::Serialize;
use serde_json::Value;

use crate::Mode;
use crate::hotkeys::{HotkeyRegistrar, Hotkeys};
use crate::publik::{
    CREDENTIAL_NOT_SAVED, Credential, HOUSEKEEPING_TIMEOUT, ProvisionFailure, PublikOptions,
    WALLET_PATH, embed_url_in, map_publik_error, openable_embed_url, provision_detailed,
    with_bearer,
};
use crate::status::StatusStore;
use crate::windows::{GATE, POPUP, SIGN_IN};

/// The event that tells the gate window which screen to show; its payload is a [`GateView`].
pub const GATE_VIEW_EVENT: &str = "gate://view";

/// Every screen's title.
pub const GATE_TITLE: &str = "Sign in with publik";
/// The bodies of the screens (Scope 2); `failed` shows the error's own message.
pub const CHECKING_BODY: &str = "Connecting to publik…";
pub const SIGN_IN_BODY: &str = "Redpen opens once you sign in with publik. The grammar check stays free and runs on this computer.";
pub const SIGNING_IN_BODY: &str = "Finish signing in in the publik window.";
pub const UNREACHABLE_BODY: &str = "publik is not reachable. Check your connection.";
/// When the sign-in address is not one the sign-in window may show (Scope 3).
pub const BAD_SIGN_IN_ADDRESS: &str =
    "publik sent a sign-in address Redpen can't open. Try again later.";
/// When the sign-in window could not be made.
pub const SIGN_IN_NOT_OPENED: &str = "Redpen could not open the sign-in window. Try again.";

/// The gate window's screen.
#[derive(Serialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(tag = "screen", rename_all = "snake_case")]
pub enum GateView {
    /// "Connecting to publik…", while a run of the gate is under way.
    #[default]
    Checking,
    /// **Sign in with publik**.
    SignIn,
    /// The sign-in window is open.
    SigningIn,
    /// publik did not answer, or answered with a 5xx: **Retry**.
    Unreachable,
    /// publik refused: its message, and **Retry**.
    Failed { message: String },
}

/// What one run of the gate decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateStep {
    /// `claim_state` is `claimed`: Redpen starts.
    Passed,
    /// The gate window shows this screen.
    Show(GateView),
}

/// One run of the gate in full: the step, the sign-in address it found, and the `GET /wallet`
/// answer when there was a 2xx (the status store reads it).
#[derive(Debug, Clone)]
pub struct GateCheck {
    pub step: GateStep,
    pub embed_url: Option<String>,
    pub wallet: Option<HttpResponse>,
}

impl GateCheck {
    fn show(view: GateView) -> Self {
        Self {
            step: GateStep::Show(view),
            embed_url: None,
            wallet: None,
        }
    }
}

/// One run of the gate from step 1, as the Interfaces name it: the step and the sign-in
/// address (the wallet's `embed_url`, else the `POST /installs` answer's).
pub async fn gate_step(t: &dyn HttpTransport, o: &PublikOptions) -> (GateStep, Option<String>) {
    let check = gate_check(t, o).await;
    (check.step, check.embed_url)
}

/// [`gate_step`] with the wallet answer kept.
pub async fn gate_check(t: &dyn HttpTransport, o: &PublikOptions) -> GateCheck {
    let (cred, installs_embed) = match o.resolve(None).credential().cloned() {
        Some(cred) => (cred, None),
        None => match provision_detailed(t, o).await {
            Ok((cred, body)) => {
                let embed = embed_url_in(&body);
                (cred, embed)
            }
            Err(f) => return GateCheck::show(provision_view(f)),
        },
    };
    wallet_check(t, o, &cred, installs_embed).await
}

/// Steps 2 and 3: `GET /wallet` with `cred`'s key, once. `fallback` is the sign-in address of
/// a `POST /installs` answer of the same run, used when the wallet gives none.
pub async fn wallet_check(
    t: &dyn HttpTransport,
    o: &PublikOptions,
    cred: &Credential,
    fallback: Option<String>,
) -> GateCheck {
    let Some(key) = cred.key.clone().filter(|_| cred.has_key()) else {
        return GateCheck::show(GateView::Failed {
            message: DISCONNECTED.to_string(),
        });
    };
    let req = with_bearer(
        HttpRequest::get(cred.url(WALLET_PATH)).timeout(HOUSEKEEPING_TIMEOUT),
        &key,
    );
    let resp = match t.send(req).await {
        Ok(resp) => resp,
        Err(e) => return GateCheck::show(unanswered_view(e)),
    };
    tracing::info!(
        status = resp.status,
        "publik API answered the gate's GET /wallet"
    );
    if resp.status >= 500 {
        return GateCheck::show(GateView::Unreachable);
    }
    if !(200..=299).contains(&resp.status) {
        let error = map_publik_error(resp.status, &resp.body);
        if error == AiError::Disconnected {
            forget_key(o);
        }
        return GateCheck::show(GateView::Failed {
            message: error.to_string(),
        });
    }
    let body = resp.json().unwrap_or(Value::Null);
    let embed_url = embed_url_in(&body).or(fallback);
    let step = if claim_state(&body) == Some(ClaimState::Claimed) {
        GateStep::Passed
    } else {
        GateStep::Show(GateView::SignIn)
    };
    GateCheck {
        step,
        embed_url,
        wallet: Some(resp),
    }
}

/// `claim_state` of a wallet answer, at the top level or under `wallet`.
fn claim_state(body: &Value) -> Option<ClaimState> {
    let wallet = body.get("wallet").filter(|w| w.is_object());
    body.get("claim_state")
        .or_else(|| wallet.and_then(|w| w.get("claim_state")))
        .and_then(Value::as_str)
        .and_then(ClaimState::parse)
}

/// A revoked key is forgotten, the install id kept (module 03's Disconnect without the revoke,
/// which publik has done already).
fn forget_key(o: &PublikOptions) {
    if let Some(mut cred) = Credential::load(&o.credential_path) {
        cred.key = None;
        if cred.save(&o.credential_path).is_err() {
            tracing::warn!("the publik credential could not be rewritten without its key");
        }
    }
}

/// The screen for a request that got no answer.
fn unanswered_view(e: TransportError) -> GateView {
    match e {
        TransportError::Timeout | TransportError::Offline | TransportError::Tls(_) => {
            GateView::Unreachable
        }
        unrecorded @ TransportError::Unrecorded { .. } => GateView::Failed {
            message: unrecorded.to_string(),
        },
    }
}

/// A press of **Sign in with publik** with the sign-in address `embed_url`, while the API base
/// URL is `base_url` (Scope 3): `SigningIn` and the address the sign-in window opens; or, for an
/// address that window may not show, `Failed` with [`BAD_SIGN_IN_ADDRESS`] and nothing opens.
pub fn sign_in(embed_url: &str, base_url: &str) -> (GateView, Option<String>) {
    if openable_embed_url(embed_url, base_url) {
        (GateView::SigningIn, Some(embed_url.trim().to_string()))
    } else {
        (
            GateView::Failed {
                message: BAD_SIGN_IN_ADDRESS.to_string(),
            },
            None,
        )
    }
}

/// The screen for provisioning that failed.
fn provision_view(f: ProvisionFailure) -> GateView {
    match f {
        ProvisionFailure::Unanswered(e) => unanswered_view(e),
        ProvisionFailure::Refused { code, .. } if code >= 500 => GateView::Unreachable,
        ProvisionFailure::Refused { message, .. } => GateView::Failed { message },
        ProvisionFailure::NoAppToken => GateView::Failed {
            message: NO_APP_TOKEN.to_string(),
        },
        ProvisionFailure::NotSaved => GateView::Failed {
            message: CREDENTIAL_NOT_SAVED.to_string(),
        },
    }
}

/// Called with the new screen whenever it changes.
pub type GateListener = Box<dyn Fn(&GateView) + Send + Sync>;

#[derive(Default)]
struct GateState {
    view: GateView,
    embed_url: Option<String>,
    passed: bool,
    running: bool,
}

/// The gate for one run of Redpen: its screen, the sign-in address, whether it has passed, and
/// who to tell when the screen changes. The status store hears every `GET /wallet` answer, so
/// the use line is known once Redpen starts.
pub struct GateService {
    transport: Arc<dyn HttpTransport>,
    options: PublikOptions,
    status: Option<Arc<StatusStore>>,
    state: Mutex<GateState>,
    listeners: Mutex<Vec<GateListener>>,
}

impl fmt::Debug for GateService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GateService")
            .field("view", &self.view())
            .finish_non_exhaustive()
    }
}

impl GateService {
    /// A gate whose `GET /wallet` answers the status store hears.
    pub fn new(
        transport: Arc<dyn HttpTransport>,
        options: PublikOptions,
        status: Arc<StatusStore>,
    ) -> Self {
        Self {
            status: Some(status),
            ..Self::without_status(transport, options)
        }
    }

    /// A gate with no status store (nothing is written to disk).
    pub fn without_status(transport: Arc<dyn HttpTransport>, options: PublikOptions) -> Self {
        Self {
            transport,
            options,
            status: None,
            state: Mutex::new(GateState::default()),
            listeners: Mutex::new(Vec::new()),
        }
    }

    fn state(&self) -> MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The screen now.
    pub fn view(&self) -> GateView {
        self.state().view.clone()
    }

    /// Whether the gate has passed in this run of Redpen (and no Sign out followed).
    pub fn has_passed(&self) -> bool {
        self.state().passed
    }

    /// The sign-in address the next **Sign in with publik** opens.
    pub fn embed_url(&self) -> Option<String> {
        self.state().embed_url.clone()
    }

    /// Calls `listener` on every change of screen from now on.
    pub fn subscribe(&self, listener: GateListener) {
        self.listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(listener);
    }

    fn show(&self, view: GateView) {
        self.state().view = view.clone();
        for listener in self
            .listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            listener(&view);
        }
    }

    /// Marks a run as started; `false` when one is under way already (a second Retry press).
    fn start_run(&self) -> bool {
        let mut state = self.state();
        if state.running {
            return false;
        }
        state.running = true;
        true
    }

    /// A run of the gate from step 1 (at start, and **Retry**): `Checking`, then the outcome.
    /// `None` when a run is under way already, which nothing then repeats.
    pub async fn run(&self) -> Option<GateStep> {
        if !self.start_run() {
            return None;
        }
        self.show(GateView::Checking);
        let check = gate_check(self.transport.as_ref(), &self.options).await;
        Some(self.finish(check))
    }

    /// After the sign-in window reached `/embed/done` or was closed: `GET /wallet` again (from
    /// step 1 if the key has gone meanwhile).
    pub async fn after_sign_in(&self) -> Option<GateStep> {
        if !self.start_run() {
            return None;
        }
        self.show(GateView::Checking);
        let fallback = self.embed_url();
        let check = match self.options.resolve(None).credential().cloned() {
            Some(cred) => {
                wallet_check(self.transport.as_ref(), &self.options, &cred, fallback).await
            }
            None => gate_check(self.transport.as_ref(), &self.options).await,
        };
        Some(self.finish(check))
    }

    /// Applies a run's outcome: the status reads the wallet, the screen and the address change.
    fn finish(&self, check: GateCheck) -> GateStep {
        if let (Some(wallet), Some(status)) = (&check.wallet, &self.status) {
            status.on_wallet(wallet);
        }
        {
            let mut state = self.state();
            state.running = false;
            if check.embed_url.is_some() {
                state.embed_url = check.embed_url.clone();
            }
            if check.step == GateStep::Passed {
                state.passed = true;
            }
        }
        if let GateStep::Show(view) = &check.step {
            self.show(view.clone());
        }
        check.step
    }

    /// **Sign in with publik**: the address the sign-in window opens, and the screen becomes
    /// `SigningIn`; or, for an address that window may not show (or none), the screen becomes
    /// `Failed` with [`BAD_SIGN_IN_ADDRESS`] and nothing opens.
    pub fn begin_sign_in(&self) -> Option<String> {
        let base = self
            .options
            .resolve(None)
            .credential()
            .map(|c| c.base_url.clone())
            .unwrap_or_else(|| self.options.base_url.clone());
        let (view, url) = sign_in(&self.embed_url().unwrap_or_default(), &base);
        self.show(view);
        url
    }

    /// The sign-in window could not be made.
    pub fn sign_in_not_opened(&self) {
        self.show(GateView::Failed {
            message: SIGN_IN_NOT_OPENED.to_string(),
        });
    }

    /// After Sign out: the gate has not passed, and the next run starts from step 1.
    pub fn signed_out(&self) {
        {
            let mut state = self.state();
            state.passed = false;
            state.embed_url = None;
        }
        self.show(GateView::Checking);
    }
}

// ---------------------------------------------------------------------------------------------
// Start-up's order (Scope 1), without Tauri.

/// What start-up asks of the desktop, so its order can be checked without Tauri: `lib.rs`
/// implements it over the real windows and shortcut.
pub trait StartUpHost: Send + Sync {
    /// Opens the window `label` (made if it is not there, brought forward if it is).
    fn open_window(&self, label: &str) -> Result<(), String>;
    /// Closes the window `label`, if it is open.
    fn close_window(&self, label: &str);
    /// Registers the check shortcut (unless Redpen is paused).
    fn register_shortcut(&self);
    /// What follows: the full tray menu, the checker made ready, and once per launch the
    /// welcome window on the first start, the update check and usage counting.
    fn started(&self);
}

/// Redpen proper, once the gate has passed (or in a run without one): the hidden popup, then the
/// check shortcut, then the rest.
pub fn start_redpen(host: &dyn StartUpHost) -> Result<(), String> {
    host.open_window(POPUP)?;
    host.register_shortcut();
    host.started();
    Ok(())
}

/// Start-up in the order of Scope 1. With the gate (`gated`): the gate window and one run of
/// the gate, and nothing else until it passes; the screen start-up then waits on is returned.
/// Once it passes, or without the gate: [`start_redpen`], and `None`.
pub async fn start_up_with(
    gate: &GateService,
    gated: bool,
    host: &dyn StartUpHost,
) -> Result<Option<GateView>, String> {
    if gated {
        host.open_window(GATE)?;
        match gate.run().await {
            Some(GateStep::Passed) => {
                host.close_window(SIGN_IN);
                host.close_window(GATE);
            }
            Some(GateStep::Show(view)) => return Ok(Some(view)),
            None => return Ok(Some(gate.view())),
        }
    }
    start_redpen(host)?;
    Ok(None)
}

/// Stands in for the desktop in [`start_up`]: windows are named to `opened`, and the check
/// shortcut of the default settings goes to `registrar`.
struct StandIn {
    registrar: Arc<dyn HotkeyRegistrar>,
    opened: Arc<dyn Fn(&str) + Send + Sync>,
}

impl StartUpHost for StandIn {
    fn open_window(&self, label: &str) -> Result<(), String> {
        (self.opened)(label);
        Ok(())
    }

    fn close_window(&self, _label: &str) {}

    fn register_shortcut(&self) {
        let check = Settings::default().hotkeys.check;
        if Hotkeys::new(&check)
            .start(self.registrar.as_ref(), false)
            .is_err()
        {
            tracing::info!("the check shortcut was not registered");
        }
    }

    fn started(&self) {}
}

/// One start-up as the shell runs it, with the desktop stood in for: `opened` hears the label of
/// each window asked for and `registrar` each registration of the check shortcut, in order;
/// every request goes to `t`. The gate runs in a build with an app token outside `--smoke`.
/// Returns the gate screen start-up waits on, or `None` once Redpen started.
pub async fn start_up(
    t: Arc<dyn HttpTransport>,
    o: PublikOptions,
    mode: Mode,
    registrar: Arc<dyn HotkeyRegistrar>,
    opened: Arc<dyn Fn(&str) + Send + Sync>,
) -> Option<GateView> {
    let gated = mode != Mode::Smoke && o.app_token.is_some();
    let gate = GateService::without_status(t, o);
    let host = StandIn { registrar, opened };
    start_up_with(&gate, gated, &host).await.unwrap_or(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::publik::installs_body;
    use redpen_core::clock::FakeClock;
    use redpen_core::net::{FakeEntry, FakeTransport};
    use redpen_core::provider::SecretString;
    use serde_json::json;

    const BASE: &str = "https://publikhq.com/api/v1";
    const TOKEN: &str = "pat_redpen_fake";
    const ID: &str = "00000000-0000-4000-8000-000000000001";

    fn options(dir: &std::path::Path, token: Option<&str>) -> PublikOptions {
        PublikOptions {
            credential_path: dir.join("publik").join("apps").join("redpen.json"),
            app_token: token.map(str::to_string),
            base_url: BASE.into(),
            app_version: "0.1.0".into(),
            new_install_id: || ID.into(),
            env: |_| None,
        }
    }

    fn installs() -> HttpRequest {
        HttpRequest::post_json(
            format!("{BASE}/installs"),
            installs_body(TOKEN, "0.1.0", ID),
        )
    }

    fn wallet() -> HttpRequest {
        HttpRequest::get(format!("{BASE}/wallet"))
    }

    fn created() -> serde_json::Value {
        json!({"key": "pk_live_a", "base_url": BASE, "install_id": ID,
               "claim_state": "anonymous",
               "embed_url": "https://publikhq.com/embed/sign-in/from-installs"})
    }

    fn save_key(o: &PublikOptions) {
        Credential {
            key: Some(SecretString::from("pk_live_a")),
            install_id: ID.into(),
            ..Credential::default()
        }
        .save(&o.credential_path)
        .unwrap();
    }

    fn routes(t: &FakeTransport) -> Vec<String> {
        t.requests_seen()
            .iter()
            .map(|r| format!("{} {}", r.method, redpen_core::net::request_path(&r.url)))
            .collect()
    }

    #[tokio::test]
    async fn a_new_computer_provisions_then_reads_the_wallet_and_passes_when_claimed() {
        let dir = tempfile::tempdir().unwrap();
        let o = options(dir.path(), Some(TOKEN));
        let t = FakeTransport::scripted(vec![
            FakeEntry::reply(&installs(), 201, created()),
            FakeEntry::reply(&wallet(), 200, json!({"claim_state": "claimed"})),
        ]);
        let (step, embed) = gate_step(&t, &o).await;
        assert_eq!(step, GateStep::Passed);
        assert_eq!(
            embed.as_deref(),
            Some("https://publikhq.com/embed/sign-in/from-installs")
        );
        assert_eq!(routes(&t), ["POST /installs", "GET /wallet"]);
        // The wallet request carries the new key, marked secret.
        let auth = &t.requests_seen()[1].headers[0];
        assert!(auth.1.is_secret());
    }

    #[tokio::test]
    async fn anonymous_shows_sign_in_with_the_wallets_address() {
        let dir = tempfile::tempdir().unwrap();
        let o = options(dir.path(), Some(TOKEN));
        save_key(&o);
        let t = FakeTransport::scripted(vec![FakeEntry::reply(
            &wallet(),
            200,
            json!({"wallet": {"claim_state": "anonymous",
                   "embed_url": "https://publikhq.com/embed/sign-in/from-wallet"}}),
        )]);
        let (step, embed) = gate_step(&t, &o).await;
        assert_eq!(step, GateStep::Show(GateView::SignIn));
        assert_eq!(
            embed.as_deref(),
            Some("https://publikhq.com/embed/sign-in/from-wallet")
        );
        assert_eq!(routes(&t), ["GET /wallet"]);
    }

    #[tokio::test]
    async fn no_answer_or_a_5xx_is_unreachable_and_a_refusal_fails_with_its_message() {
        for (entry, view) in [
            (
                FakeEntry::failing(&installs(), TransportError::Offline),
                GateView::Unreachable,
            ),
            (
                FakeEntry::failing(&installs(), TransportError::Timeout),
                GateView::Unreachable,
            ),
            (
                FakeEntry::reply(&installs(), 503, json!({})),
                GateView::Unreachable,
            ),
            (
                FakeEntry::reply(&installs(), 403, json!({"error": {"code": "forbidden"}})),
                GateView::Failed {
                    message:
                        "publik API could not set up this computer (403). Use your own key for now."
                            .into(),
                },
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let o = options(dir.path(), Some(TOKEN));
            let t = FakeTransport::scripted(vec![entry]);
            assert_eq!(gate_step(&t, &o).await.0, GateStep::Show(view.clone()));
            assert_eq!(t.requests_seen().len(), 1, "{view:?}: one request");
        }
        for (entry, view) in [
            (
                FakeEntry::failing(&wallet(), TransportError::Tls("x".into())),
                GateView::Unreachable,
            ),
            (
                FakeEntry::reply(&wallet(), 502, json!({})),
                GateView::Unreachable,
            ),
            (
                FakeEntry::reply(&wallet(), 403, json!({"error": {"message": "No."}})),
                GateView::Failed {
                    message: "publik API 403: No.".into(),
                },
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let o = options(dir.path(), Some(TOKEN));
            save_key(&o);
            let t = FakeTransport::scripted(vec![entry]);
            assert_eq!(gate_step(&t, &o).await.0, GateStep::Show(view.clone()));
            assert_eq!(t.requests_seen().len(), 1, "{view:?}: one request");
        }
    }

    #[tokio::test]
    async fn a_revoked_key_is_forgotten_so_retry_provisions_again() {
        let dir = tempfile::tempdir().unwrap();
        let o = options(dir.path(), Some(TOKEN));
        save_key(&o);
        let t = FakeTransport::scripted(vec![FakeEntry::reply(
            &wallet(),
            401,
            json!({"error": {"code": "key_revoked"}}),
        )]);
        let (step, _) = gate_step(&t, &o).await;
        assert_eq!(
            step,
            GateStep::Show(GateView::Failed {
                message: "publik API disconnected this computer.".into()
            })
        );
        let kept = Credential::load(&o.credential_path).unwrap();
        assert!(!kept.has_key());
        assert_eq!(kept.install_id, ID);
    }

    fn service(
        dir: &std::path::Path,
        entries: Vec<FakeEntry>,
    ) -> (Arc<FakeTransport>, GateService) {
        let t = Arc::new(FakeTransport::scripted(entries));
        let status = Arc::new(StatusStore::new(
            &dir.join("data"),
            Arc::new(FakeClock::at(0)),
        ));
        let gate = GateService::new(t.clone(), options(dir, Some(TOKEN)), status);
        (t, gate)
    }

    #[tokio::test]
    async fn the_service_signs_in_then_reads_the_wallet_again_and_passes() {
        let dir = tempfile::tempdir().unwrap();
        let (t, gate) = service(
            dir.path(),
            vec![
                FakeEntry::reply(&installs(), 201, created()),
                FakeEntry::reply(&wallet(), 200, json!({"claim_state": "anonymous"})),
                FakeEntry::reply(
                    &wallet(),
                    200,
                    json!({"claim_state": "claimed",
                    "remaining_percent": 82.3}),
                ),
            ],
        );
        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink = heard.clone();
        gate.subscribe(Box::new(move |v| sink.lock().unwrap().push(v.clone())));
        assert_eq!(gate.view(), GateView::Checking);
        assert_eq!(gate.run().await, Some(GateStep::Show(GateView::SignIn)));
        assert!(!gate.has_passed());
        // The wallet gave no address, so the POST /installs one is opened.
        assert_eq!(
            gate.begin_sign_in().as_deref(),
            Some("https://publikhq.com/embed/sign-in/from-installs")
        );
        assert_eq!(gate.view(), GateView::SigningIn);
        assert_eq!(gate.after_sign_in().await, Some(GateStep::Passed));
        assert!(gate.has_passed());
        assert_eq!(routes(&t), ["POST /installs", "GET /wallet", "GET /wallet"]);
        assert_eq!(
            *heard.lock().unwrap(),
            [
                GateView::Checking,
                GateView::SignIn,
                GateView::SigningIn,
                GateView::Checking
            ]
        );
    }

    #[tokio::test]
    async fn an_address_the_window_may_not_show_is_never_opened() {
        let dir = tempfile::tempdir().unwrap();
        let mut body = created();
        body["embed_url"] = json!("http://publikhq.com/embed/sign-in/plain");
        let (_t, gate) = service(
            dir.path(),
            vec![
                FakeEntry::reply(&installs(), 201, body),
                FakeEntry::reply(&wallet(), 200, json!({"claim_state": "anonymous"})),
            ],
        );
        gate.run().await;
        assert_eq!(gate.begin_sign_in(), None);
        assert_eq!(
            gate.view(),
            GateView::Failed {
                message: BAD_SIGN_IN_ADDRESS.into()
            }
        );
    }

    #[test]
    fn the_screens_serialise_as_the_interface_reads_them() {
        assert_eq!(
            serde_json::to_value(GateView::SigningIn).unwrap(),
            json!({"screen": "signing_in"})
        );
        assert_eq!(
            serde_json::to_value(GateView::Failed {
                message: "m".into()
            })
            .unwrap(),
            json!({"screen": "failed", "message": "m"})
        );
    }
}
