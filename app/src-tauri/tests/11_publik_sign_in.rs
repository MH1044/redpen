//! Module 11 tests in the app crate (docs/modules/11-publik-sign-in-and-usage.md, Acceptance
//! tests, bullets 1 to 13): the gate at start-up, its screens and the sign-in address, the tray
//! while signed out, usage counting (Publik's telemetry v1) with its switches and its shared
//! install id, the listing scan's strings in `publik.rs`, consent at the first AI action, the use
//! line in place of money, the plan link of a 402, and Sign out. A test named `tNN_…` covers
//! bullet NN, `e_…` an error path the Scope introduces, `s_…` a Scope bullet the numbered list
//! leaves implicit, and `iN_…` invariant N of docs/ARCHITECTURE.md §7, which this module states
//! for start-up. The core's half (bullet 14, the 402's new fields) is in
//! crates/redpen-core/tests/11_publik_402.rs.
//!
//! Expected values come from the spec (Scope 1 to 11, Interfaces, the screens' table, the
//! Settings text), docs/PUBLIK-CONTRACT.md §5 and §8, module 03's error mapping
//! (docs/modules/03-publik.md, `map_publik_error` and the provisioning messages), Publik's
//! skills/telemetry.md and skills/api.md (read on 2026-12-07) for the request, the body, the
//! switches and `telemetry.json`, /developers for the GET /wallet shares, RFC 9562 §5.4 for a
//! version 4 UUID, RFC 3986 §3.2 for an address's host, and the hand-written answers in
//! tests/cases/11-publik-sign-in-and-usage/ and tests/cases/03-publik/, whose invented values are
//! true by construction (tests/cases/11-publik-sign-in-and-usage/REFERENCE.md). Nothing here is
//! taken from Redpen's own output.
//!
//! No test changes the process environment or depends on it: every function under test takes the
//! environment as a function, the options name the credential, the base URL and the app token,
//! the credential, `telemetry.json` and `consent.json` live in a temporary folder, and the fake
//! app token is put together at run time, so the committed token file stays the only place a
//! `pat_` token can be. No test reaches the network: every request goes to `Script`, which
//! answers each `METHOD path` from its own queue, in order, keeps every request, and fails one it
//! has no answer for as unrecorded, so an extra request or a retry shows. It matches on the path
//! rather than the body's hash because provisioning sends a fresh install id; an answer may be a
//! function of the request, to echo that install id.
//!
//! The spec's Interfaces name `publik.rs`'s new surface, `gate.rs`'s `GateView`, `GateStep` and
//! `gate_step`, the commands and the tray's ids. The Scope also describes behaviour without
//! naming its function: start-up's order around the gate, the press of Sign in with publik, the
//! usage loop, `PUBLIK_TELEMETRY_URL`, the debug line, the Settings switch's answer, the tray
//! menu while signed out, the plagiarism footer and the plan link. Those calls are gathered in
//! `mod api`, so a different name changes one line there and no expected value.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::task::{Poll, Waker};
use std::time::Duration;

use redpen_app::publik::{PublikOptions, PublikService, StatusStore};
use redpen_app::resolver::RedpenResolver;
use redpen_core::clock::{Clock, FakeClock, Sleeper};
use redpen_core::net::{
    Body, HeaderValue, HttpRequest, HttpResponse, HttpTransport, Method, TransportError,
    canonical_json, request_hash, request_path,
};
use redpen_core::provider::{
    AiError, ExposeSecret, ProviderKind, ProviderResolver, SecretString, map_publik_error,
};
use redpen_core::store::Settings;
use redpen_core::store::settings::ChatChoice;
use serde_json::{Value, json};

use api::{GateStep, GateView, HotkeyRegistrar, UsageEvent, UsageSwitch};

// ---------------------------------------------------------------------------------------------
// The spec's Interfaces, and the calls the Scope describes without naming them.

mod api {
    use std::path::Path;
    use std::sync::Arc;

    use redpen_app::publik::{LinkKind, PublikOptions, PublikService};
    use redpen_core::clock::{Clock, Sleeper};
    use redpen_core::net::HttpTransport;
    use redpen_core::plagiarism::report::PlagiarismReport;
    use redpen_core::provider::SecretString;
    use serde::Serialize;
    use serde_json::Value;

    pub use redpen_app::commands::publik::PlanOpener;
    pub use redpen_app::gate::{GateStep, GateView, StartUpHost, gate_step};
    pub use redpen_app::hotkeys::HotkeyRegistrar;
    pub use redpen_app::publik::{
        APP_SLUG, APP_VERSION, INSTALLS_ENDPOINT, TELEMETRY_URL, USAGE_INTERVAL, USAGE_TIMEOUT,
        UsageEvent, UsageSwitch, consent_path, openable_embed_url, publik_dir_from, send_usage,
        set_usage_setting, sign_in_done, telemetry_install_id, telemetry_path, usage_body,
        usage_switch, use_line,
    };

    fn json<T: Serialize>(value: &T) -> Value {
        serde_json::to_value(value).expect("the value serialises")
    }

    /// One start-up of the shell, in the order of Scope 1, with Tauri's windows and the check
    /// shortcut stood in for: `opened` hears the label of each window asked for and `registrar`
    /// each registration of the check shortcut, as they happen; every request goes to `t`.
    /// `smoke` is a `--smoke` run. Returns the gate screen start-up waits on, or `None` once
    /// start-up went on (the gate passed, or there was no gate).
    pub async fn start_up(
        t: Arc<dyn HttpTransport>,
        o: PublikOptions,
        smoke: bool,
        registrar: Arc<dyn HotkeyRegistrar>,
        opened: Arc<dyn Fn(&str) + Send + Sync>,
    ) -> Option<GateView> {
        let mode = if smoke {
            redpen_app::Mode::Smoke
        } else {
            redpen_app::Mode::Normal
        };
        redpen_app::gate::start_up(t, o, mode, registrar, opened).await
    }

    /// **Sign in with publik** on the gate, with the sign-in address `embed_url` and the API
    /// base URL `base_url` (Scope 3): the screen the gate shows next, and the address the
    /// sign-in window opens, if it opens one.
    pub fn press_sign_in(embed_url: &str, base_url: &str) -> (GateView, Option<String>) {
        redpen_app::gate::sign_in(embed_url, base_url)
    }

    /// Where usage events go (Scope 5): `PUBLIK_TELEMETRY_URL` when it is `https`, or `http` on
    /// a loopback host, else `TELEMETRY_URL`.
    pub fn telemetry_url(env: &dyn Fn(&str) -> Option<String>) -> String {
        redpen_app::publik::telemetry_url_from(env)
    }

    /// The line `PUBLIK_TELEMETRY_DEBUG=1` prints for one attempt; `None` for a transport error.
    pub fn debug_line(event: UsageEvent, status: Option<u16>) -> String {
        redpen_app::publik::usage_debug_line(event, status)
    }

    /// Usage counting as the shell runs it once the gate has passed (Scope 5): `app_opened`,
    /// then `active_session` after each wait of the sleeper, for as long as it runs; the switch
    /// read before every event from `env` and `consent.json` in the publik folder `dir`, the
    /// install id from `telemetry.json` there (`created_at` from `clock`), the install key as
    /// the bearer, the address from [`telemetry_url`].
    pub async fn count_usage(
        t: &dyn HttpTransport,
        sleeper: &dyn Sleeper,
        clock: &dyn Clock,
        key: &SecretString,
        dir: &Path,
        env: &(dyn Fn(&str) -> Option<String> + Send + Sync),
    ) {
        let url = telemetry_url(env);
        redpen_app::publik::keep_counting(t, sleeper, clock, &url, Some(key), dir, env).await
    }

    /// What `usage_counting_get` answers for this switch, in a build with (`shown`) or without
    /// an app token: `{"switch", "shown"}`.
    pub fn usage_counting_view(switch: UsageSwitch, shown: bool) -> Value {
        json(&redpen_app::commands::settings::usage_counting_view(
            switch, shown,
        ))
    }

    /// The tray menu while signed out (Scope 4): each item's id, label and whether it is
    /// enabled, top to bottom.
    pub fn signed_out_menu() -> Vec<(String, String, bool)> {
        redpen_app::tray::signed_out_items()
            .into_iter()
            .map(|item| (item.id.to_string(), item.label, item.enabled))
            .collect()
    }

    /// A plagiarism report as the popup receives it, after a check on publik API whose use line
    /// is `use_line` (Scope 10).
    pub fn plagiarism_view(report: PlagiarismReport, use_line: Option<&str>) -> Value {
        json(&redpen_app::commands::plagiarism::PlagiarismView::new(
            report,
            use_line.map(str::to_string),
        ))
    }

    /// The address `open_account_link("plan")` shows in the sign-in window, or why there is
    /// none. The kind is read as the interface sends it.
    pub fn plan_link(s: &PublikService) -> Result<String, String> {
        let kind: LinkKind = serde_json::from_value(Value::from("plan"))
            .map_err(|e| format!("the kind `plan` is not read: {e}"))?;
        s.account_link(kind).map_err(|e| format!("{e:?}"))
    }

    /// **Get a plan** as `open_account_link("plan")` runs it, with the desktop stood in for by
    /// `opener`: the place [`PublikService::plan_target`] chose, shown through `opener`. `Some`
    /// of what hears a new sign-in window go, `None` when nothing is to be waited for, or the
    /// error the interface receives.
    pub async fn get_plan(
        s: &PublikService,
        opener: &dyn PlanOpener,
    ) -> Result<Option<std::sync::mpsc::Receiver<()>>, Value> {
        let target = s.plan_target().await.map_err(|e| json(&e))?;
        redpen_app::commands::publik::show_plan(target, &s.base_url(), opener).map_err(|e| json(&e))
    }

    /// A whole launch as the shell wires it (lib.rs): the gate over `t`, its `GET /wallet`
    /// answers read by `status`, and start-up in the order of Scope 1 through `host`, whose
    /// `started` begins usage counting as the shell's does. The screen start-up waits on, or
    /// `None` once Redpen started.
    pub async fn launch(
        t: Arc<dyn HttpTransport>,
        o: PublikOptions,
        status: Arc<redpen_app::publik::StatusStore>,
        host: &dyn StartUpHost,
    ) -> Option<GateView> {
        let gated = o.app_token.is_some();
        let gate = redpen_app::gate::GateService::new(t, o, status);
        redpen_app::gate::start_up_with(&gate, gated, host)
            .await
            .unwrap_or_else(|e| panic!("start-up failed: {e}"))
    }

    /// Usage counting for one run, as the shell makes it: over `t`, waiting with `sleeper`, the
    /// publik folder `dir`, `created_at` from `clock`, the install key from `o`'s credential.
    pub fn usage_counter(
        t: Arc<dyn HttpTransport>,
        sleeper: Arc<dyn Sleeper>,
        clock: Arc<dyn Clock>,
        o: PublikOptions,
        dir: &Path,
    ) -> redpen_app::publik::UsageCounter {
        redpen_app::publik::UsageCounter::new(t, sleeper, clock, o, Some(dir.to_path_buf()))
    }

    /// What the shell runs once Redpen has started: `app_opened`, then an `active_session` every
    /// 30 minutes, for as long as Redpen runs and is signed in.
    pub async fn keep_counting(counter: &redpen_app::publik::UsageCounter) {
        let signed_in = || true;
        counter.keep_counting(None, &signed_in).await
    }

    /// The address `open_account_link("top_up")` hands to the system browser.
    pub fn top_up_link(s: &PublikService) -> Result<String, String> {
        let kind: LinkKind =
            serde_json::from_value(Value::from("top_up")).map_err(|e| e.to_string())?;
        s.account_link(kind).map_err(|e| format!("{e:?}"))
    }

    /// **Sign out of publik** (Scope 11): module 03's revoke, the key forgotten.
    pub async fn sign_out(s: &PublikService) {
        s.disconnect().await;
    }

    /// The gate as the shell keeps it for one run of Redpen, here without a status store.
    pub fn gate_service(
        t: Arc<dyn HttpTransport>,
        o: PublikOptions,
    ) -> redpen_app::gate::GateService {
        redpen_app::gate::GateService::without_status(t, o)
    }

    /// The gate after the sign-in window could not be made.
    pub fn sign_in_window_not_made(gate: &redpen_app::gate::GateService) {
        gate.sign_in_not_opened();
    }

    /// `usage_counting_set(on)` for a build whose publik folder is `dir`: the answer the
    /// interface receives, or the error it receives.
    pub fn usage_counting_set(
        t: Arc<dyn HttpTransport>,
        sleeper: Arc<dyn Sleeper>,
        clock: Arc<dyn Clock>,
        o: PublikOptions,
        dir: &Path,
        on: bool,
    ) -> Result<Value, Value> {
        let counter =
            redpen_app::publik::UsageCounter::new(t, sleeper, clock, o, Some(dir.to_path_buf()));
        redpen_app::commands::settings::set_usage_counting(&counter, on)
            .map(|answer| json(&answer))
            .map_err(|e| e.0)
    }
}

// ---------------------------------------------------------------------------------------------
// Expected values.

/// The fake publik API key of contract test 16, and one for `PUBLIK_API_KEY`.
const KEY: &str = "pk_live_a";
const ENV_KEY: &str = "pk_live_b";
const BASE: &str = "https://publikhq.com/api/v1";
const INSTALLS: &str = "POST /installs";
const WALLET: &str = "GET /wallet";
const REVOKE: &str = "POST /installs/revoke";
/// `https://publikhq.com/api/v1/telemetry`, as the transport's route names it (module 00's
/// `request_path` drops the `/api/v1` base).
const TELEMETRY: &str = "POST /telemetry";
/// The install of module 03's fake 201s, kept in the credential.
const INSTALL_ID: &str = "5f0c8a52-6e0b-4c55-9a3e-2a3f1d9b7c11";
/// A fresh install id for `POST /installs`, a version 4 UUID (RFC 9562 §5.4).
const NEW_INSTALL_ID: &str = "0b7e6f2c-3d4a-4e5f-8a9b-1c2d3e4f5a6b";
/// The shared install id of `telemetry.json`: version 4 (third group starts with 4), variant
/// 10xx (fourth group starts with b), lower case.
const TELEMETRY_ID: &str = "7d2e9b14-58c3-4f0a-b6d1-2c9e8f7a6b5d";
const TELEMETRY_ID_UPPER: &str = "7D2E9B14-58C3-4F0A-B6D1-2C9E8F7A6B5D";
/// A second version 4 UUID, for an id made for one run only.
const RUN_ID: &str = "c4a1e2f3-9b8d-4c7e-a6f5-0d1e2c3b4a59";
const CLAIM_URL: &str = "https://publikhq.com/claim/fake-claim-token";
/// The sign-in addresses of the fake answers.
const INSTALLS_EMBED: &str = "https://publikhq.com/embed/sign-in/fake-installs-ticket";
const WALLET_EMBED: &str = "https://publikhq.com/embed/sign-in/fake-wallet-ticket";
/// The workspace version (0.1.0 when these tests were written), with no leading `v`.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// A generic label, never the hostname (module 03, A2).
const DEVICE_NAME: &str = if cfg!(windows) {
    "Windows PC"
} else {
    "Linux PC"
};
/// 2026-09-21T14:13:20Z (tests/cases/02-provider-layer/REFERENCE.md).
const T0: i64 = 1_790_000_000_000;
const T0_RFC3339: &str = "2026-09-21T14:13:20Z";
/// The default check shortcut (docs/ARCHITECTURE.md §4).
const SHORTCUT: &str = "Ctrl+Alt+R";

// The gate's screens (Scope 2 and 3).
const SIGN_IN_ADDRESS_REFUSED: &str =
    "publik sent a sign-in address Redpen can't open. Try again later.";

// Decided during implementation (the spec's Design notes).
const SIGN_IN_WINDOW_NOT_MADE: &str = "Redpen could not open the sign-in window. Try again.";
const USAGE_NOT_SAVED: &str = "Redpen could not save this choice. Try again.";

// Module 03's mapping.
const MSG_DISCONNECTED: &str = "publik API disconnected this computer.";
/// docs/modules/03-publik.md, Design notes (Provisioning): a key was minted but the credential
/// cannot be written.
const MSG_NOT_SAVED: &str =
    "Redpen could not save the publik API setup on this computer. Use your own key for now.";
/// docs/modules/03-publik.md, `open_account_link`: the system browser could not be started.
const MSG_BROWSER_NOT_OPENED: &str = "Redpen could not open your browser.";

// Usage counting (Scope 5; skills/telemetry.md §3 and §6).
const THIRTY_MINUTES: Duration = Duration::from_secs(30 * 60);

/// A fake app token of the contract's shape, `pat_<slug>_…`, put together at run time.
fn fake_token() -> String {
    ["pat", "redpen", "fake"].join("_")
}

fn new_install_id() -> String {
    NEW_INSTALL_ID.to_string()
}

fn telemetry_id() -> String {
    TELEMETRY_ID.to_string()
}

fn run_id() -> String {
    RUN_ID.to_string()
}

/// No environment variable is set.
fn no_env(_: &str) -> Option<String> {
    None
}

/// `PUBLIK_API_KEY` is set.
fn env_with_key(name: &str) -> Option<String> {
    (name == "PUBLIK_API_KEY").then(|| ENV_KEY.to_string())
}

/// An environment holding exactly `pairs`.
fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + Send + Sync + use<> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |name: &str| map.get(name).cloned()
}

/// What `os` holds for this computer (skills/telemetry.md §3).
fn expected_os() -> &'static str {
    if cfg!(windows) { "windows" } else { "linux" }
}

/// What `arch` holds for this computer, or `None` when it is left out (Scope 5).
fn expected_arch() -> Option<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Some("x64"),
        "aarch64" => Some("arm64"),
        _ => None,
    }
}

/// A version 4 UUID in lowercase hex (RFC 9562 §5.4).
fn is_v4(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        && groups[2].starts_with('4')
        && groups[3].starts_with(['8', '9', 'a', 'b'])
}

// ---------------------------------------------------------------------------------------------
// Folders and options.

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temporary folder")
}

/// The credential where the contract puts it, under a publik folder in `root`.
fn credential_file(root: &Path) -> PathBuf {
    root.join("publik").join("apps").join("redpen.json")
}

/// The publik folder in `root` (`%LOCALAPPDATA%\publik\` or `$XDG_CONFIG_HOME/publik/`).
fn publik_dir(root: &Path) -> PathBuf {
    root.join("publik")
}

/// The options of a build with (`token`) or without an app token, its credential in `root`, no
/// `PUBLIK_*` variable, publik's base URL and a fixed fresh install id.
#[allow(clippy::needless_update)]
fn options(root: &Path, token: bool) -> PublikOptions {
    PublikOptions {
        credential_path: credential_file(root),
        app_token: token.then(fake_token),
        base_url: BASE.to_string(),
        app_version: VERSION.to_string(),
        new_install_id,
        env: no_env,
        ..PublikOptions::current()
    }
}

/// The credential file of an install made with the fake 201.
fn credential(key: Option<&str>) -> Value {
    let mut fields = json!({
        "base_url": BASE,
        "install_id": INSTALL_ID,
        "claim_url": CLAIM_URL,
        "claim_state": "anonymous",
        "add_credit_url": "https://publikhq.com/account/add-credit",
        "cost_sentence": "A typical rewrite costs less than one cent, paid from this computer's publik balance.",
        "balance_micros": 0
    });
    if let Some(key) = key {
        fields["key"] = json!(key);
    }
    fields
}

fn write_json(path: &Path, value: &Value) {
    fs::create_dir_all(path.parent().expect("a parent folder")).expect("the folder");
    fs::write(path, value.to_string()).expect("the file is written");
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{} could not be read: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{} is not JSON: {e}", path.display()))
}

/// Settings with this AI provider, shared as the app shares them.
fn settings(chat: Option<ChatChoice>) -> Arc<RwLock<Settings>> {
    let mut s = Settings::default();
    s.providers.chat = chat;
    Arc::new(RwLock::new(s))
}

/// What the publik commands work on, as the app builds it: this transport and these options,
/// Settings saved in `root/config`, the status in `root/data`, read at `clock`'s time.
fn service(
    t: Arc<dyn HttpTransport>,
    o: PublikOptions,
    root: &Path,
    chat: Option<ChatChoice>,
    clock: Arc<dyn Clock>,
) -> (PublikService, Arc<RwLock<Settings>>) {
    let shared = settings(chat);
    let s = PublikService::new(
        t,
        o,
        root.join("config"),
        shared.clone(),
        Arc::new(StatusStore::new(&root.join("data"), clock)),
    );
    (s, shared)
}

fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::at(T0))
}

// ---------------------------------------------------------------------------------------------
// Fake responses.

fn cases_dir(module: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/cases")
        .join(module)
}

/// A `*.fake.json` file: `{"about", "status", "headers", "body"}`; this module's, or
/// `03-publik/<name>` for module 03's.
fn fake_file(name: &str) -> Value {
    let (module, name) = name
        .split_once('/')
        .unwrap_or(("11-publik-sign-in-and-usage", name));
    let path = cases_dir(module).join(format!("{name}.fake.json"));
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} could not be read: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}.fake.json is not JSON: {e}"))
}

fn fake_body(name: &str) -> Value {
    fake_file(name)["body"].clone()
}

/// The response of a fake file, its body edited by `edit` first; a `null` body is none.
fn fake_with(name: &str, edit: impl FnOnce(&mut Value)) -> Reply {
    let file = fake_file(name);
    let status = file["status"]
        .as_u64()
        .and_then(|s| u16::try_from(s).ok())
        .unwrap_or_else(|| panic!("{name}.fake.json has no status"));
    let headers = file["headers"]
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(k, v)| {
                    let value = v.as_str().unwrap_or_else(|| panic!("{name}: header {k}"));
                    (k.to_ascii_lowercase(), value.to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    let mut body = file["body"].clone();
    edit(&mut body);
    Ok(HttpResponse {
        status,
        headers,
        body: if body.is_null() {
            Vec::new()
        } else {
            serde_json::to_vec(&body).expect("a JSON value serialises")
        },
    })
}

fn fake(name: &str) -> Reply {
    fake_with(name, |_| {})
}

/// An error answer with this status, `error.code` and `error.message`.
fn error_answer(status: u16, code: &str, message: Option<&str>) -> Reply {
    let mut error = json!({"type": code, "code": code});
    if let Some(m) = message {
        error["message"] = json!(m);
    }
    Ok(HttpResponse {
        status,
        headers: Vec::new(),
        body: serde_json::to_vec(&json!({ "error": error })).expect("serialises"),
    })
}

/// A fake 201 to `POST /installs` that gives back the install id it was sent.
fn echoing(name: &'static str) -> impl Fn(&HttpRequest) -> Reply + Send + Sync + 'static {
    move |req| {
        let sent = body(req)["install_id"].clone();
        fake_with(name, |b| b["install_id"] = sent)
    }
}

// ---------------------------------------------------------------------------------------------
// A scripted transport.

type Reply = Result<HttpResponse, TransportError>;
type Answer = Box<dyn Fn(&HttpRequest) -> Reply + Send + Sync>;
/// What happened, in order: requests (`METHOD path`), windows (`window <label>`) and
/// registrations of the check shortcut (`shortcut <combination>`).
type Log = Arc<Mutex<Vec<String>>>;

#[derive(Default)]
struct Script {
    answers: Mutex<HashMap<String, VecDeque<Answer>>>,
    seen: Mutex<Vec<HttpRequest>>,
    log: Log,
}

impl Script {
    fn logging_to(log: &Log) -> Self {
        Self {
            log: log.clone(),
            ..Self::default()
        }
    }

    fn on(self, route: &str, reply: Reply) -> Self {
        self.on_fn(route, move |_| reply.clone())
    }

    fn on_fn(
        self,
        route: &str,
        answer: impl Fn(&HttpRequest) -> Reply + Send + Sync + 'static,
    ) -> Self {
        self.answers
            .lock()
            .expect("answers are not poisoned")
            .entry(route.to_string())
            .or_default()
            .push_back(Box::new(answer));
        self
    }

    fn requests(&self) -> Vec<HttpRequest> {
        self.seen.lock().expect("log is not poisoned").clone()
    }

    fn routes(&self) -> Vec<String> {
        self.requests().iter().map(route).collect()
    }
}

#[async_trait::async_trait]
impl HttpTransport for Script {
    async fn send(&self, req: HttpRequest) -> Reply {
        self.seen
            .lock()
            .expect("log is not poisoned")
            .push(req.clone());
        self.log
            .lock()
            .expect("log is not poisoned")
            .push(route(&req));
        let next = self
            .answers
            .lock()
            .expect("answers are not poisoned")
            .get_mut(&route(&req))
            .and_then(VecDeque::pop_front);
        match next {
            Some(reply_to) => reply_to(&req),
            None => Err(TransportError::Unrecorded {
                hash: request_hash(&req),
                path: request_path(&req.url),
            }),
        }
    }
}

fn route(req: &HttpRequest) -> String {
    format!("{} {}", req.method, request_path(&req.url))
}

fn header<'a>(req: &'a HttpRequest, name: &str) -> Option<&'a HeaderValue> {
    req.headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
}

fn body(req: &HttpRequest) -> Value {
    match &req.body {
        Body::Json(v) => v.clone(),
        Body::Empty => Value::Null,
    }
}

/// The key travels only as `Authorization: Bearer <key>`, a secret header value: never in the
/// URL, the body or another header (contract §6; Scope 5).
fn key_only_as_bearer(req: &HttpRequest, key: &str) {
    let auth = header(req, "authorization")
        .unwrap_or_else(|| panic!("{} has no Authorization header", route(req)));
    assert_eq!(auth.expose(), format!("Bearer {key}"), "{}", route(req));
    assert!(
        auth.is_secret(),
        "{}: the header is a secret value",
        route(req)
    );
    assert!(
        !req.url.contains(key),
        "{}: the key is in the URL",
        route(req)
    );
    assert!(
        !canonical_json(&body(req)).contains(key),
        "{}: the key is in the body",
        route(req)
    );
    for (name, value) in &req.headers {
        if !name.eq_ignore_ascii_case("authorization") {
            assert!(!value.expose().contains(key), "the key is in {name}");
        }
    }
}

/// The gate's step as JSON: `"passed"`, or the screen it shows.
fn step(s: &GateStep) -> Value {
    match s {
        GateStep::Passed => json!("passed"),
        GateStep::Show(view) => serde_json::to_value(view).expect("GateView serialises"),
    }
}

fn failed(message: &str) -> Value {
    json!({"screen": "failed", "message": message})
}

fn switch_name(s: &UsageSwitch) -> &'static str {
    match s {
        UsageSwitch::On => "on",
        UsageSwitch::OffByEnvironment => "off_by_environment",
        UsageSwitch::OffBySetting => "off_by_setting",
    }
}

// ---------------------------------------------------------------------------------------------
// Start-up's stand-ins: the check shortcut and a sleeper that stops.

/// Registers every combination asked for and writes each registration to the log.
struct Registrar {
    log: Log,
    held: Mutex<Vec<String>>,
}

impl Registrar {
    fn logging_to(log: &Log) -> Arc<Self> {
        Arc::new(Self {
            log: log.clone(),
            held: Mutex::new(Vec::new()),
        })
    }
}

impl HotkeyRegistrar for Registrar {
    fn register(&self, hotkey: &str) -> Result<(), String> {
        self.log
            .lock()
            .expect("log is not poisoned")
            .push(format!("shortcut {hotkey}"));
        self.held
            .lock()
            .expect("held is not poisoned")
            .push(hotkey.to_string());
        Ok(())
    }

    fn unregister(&self, hotkey: &str) {
        self.held
            .lock()
            .expect("held is not poisoned")
            .retain(|h| h != hotkey);
    }

    fn registered(&self) -> Vec<String> {
        self.held.lock().expect("held is not poisoned").clone()
    }
}

/// One start-up through [`api::start_up`], failing rather than hanging if it never returns.
async fn started(
    t: Arc<Script>,
    o: PublikOptions,
    smoke: bool,
    registrar: Arc<Registrar>,
    opened: Arc<dyn Fn(&str) + Send + Sync>,
) -> Option<GateView> {
    tokio::time::timeout(
        Duration::from_secs(20),
        api::start_up(t, o, smoke, registrar, opened),
    )
    .await
    .expect("start-up returned: it waits on the gate or goes on, never on usage counting")
}

/// Writes the label of each window asked for to the log.
fn window_log(log: &Log) -> Arc<dyn Fn(&str) + Send + Sync> {
    let log = log.clone();
    Arc::new(move |label: &str| {
        log.lock()
            .expect("log is not poisoned")
            .push(format!("window {label}"))
    })
}

/// A flag a test can wait on.
#[derive(Default)]
struct Reached {
    done: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Reached {
    fn set(&self) {
        self.done.store(true, Ordering::SeqCst);
        if let Some(w) = self.waker.lock().expect("waker is not poisoned").take() {
            w.wake();
        }
    }

    fn wait(&self) -> impl Future<Output = ()> + '_ {
        std::future::poll_fn(move |cx| {
            if self.done.load(Ordering::SeqCst) {
                return Poll::Ready(());
            }
            *self.waker.lock().expect("waker is not poisoned") = Some(cx.waker().clone());
            if self.done.load(Ordering::SeqCst) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }
}

type SleepHook = Box<dyn Fn(usize) + Send + Sync>;

/// A sleeper whose first `ends` waits end at once and whose next never ends. It records every
/// duration asked for and how many requests `t` had seen at that moment, and runs `hook` with
/// the wait's number (1, 2, …) before it ends, so a test can change a switch between events.
struct CountingSleeper {
    ends: usize,
    t: Arc<Script>,
    hook: SleepHook,
    asked: Mutex<Vec<(Duration, usize)>>,
    reached: Reached,
}

impl CountingSleeper {
    fn new(ends: usize, t: &Arc<Script>, hook: SleepHook) -> Self {
        Self {
            ends,
            t: t.clone(),
            hook,
            asked: Mutex::new(Vec::new()),
            reached: Reached::default(),
        }
    }

    fn durations(&self) -> Vec<Duration> {
        self.asked
            .lock()
            .expect("asked is not poisoned")
            .iter()
            .map(|(d, _)| *d)
            .collect()
    }

    fn requests_at_each_wait(&self) -> Vec<usize> {
        self.asked
            .lock()
            .expect("asked is not poisoned")
            .iter()
            .map(|(_, n)| *n)
            .collect()
    }
}

#[async_trait::async_trait]
impl Sleeper for CountingSleeper {
    async fn sleep(&self, d: Duration) {
        let n = {
            let mut asked = self.asked.lock().expect("asked is not poisoned");
            asked.push((d, self.t.requests().len()));
            asked.len()
        };
        (self.hook)(n);
        if n > self.ends {
            self.reached.set();
            std::future::pending::<()>().await;
        }
    }
}

fn no_hook() -> SleepHook {
    Box::new(|_| {})
}

/// Runs usage counting until the sleeper's last wait (or until it returns by itself), with the
/// key `KEY`, the publik folder `dir` and the environment `env`.
async fn count(
    t: &Arc<Script>,
    sleeper: &CountingSleeper,
    dir: &Path,
    env: &(dyn Fn(&str) -> Option<String> + Send + Sync),
) {
    let key = SecretString::from(KEY.to_string());
    let clock = FakeClock::at(T0);
    let counting = api::count_usage(t.as_ref(), sleeper, &clock, &key, dir, env);
    let stop = sleeper.reached.wait();
    let both = async {
        let mut counting: Pin<Box<dyn Future<Output = ()> + '_>> = Box::pin(counting);
        let mut stop: Pin<Box<dyn Future<Output = ()> + '_>> = Box::pin(stop);
        std::future::poll_fn(move |cx| {
            if counting.as_mut().poll(cx).is_ready() || stop.as_mut().poll(cx).is_ready() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await
    };
    tokio::time::timeout(Duration::from_secs(20), both)
        .await
        .expect("usage counting reached the sleeper's last wait");
}

/// The events of the usage requests a script saw, in order.
fn events(t: &Script) -> Vec<String> {
    t.requests()
        .iter()
        .filter(|r| route(r) == TELEMETRY)
        .map(|r| body(r)["event"].as_str().unwrap_or_default().to_string())
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Bullet 1: the gate at start-up.

// Bullet 1: a build with an app token and no credential sends `POST /installs` (module 03's
// body, the generic device label) and then `GET /wallet` with the new key; `claimed` passes.
#[tokio::test]
async fn t01_a_token_build_without_a_credential_provisions_then_reads_the_wallet_and_passes() {
    let root = temp();
    let t = Script::default()
        .on_fn(INSTALLS, echoing("installs-201-embed"))
        .on(WALLET, fake("wallet-claimed"));
    let (next, _) = api::gate_step(&t, &options(root.path(), true)).await;
    assert_eq!(step(&next), json!("passed"));
    assert_eq!(t.routes(), [INSTALLS, WALLET], "one request each, in order");

    let reqs = t.requests();
    assert_eq!(reqs[0].url, "https://publikhq.com/api/v1/installs");
    assert!(
        header(&reqs[0], "authorization").is_none(),
        "no auth header"
    );
    let sent = body(&reqs[0]);
    assert_eq!(sent["app_token"], fake_token());
    assert_eq!(sent["app_slug"], "redpen");
    assert_eq!(sent["app_version"], VERSION);
    assert_eq!(sent["device_name"], DEVICE_NAME);
    assert_eq!(sent["install_id"], NEW_INSTALL_ID);
    assert_eq!(sent["dialects"], json!(["chat_completions"]));
    assert_eq!(reqs[1].url, "https://publikhq.com/api/v1/wallet");
    assert_eq!(reqs[1].method, Method::Get);
    key_only_as_bearer(&reqs[1], KEY);

    // The credential was written before the wallet was read, with the new key.
    let saved = read_json(&credential_file(root.path()));
    assert_eq!(saved["key"], KEY);
    assert_eq!(saved["install_id"], NEW_INSTALL_ID);
}

// Bullet 1 (Scope 1, step 1): a saved credential is loaded, not provisioned again: only
// `GET /wallet`.
#[tokio::test]
async fn t01_a_saved_credential_is_loaded_and_only_the_wallet_is_read() {
    let root = temp();
    write_json(&credential_file(root.path()), &credential(Some(KEY)));
    let t = Script::default().on(WALLET, fake("wallet-claimed"));
    let (next, _) = api::gate_step(&t, &options(root.path(), true)).await;
    assert_eq!(step(&next), json!("passed"));
    assert_eq!(t.routes(), [WALLET]);
    key_only_as_bearer(&t.requests()[0], KEY);
}

// Bullet 1: before `GET /wallet` answers `claimed`, no window but the gate's is asked for and the
// check shortcut is not registered; once it has, start-up goes on: the popup, then the shortcut.
#[tokio::test]
async fn t01_no_window_but_the_gates_before_the_gate_passes_and_the_shortcut_only_after() {
    let root = temp();
    let log: Log = Log::default();
    let t = Arc::new(
        Script::logging_to(&log)
            .on_fn(INSTALLS, echoing("installs-201-embed"))
            .on(WALLET, fake("wallet-claimed"))
            .on(TELEMETRY, fake("telemetry-204")),
    );
    let waiting = started(
        t.clone(),
        options(root.path(), true),
        false,
        Registrar::logging_to(&log),
        window_log(&log),
    )
    .await;
    assert_eq!(waiting, None, "start-up went on once the gate passed");

    let log = log.lock().expect("log is not poisoned").clone();
    let passed_at = log
        .iter()
        .position(|e| e == WALLET)
        .unwrap_or_else(|| panic!("the gate read the wallet: {log:?}"));
    let provisioned_at = log
        .iter()
        .position(|e| e == INSTALLS)
        .unwrap_or_else(|| panic!("the gate provisioned: {log:?}"));
    assert!(
        provisioned_at < passed_at,
        "provisioning comes before the wallet: {log:?}"
    );
    for e in &log[..passed_at] {
        if let Some(label) = e.strip_prefix("window ") {
            assert_eq!(label, "gate", "a window before the gate passed: {log:?}");
        }
        assert!(
            !e.starts_with("shortcut "),
            "the shortcut before the gate passed: {log:?}"
        );
    }
    let after = &log[passed_at..];
    assert!(
        after.iter().any(|e| e == "window popup"),
        "start-up went on with the hidden popup: {log:?}"
    );
    assert!(
        after
            .iter()
            .any(|e| e.strip_prefix("shortcut ") == Some(SHORTCUT)),
        "the shortcut registered after the gate passed: {log:?}"
    );
}

// Bullet 1 (Scope 1 and 2): while `GET /wallet` says `anonymous`, start-up waits on the gate's
// Sign in screen: no window but the gate's, no shortcut.
#[tokio::test]
async fn t01_while_signed_out_start_up_waits_on_the_gate() {
    let root = temp();
    let log: Log = Log::default();
    let t = Arc::new(
        Script::logging_to(&log)
            .on_fn(INSTALLS, echoing("installs-201-embed"))
            .on(WALLET, fake("wallet-anonymous")),
    );
    let waiting = started(
        t.clone(),
        options(root.path(), true),
        false,
        Registrar::logging_to(&log),
        window_log(&log),
    )
    .await;
    assert_eq!(waiting, Some(GateView::SignIn));
    let log = log.lock().expect("log is not poisoned").clone();
    for e in &log {
        if let Some(label) = e.strip_prefix("window ") {
            assert_eq!(label, "gate", "{log:?}");
        }
        assert!(!e.starts_with("shortcut "), "{log:?}");
        assert_ne!(
            e, TELEMETRY,
            "nothing is counted before the gate passes: {log:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Invariants 1 and 2: what a whole first launch sends.

/// Start-up's desktop for a whole launch: each window asked for, the check shortcut and the
/// start of Redpen proper go to the log, and `started` begins usage counting on a task of its
/// own, as the shell's `started` does.
struct LaunchDesktop {
    log: Log,
    usage: Arc<redpen_app::publik::UsageCounter>,
    counting: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl api::StartUpHost for LaunchDesktop {
    fn open_window(&self, label: &str) -> Result<(), String> {
        self.log
            .lock()
            .expect("log is not poisoned")
            .push(format!("window {label}"));
        Ok(())
    }

    fn close_window(&self, _label: &str) {}

    fn register_shortcut(&self) {
        self.log
            .lock()
            .expect("log is not poisoned")
            .push(format!("shortcut {SHORTCUT}"));
    }

    fn started(&self) {
        self.log
            .lock()
            .expect("log is not poisoned")
            .push("started".to_string());
        let usage = self.usage.clone();
        let task = tokio::spawn(async move { api::keep_counting(&usage).await });
        *self.counting.lock().expect("counting is not poisoned") = Some(task);
    }
}

// Invariants 1 and 2 (docs/ARCHITECTURE.md §7, as ADR-0011 states them for start-up): a whole
// first launch of a build with an app token, on a computer with no credential and no
// `telemetry.json`, sends exactly `POST /installs` with contract §5's body, `GET /wallet` with no
// body, and, once the gate has passed and Redpen has started, one `app_opened` with exactly the
// seven fields of telemetry v1 (six on an unknown architecture). None of them carries text, and
// nothing else is sent before the first `active_session` is due, 30 minutes later.
#[tokio::test]
async fn i1_i2_a_first_launch_with_a_token_sends_the_gate_and_one_app_opened_only() {
    let root = temp();
    let dir = publik_dir(root.path());
    let c = clock();
    let log: Log = Log::default();
    let t = Arc::new(
        Script::logging_to(&log)
            .on_fn(INSTALLS, echoing("installs-201-embed"))
            .on(WALLET, fake("wallet-claimed"))
            .on(TELEMETRY, fake("telemetry-204")),
    );
    let sleeper = Arc::new(CountingSleeper::new(0, &t, no_hook()));
    let o = options(root.path(), true);
    let desktop = LaunchDesktop {
        log: log.clone(),
        usage: Arc::new(api::usage_counter(
            t.clone(),
            sleeper.clone(),
            c.clone(),
            o.clone(),
            &dir,
        )),
        counting: Mutex::new(None),
    };
    let status = Arc::new(StatusStore::new(&root.path().join("data"), c.clone()));
    let waiting = tokio::time::timeout(
        Duration::from_secs(20),
        api::launch(t.clone(), o, status, &desktop),
    )
    .await
    .expect("start-up returned");
    assert_eq!(waiting, None, "the gate passed and Redpen started");
    let counting = desktop
        .counting
        .lock()
        .expect("counting is not poisoned")
        .take()
        .expect("usage counting began once Redpen started");
    tokio::time::timeout(Duration::from_secs(20), sleeper.reached.wait())
        .await
        .expect("usage counting reached its first wait");
    counting.abort();

    // Every request the transport saw, in order.
    assert_eq!(t.routes(), [INSTALLS, WALLET, TELEMETRY]);
    assert_eq!(
        sleeper.durations(),
        [THIRTY_MINUTES],
        "the next event is 30 minutes away"
    );
    assert_eq!(
        sleeper.requests_at_each_wait(),
        [3],
        "nothing else before it"
    );
    let log = log.lock().expect("log is not poisoned").clone();
    let at = |entry: &str| {
        log.iter()
            .position(|e| e == entry)
            .unwrap_or_else(|| panic!("{entry} is not in {log:?}"))
    };
    assert!(at(WALLET) < at("started"), "{log:?}");
    assert!(
        at("started") < at(TELEMETRY),
        "app_opened only once Redpen has started: {log:?}"
    );

    let reqs = t.requests();
    for req in &reqs {
        assert!(!req.url.contains('?'), "{}: a query string", route(req));
    }
    // `POST /installs`: contract §5's body, field for field, and no auth header.
    let installs = &reqs[0];
    assert_eq!(installs.url, "https://publikhq.com/api/v1/installs");
    assert!(
        header(installs, "authorization").is_none(),
        "no auth header"
    );
    assert_eq!(
        body(installs),
        json!({
            "app_token": fake_token(),
            "app_slug": "redpen",
            "app_version": VERSION,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "device_name": DEVICE_NAME,
            "install_id": NEW_INSTALL_ID,
            "disclosure_version": 1,
            "dialects": ["chat_completions"]
        })
    );
    // `GET /wallet`: no body, the new key only as the bearer.
    let wallet = &reqs[1];
    assert_eq!(wallet.url, "https://publikhq.com/api/v1/wallet");
    assert_eq!(wallet.method, Method::Get);
    assert_eq!(body(wallet), Value::Null, "GET /wallet has no body");
    key_only_as_bearer(wallet, KEY);
    // `app_opened`: exactly telemetry v1's fields, the shared install id written on this first
    // launch.
    let opened = &reqs[2];
    assert_eq!(opened.url, "https://publikhq.com/api/v1/telemetry");
    key_only_as_bearer(opened, KEY);
    let shared = read_json(&api::telemetry_path(&dir));
    let id = shared["install_id"]
        .as_str()
        .expect("telemetry.json has an install id");
    assert!(is_v4(id), "{id}");
    let mut expected = json!({
        "v": 1,
        "app": "redpen",
        "install_id": id,
        "event": "app_opened",
        "app_version": VERSION,
        "os": expected_os()
    });
    if let Some(arch) = expected_arch() {
        expected["arch"] = json!(arch);
    }
    assert_eq!(body(opened), expected);
}

// ---------------------------------------------------------------------------------------------
// Bullet 2: anonymous, the sign-in address, done.

// Bullet 2: `anonymous` gives `SignIn`, and the sign-in address is the wallet's `embed_url`, not
// the one `POST /installs` gave.
#[tokio::test]
async fn t02_anonymous_shows_sign_in_with_the_wallets_embed_url() {
    let root = temp();
    let t = Script::default()
        .on_fn(INSTALLS, echoing("installs-201-embed"))
        .on(WALLET, fake("wallet-anonymous"));
    let (next, embed) = api::gate_step(&t, &options(root.path(), true)).await;
    assert_eq!(step(&next), json!({"screen": "sign_in"}));
    assert_eq!(embed.as_deref(), Some(WALLET_EMBED));
    assert_eq!(fake_body("wallet-anonymous")["embed_url"], WALLET_EMBED);
    assert_eq!(t.routes(), [INSTALLS, WALLET]);
}

// Bullet 2 (Scope 3): when that wallet answer has no `embed_url`, the address is the one of the
// `POST /installs` answer.
#[tokio::test]
async fn t02_without_a_wallet_embed_url_the_installs_one_is_used() {
    let root = temp();
    let t = Script::default()
        .on_fn(INSTALLS, echoing("installs-201-embed"))
        .on(
            WALLET,
            fake_with("wallet-anonymous", |b| {
                b.as_object_mut().expect("an object").remove("embed_url");
            }),
        );
    let (next, embed) = api::gate_step(&t, &options(root.path(), true)).await;
    assert_eq!(step(&next), json!({"screen": "sign_in"}));
    assert_eq!(embed.as_deref(), Some(INSTALLS_EMBED));
}

// Bullet 2: once the sign-in window reaches `/embed/done` on the embed host, the gate reads
// `GET /wallet` again (no second `POST /installs`) and passes on `claimed`.
#[tokio::test]
async fn t02_after_sign_in_done_the_gate_reads_the_wallet_again_and_passes() {
    let root = temp();
    let t = Script::default()
        .on_fn(INSTALLS, echoing("installs-201-embed"))
        .on(WALLET, fake("wallet-anonymous"))
        .on(WALLET, fake("wallet-claimed"));
    let o = options(root.path(), true);
    let (first, embed) = api::gate_step(&t, &o).await;
    assert_eq!(step(&first), json!({"screen": "sign_in"}));
    let embed = embed.expect("a sign-in address");
    assert!(api::sign_in_done(
        "https://publikhq.com/embed/done?state=claimed",
        &embed
    ));
    let (second, _) = api::gate_step(&t, &o).await;
    assert_eq!(step(&second), json!("passed"));
    assert_eq!(t.routes(), [INSTALLS, WALLET, WALLET]);
}

// ---------------------------------------------------------------------------------------------
// Bullet 3: unreachable, failed, Retry, no retry by itself.

fn unreachable() -> Value {
    json!({"screen": "unreachable"})
}

// Bullet 3: no connection, a timeout, a TLS failure and a 5xx on `POST /installs` give
// `Unreachable`, after exactly one request: nothing is retried by itself.
#[tokio::test]
async fn t03_no_answer_or_a_5xx_on_installs_is_unreachable_after_one_request() {
    let answers: Vec<(&str, Reply)> = vec![
        ("offline", Err(TransportError::Offline)),
        ("timeout", Err(TransportError::Timeout)),
        ("tls", Err(TransportError::Tls("handshake".into()))),
        ("503", fake("03-publik/installs-503-with-message")),
        ("500", fake("03-publik/installs-500")),
        ("502", error_answer(502, "bad_gateway", None)),
    ];
    for (case, reply) in answers {
        let root = temp();
        let t = Script::default().on(INSTALLS, reply);
        let (next, _) = api::gate_step(&t, &options(root.path(), true)).await;
        assert_eq!(step(&next), unreachable(), "{case}");
        assert_eq!(t.routes(), [INSTALLS], "{case}: one request, no retry");
    }
}

// Bullet 3: the same on `GET /wallet`, with a credential already saved: one wallet request.
#[tokio::test]
async fn t03_no_answer_or_a_5xx_on_the_wallet_is_unreachable_after_one_request() {
    let answers: Vec<(&str, Reply)> = vec![
        ("offline", Err(TransportError::Offline)),
        ("timeout", Err(TransportError::Timeout)),
        ("tls", Err(TransportError::Tls("handshake".into()))),
        ("503", fake("03-publik/chat-503")),
        (
            "500",
            error_answer(500, "internal_error", Some("Something broke.")),
        ),
    ];
    for (case, reply) in answers {
        let root = temp();
        write_json(&credential_file(root.path()), &credential(Some(KEY)));
        let t = Script::default().on(WALLET, reply);
        let (next, _) = api::gate_step(&t, &options(root.path(), true)).await;
        assert_eq!(step(&next), unreachable(), "{case}");
        assert_eq!(t.routes(), [WALLET], "{case}: one request, no retry");
    }
}

// Bullet 3: a 403 gives `Failed` with module 03's message: on `GET /wallet`, "publik API 403:"
// and publik's message; on `POST /installs`, publik's message as it is.
#[tokio::test]
async fn t03_a_403_is_failed_with_module_03s_message() {
    let root = temp();
    write_json(&credential_file(root.path()), &credential(Some(KEY)));
    let t = Script::default().on(
        WALLET,
        error_answer(403, "forbidden", Some("This install is not allowed.")),
    );
    let (next, _) = api::gate_step(&t, &options(root.path(), true)).await;
    assert_eq!(
        step(&next),
        failed("publik API 403: This install is not allowed.")
    );
    assert_eq!(t.routes(), [WALLET]);

    let root = temp();
    let t = Script::default().on(
        INSTALLS,
        error_answer(403, "forbidden", Some("This app token is not allowed.")),
    );
    let (next, _) = api::gate_step(&t, &options(root.path(), true)).await;
    assert_eq!(step(&next), failed("This app token is not allowed."));
    assert_eq!(t.routes(), [INSTALLS]);
}

// Error path (Scope 2): any other non-2xx is `Failed` with its mapped message: a 403
// `install_revoked` on the wallet is module 03's disconnection, a 429 on provisioning publik's
// message, a 403 with no message the provisioning fallback.
#[tokio::test]
async fn e_other_refusals_are_failed_with_their_mapped_messages() {
    let root = temp();
    write_json(&credential_file(root.path()), &credential(Some(KEY)));
    let t = Script::default().on(WALLET, fake("03-publik/chat-403-install-revoked"));
    let (next, _) = api::gate_step(&t, &options(root.path(), true)).await;
    assert_eq!(step(&next), failed(MSG_DISCONNECTED));

    let root = temp();
    let t = Script::default().on(INSTALLS, fake("03-publik/installs-429"));
    let (next, _) = api::gate_step(&t, &options(root.path(), true)).await;
    let message = fake_body("03-publik/installs-429")["error"]["message"]
        .as_str()
        .expect("the fake 429 has a message")
        .to_string();
    assert_eq!(step(&next), failed(&message));
    assert_eq!(t.routes(), [INSTALLS], "a 429 is not retried");

    let root = temp();
    let t = Script::default().on(INSTALLS, error_answer(403, "forbidden", None));
    let (next, _) = api::gate_step(&t, &options(root.path(), true)).await;
    assert_eq!(
        step(&next),
        failed("publik API could not set up this computer (403). Use your own key for now.")
    );
}

// Error path (Scope 2): publik minted a key but the credential cannot be written (its folder is
// a file), so the gate shows `Failed` with module 03's "could not save" message, after one
// `POST /installs` and no `GET /wallet`, and has not passed. Its Retry provisions again from
// step 1, and passes once the credential can be written.
#[tokio::test]
async fn e_a_credential_that_cannot_be_written_is_failed() {
    let root = temp();
    let file = credential_file(root.path());
    let folder = file.parent().expect("a parent folder").to_path_buf();
    fs::create_dir_all(folder.parent().expect("a grandparent folder")).expect("the folder");
    fs::write(&folder, "x").expect("a file where the folder would be");
    let t = Arc::new(
        Script::default()
            .on_fn(INSTALLS, echoing("installs-201-embed"))
            .on_fn(INSTALLS, echoing("installs-201-embed"))
            .on(WALLET, fake("wallet-claimed")),
    );
    let gate = api::gate_service(t.clone(), options(root.path(), true));

    let first = gate.run().await.expect("a run of the gate");
    assert_eq!(step(&first), failed(MSG_NOT_SAVED));
    assert_eq!(
        serde_json::to_value(gate.view()).expect("serialises"),
        failed(MSG_NOT_SAVED)
    );
    assert!(!gate.has_passed());
    assert_eq!(
        t.routes(),
        [INSTALLS],
        "one request, and no wallet read without a credential"
    );
    assert!(!file.exists(), "nothing written");

    fs::remove_file(&folder).expect("the file in the folder's place goes");
    let retry = gate.run().await.expect("a run of the gate");
    assert_eq!(step(&retry), json!("passed"));
    assert_eq!(t.routes(), [INSTALLS, INSTALLS, WALLET]);
    assert_eq!(read_json(&file)["key"], KEY);
}

// Bullet 3: Retry runs the gate again from step 1: after `POST /installs` failed, it provisions
// again; after the wallet failed, it loads the credential saved by then and reads the wallet.
#[tokio::test]
async fn t03_retry_repeats_from_step_1() {
    let root = temp();
    let t = Script::default()
        .on(INSTALLS, Err(TransportError::Offline))
        .on_fn(INSTALLS, echoing("installs-201-embed"))
        .on(WALLET, fake("wallet-claimed"));
    let o = options(root.path(), true);
    let (first, _) = api::gate_step(&t, &o).await;
    assert_eq!(step(&first), unreachable());
    assert_eq!(t.routes(), [INSTALLS]);
    let (retry, _) = api::gate_step(&t, &o).await;
    assert_eq!(step(&retry), json!("passed"));
    assert_eq!(t.routes(), [INSTALLS, INSTALLS, WALLET]);

    let root = temp();
    let t = Script::default()
        .on_fn(INSTALLS, echoing("installs-201-embed"))
        .on(WALLET, fake("03-publik/chat-503"))
        .on(WALLET, fake("wallet-claimed"));
    let o = options(root.path(), true);
    let (first, _) = api::gate_step(&t, &o).await;
    assert_eq!(step(&first), unreachable());
    let (retry, _) = api::gate_step(&t, &o).await;
    assert_eq!(step(&retry), json!("passed"));
    assert_eq!(t.routes(), [INSTALLS, WALLET, WALLET]);
}

// ---------------------------------------------------------------------------------------------
// Bullet 4: no token, --smoke.

// Bullet 4: a build without an app token has no gate and sends nothing at start: start-up goes
// on, no gate window, no request.
#[tokio::test]
async fn t04_a_build_without_an_app_token_runs_no_gate_and_sends_nothing() {
    let root = temp();
    let log: Log = Log::default();
    let t = Arc::new(Script::logging_to(&log));
    let waiting = started(
        t.clone(),
        options(root.path(), false),
        false,
        Registrar::logging_to(&log),
        window_log(&log),
    )
    .await;
    assert_eq!(waiting, None);
    assert!(t.requests().is_empty(), "{:?}", t.routes());
    let log = log.lock().expect("log is not poisoned").clone();
    assert!(!log.iter().any(|e| e == "window gate"), "{log:?}");
}

// Bullet 4: `--smoke` skips the gate even with an app token and a credential, and sends
// nothing.
#[tokio::test]
async fn t04_smoke_runs_no_gate_and_sends_nothing() {
    let root = temp();
    write_json(&credential_file(root.path()), &credential(Some(KEY)));
    let log: Log = Log::default();
    let t = Arc::new(Script::logging_to(&log));
    let waiting = started(
        t.clone(),
        options(root.path(), true),
        true,
        Registrar::logging_to(&log),
        window_log(&log),
    )
    .await;
    assert_eq!(waiting, None);
    assert!(t.requests().is_empty(), "{:?}", t.routes());
    let log = log.lock().expect("log is not poisoned").clone();
    assert!(!log.iter().any(|e| e == "window gate"), "{log:?}");
}

// ---------------------------------------------------------------------------------------------
// Bullet 5: the sign-in window's addresses.

// Bullet 5: `sign_in_done` is true only on the embed address's host with a path that starts
// with `/embed/done`. A host is the authority without userinfo (RFC 3986 §3.2).
#[test]
fn t05_sign_in_done_only_on_the_embed_host_under_embed_done() {
    for done in [
        "https://publikhq.com/embed/done",
        "https://publikhq.com/embed/done?state=claimed",
        "https://publikhq.com/embed/done/claimed",
        "https://publikhq.com/embed/done#top",
    ] {
        assert!(api::sign_in_done(done, WALLET_EMBED), "{done}");
    }
    for not_done in [
        WALLET_EMBED,
        "https://publikhq.com/embed/plan/fake-plan-ticket",
        "https://publikhq.com/",
        "https://publikhq.com/embed/don",
        "https://publikhq.com/other/embed/done",
        "https://publikhq.com/?next=/embed/done",
        "https://publik.example/embed/done",
        "https://publikhq.com.example/embed/done",
        "https://publikhq.com@publik.example/embed/done",
        "not an address",
    ] {
        assert!(!api::sign_in_done(not_done, WALLET_EMBED), "{not_done}");
    }
}

// Bullet 5: `openable_embed_url` opens `https`, and `http` only on a loopback host when the API
// base URL is one; never `http` elsewhere, `file:`, a script or a custom scheme.
#[test]
fn t05_openable_embed_url_refuses_http_off_loopback_files_and_custom_schemes() {
    assert!(api::openable_embed_url(WALLET_EMBED, BASE));
    assert!(api::openable_embed_url(
        "https://publikhq.com/embed/plan/fake-plan-ticket",
        BASE
    ));
    for refused in [
        "http://publikhq.com/embed/sign-in/fake-wallet-ticket",
        "http://127.0.0.1:8123/embed/sign-in/x",
        "http://localhost:8123/embed/sign-in/x",
        "file:///c/embed/sign-in",
        "redpen://embed/sign-in",
        "publik://embed/sign-in",
        "javascript:alert(1)",
        "data:text/html,hello",
        "https://",
        "",
    ] {
        assert!(!api::openable_embed_url(refused, BASE), "{refused}");
    }

    let loopback = "http://127.0.0.1:8123/api/v1";
    assert!(api::openable_embed_url(
        "http://127.0.0.1:8123/embed/sign-in/x",
        loopback
    ));
    assert!(api::openable_embed_url(
        "http://localhost:8123/embed/sign-in/x",
        loopback
    ));
    assert!(api::openable_embed_url(WALLET_EMBED, loopback));
    for refused in [
        "http://publikhq.com/embed/sign-in/x",
        "file:///c/embed/sign-in",
        "redpen://embed/sign-in",
    ] {
        assert!(!api::openable_embed_url(refused, loopback), "{refused}");
    }
}

// Error path (Scope 3): Sign in with publik with an address Redpen cannot open opens nothing and
// shows `Failed` with the spec's sentence; an address it can open shows `SigningIn` and opens
// that address.
#[test]
fn e_a_sign_in_address_that_cannot_be_opened_is_failed() {
    for refused in [
        "http://publikhq.com/embed/sign-in/fake-wallet-ticket",
        "file:///c/embed/sign-in",
        "redpen://embed/sign-in",
    ] {
        let (view, opened) = api::press_sign_in(refused, BASE);
        assert_eq!(
            serde_json::to_value(&view).expect("serialises"),
            failed(SIGN_IN_ADDRESS_REFUSED),
            "{refused}"
        );
        assert_eq!(opened, None, "{refused} was opened");
    }
    let (view, opened) = api::press_sign_in(WALLET_EMBED, BASE);
    assert_eq!(view, GateView::SigningIn);
    assert_eq!(opened.as_deref(), Some(WALLET_EMBED));
}

// Scope 3, an error the Design notes add: when the sign-in window cannot be made, the gate shows
// `failed` with its message (and Retry), tells the gate window, and sends nothing.
#[test]
fn e_a_sign_in_window_that_cannot_be_made_is_failed() {
    let root = temp();
    let t = Arc::new(Script::default());
    let gate = api::gate_service(t.clone(), options(root.path(), true));
    let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
    let sink = heard.clone();
    gate.subscribe(Box::new(move |view| {
        sink.lock()
            .expect("heard is not poisoned")
            .push(serde_json::to_value(view).expect("serialises"));
    }));
    api::sign_in_window_not_made(&gate);
    assert_eq!(
        serde_json::to_value(gate.view()).expect("serialises"),
        failed(SIGN_IN_WINDOW_NOT_MADE)
    );
    assert_eq!(
        *heard.lock().expect("heard is not poisoned"),
        [failed(SIGN_IN_WINDOW_NOT_MADE)]
    );
    assert!(!gate.has_passed());
    assert!(t.requests().is_empty(), "{:?}", t.routes());
}

// Scope 2: each screen serialises as the interface reads it, `{"screen": …}`, with the message
// of `failed`; none carries a key.
#[test]
fn s_the_gate_screens_serialise_by_name() {
    let cases = [
        (GateView::Checking, json!({"screen": "checking"})),
        (GateView::SignIn, json!({"screen": "sign_in"})),
        (GateView::SigningIn, json!({"screen": "signing_in"})),
        (GateView::Unreachable, json!({"screen": "unreachable"})),
        (
            GateView::Failed {
                message: MSG_DISCONNECTED.to_string(),
            },
            failed(MSG_DISCONNECTED),
        ),
    ];
    for (view, expected) in cases {
        let json = serde_json::to_value(&view).expect("serialises");
        assert_eq!(json, expected);
        assert!(!json.to_string().contains("pk_"), "{json}");
    }
}

// Scope 3: the sign-in window is in no capability, so its page can call none of Redpen's
// commands; the gate window is Redpen's own page and gets the core permissions only.
#[test]
fn s_the_gate_has_a_capability_and_the_sign_in_window_none() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
    let default = read_json(&dir.join("default.json"));
    let windows: BTreeSet<&str> = default["windows"]
        .as_array()
        .expect("a list of windows")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        windows,
        BTreeSet::from(["popup", "settings", "welcome", "gate"])
    );
    assert_eq!(default["permissions"], json!(["core:default"]));
    for entry in fs::read_dir(&dir).expect("the capabilities folder") {
        let path = entry.expect("an entry").path();
        let text = fs::read_to_string(&path).expect("a capability file reads");
        assert!(
            !text.contains("publik-signin"),
            "{} names the sign-in window",
            path.display()
        );
    }
}

// Scope 4: while signed out, the tray has only Sign in with publik and Quit Redpen, with the
// ids `sign_in` and `quit`.
#[test]
fn s_the_tray_while_signed_out_has_sign_in_and_quit_only() {
    assert_eq!(
        api::signed_out_menu(),
        [
            (
                "sign_in".to_string(),
                "Sign in with publik".to_string(),
                true
            ),
            ("quit".to_string(), "Quit Redpen".to_string(), true),
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 6: usage counting.

// Bullet 6 (Interfaces): the address, the interval, the timeout and the two events' names.
#[test]
fn t06_the_constants_of_telemetry_v1() {
    assert_eq!(api::TELEMETRY_URL, "https://publikhq.com/api/v1/telemetry");
    assert_eq!(api::USAGE_INTERVAL, THIRTY_MINUTES);
    assert_eq!(api::USAGE_TIMEOUT, Duration::from_secs(5));
    assert_eq!(UsageEvent::AppOpened.as_str(), "app_opened");
    assert_eq!(UsageEvent::ActiveSession.as_str(), "active_session");
    assert_eq!(api::INSTALLS_ENDPOINT, "/api/v1/installs");
    assert_eq!(api::APP_SLUG, "redpen");
}

// Bullet 6: the body has exactly the seven fields of telemetry v1, and six on an unknown
// architecture, `arch` left out.
#[test]
fn t06_the_body_has_exactly_the_seven_fields_or_six_without_an_architecture() {
    let app_version = api::APP_VERSION.trim_start_matches('v');
    assert_eq!(app_version, VERSION);
    assert_eq!(
        api::usage_body(TELEMETRY_ID, UsageEvent::AppOpened, "windows", Some("x64")),
        json!({
            "v": 1,
            "app": "redpen",
            "install_id": TELEMETRY_ID,
            "event": "app_opened",
            "app_version": VERSION,
            "os": "windows",
            "arch": "x64"
        })
    );
    assert_eq!(
        api::usage_body(
            TELEMETRY_ID,
            UsageEvent::ActiveSession,
            "linux",
            Some("arm64")
        ),
        json!({
            "v": 1,
            "app": "redpen",
            "install_id": TELEMETRY_ID,
            "event": "active_session",
            "app_version": VERSION,
            "os": "linux",
            "arch": "arm64"
        })
    );
    let six = api::usage_body(TELEMETRY_ID, UsageEvent::AppOpened, "linux", None);
    assert_eq!(
        six,
        json!({
            "v": 1,
            "app": "redpen",
            "install_id": TELEMETRY_ID,
            "event": "app_opened",
            "app_version": VERSION,
            "os": "linux"
        })
    );
    assert_eq!(six.as_object().expect("an object").len(), 6);
}

// Bullet 6: one send is `POST` to the telemetry address with `Content-Type: application/json`,
// the install key as a secret bearer, a 5-second timeout and exactly the body; it gives the
// answer's status.
#[tokio::test]
async fn t06_send_usage_posts_the_body_with_the_bearer_and_a_5_second_timeout() {
    let t = Script::default().on(TELEMETRY, fake("telemetry-204"));
    let body_sent = api::usage_body(TELEMETRY_ID, UsageEvent::AppOpened, "windows", Some("x64"));
    let key = SecretString::from(KEY.to_string());
    let status = api::send_usage(&t, api::TELEMETRY_URL, Some(&key), &body_sent).await;
    assert_eq!(status, Some(204));
    let reqs = t.requests();
    assert_eq!(reqs.len(), 1);
    let req = &reqs[0];
    assert_eq!(req.method, Method::Post);
    assert_eq!(req.url, "https://publikhq.com/api/v1/telemetry");
    assert_eq!(
        header(req, "content-type").map(HeaderValue::expose),
        Some("application/json")
    );
    key_only_as_bearer(req, KEY);
    assert_eq!(req.timeout, Duration::from_secs(5));
    assert_eq!(body(req), body_sent);
}

// Bullet 6: a 400, a 404 and a transport error change nothing and are not retried: one request
// each, the status (or none) handed back.
#[tokio::test]
async fn t06_a_400_a_404_and_a_transport_error_are_not_retried() {
    let key = SecretString::from(KEY.to_string());
    let body_sent = api::usage_body(TELEMETRY_ID, UsageEvent::ActiveSession, "linux", None);
    let cases: Vec<(Reply, Option<u16>)> = vec![
        (
            error_answer(400, "invalid_request", Some("arch is not allowed.")),
            Some(400),
        ),
        (error_answer(404, "not_found", None), Some(404)),
        (Err(TransportError::Offline), None),
        (Err(TransportError::Timeout), None),
    ];
    for (reply, expected) in cases {
        let t = Script::default().on(TELEMETRY, reply);
        let status = api::send_usage(&t, api::TELEMETRY_URL, Some(&key), &body_sent).await;
        assert_eq!(status, expected);
        assert_eq!(t.routes(), [TELEMETRY], "one request, never retried");
    }
}

// Bullet 6: after the gate, exactly one `app_opened`, then one `active_session` per 30 minutes,
// the first 30 minutes after `app_opened`; each with the install key, this computer's `os` and
// `arch`, and the shared install id of `telemetry.json`.
#[tokio::test]
async fn t06_one_app_opened_then_one_active_session_every_30_minutes() {
    let root = temp();
    let dir = publik_dir(root.path());
    write_json(
        &api::telemetry_path(&dir),
        &json!({"install_id": TELEMETRY_ID, "created_at": T0_RFC3339}),
    );
    let t = Arc::new(
        Script::default()
            .on(TELEMETRY, fake("telemetry-204"))
            .on(TELEMETRY, fake("telemetry-204"))
            .on(TELEMETRY, fake("telemetry-204")),
    );
    let sleeper = CountingSleeper::new(2, &t, no_hook());
    count(&t, &sleeper, &dir, &no_env).await;

    assert_eq!(
        events(&t),
        ["app_opened", "active_session", "active_session"]
    );
    assert_eq!(t.routes(), [TELEMETRY; 3], "nothing but the usage events");
    assert_eq!(sleeper.durations(), [THIRTY_MINUTES; 3]);
    assert_eq!(
        sleeper.requests_at_each_wait(),
        [1, 2, 3],
        "app_opened first, then one event after each 30 minutes"
    );
    for req in t.requests() {
        assert_eq!(req.url, "https://publikhq.com/api/v1/telemetry");
        key_only_as_bearer(&req, KEY);
        assert_eq!(req.timeout, Duration::from_secs(5));
        let sent = body(&req);
        let mut expected = json!({
            "v": 1,
            "app": "redpen",
            "install_id": TELEMETRY_ID,
            "event": sent["event"],
            "app_version": VERSION,
            "os": expected_os()
        });
        if let Some(arch) = expected_arch() {
            expected["arch"] = json!(arch);
        }
        assert_eq!(sent, expected);
    }
}

// Bullet 6: answers change nothing: after a 400, a 404 and no connection the next event is sent
// on time, each event once.
#[tokio::test]
async fn t06_failed_events_change_nothing_and_the_next_one_goes_on_time() {
    let root = temp();
    let dir = publik_dir(root.path());
    let t = Arc::new(
        Script::default()
            .on(TELEMETRY, error_answer(400, "invalid_request", None))
            .on(TELEMETRY, error_answer(404, "not_found", None))
            .on(TELEMETRY, Err(TransportError::Offline))
            .on(TELEMETRY, fake("telemetry-204")),
    );
    let sleeper = CountingSleeper::new(3, &t, no_hook());
    count(&t, &sleeper, &dir, &no_env).await;
    assert_eq!(
        events(&t),
        [
            "app_opened",
            "active_session",
            "active_session",
            "active_session"
        ]
    );
    assert_eq!(
        sleeper.requests_at_each_wait(),
        [1, 2, 3, 4],
        "never retried"
    );
    assert_eq!(sleeper.durations(), [THIRTY_MINUTES; 4]);
}

// Error path (Scope 5): `PUBLIK_TELEMETRY_URL` overrides the address when it is `https`, or
// `http` on a loopback host; anything else is ignored.
#[test]
fn e_publik_telemetry_url_is_used_only_when_https_or_loopback() {
    assert_eq!(api::telemetry_url(&no_env), api::TELEMETRY_URL);
    for kept in [
        "https://telemetry.example.test/api/v1/telemetry",
        "http://127.0.0.1:9000/api/v1/telemetry",
        "http://localhost:9000/api/v1/telemetry",
    ] {
        let env = env_of(&[("PUBLIK_TELEMETRY_URL", kept)]);
        assert_eq!(api::telemetry_url(&env), kept);
    }
    for ignored in [
        "http://telemetry.example.test/api/v1/telemetry",
        "file:///c/telemetry",
        "telemetry.example.test",
        "",
    ] {
        let env = env_of(&[("PUBLIK_TELEMETRY_URL", ignored)]);
        assert_eq!(api::telemetry_url(&env), api::TELEMETRY_URL, "{ignored:?}");
    }
}

// Scope 5: `PUBLIK_TELEMETRY_DEBUG=1` prints one line per attempt, with the status or `failed`.
#[test]
fn s_the_debug_line_names_the_event_and_the_answer() {
    assert_eq!(
        api::debug_line(UsageEvent::AppOpened, Some(204)),
        "publik-telemetry: app_opened -> 204"
    );
    assert_eq!(
        api::debug_line(UsageEvent::ActiveSession, Some(404)),
        "publik-telemetry: active_session -> 404"
    );
    assert_eq!(
        api::debug_line(UsageEvent::ActiveSession, None),
        "publik-telemetry: active_session -> failed"
    );
}

// Scope 12: CI sets `DO_NOT_TRACK=1` in ci.yml and release.yml, so a build machine never counts
// as a user (skills/telemetry.md §6).
#[test]
fn s_ci_sets_do_not_track_on_build_machines() {
    let workflows = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows");
    for name in ["ci.yml", "release.yml"] {
        let text = fs::read_to_string(workflows.join(name))
            .unwrap_or_else(|e| panic!("{name} could not be read: {e}"));
        let sets = text.lines().any(|line| {
            let line = line.trim();
            [
                "DO_NOT_TRACK: 1",
                "DO_NOT_TRACK: \"1\"",
                "DO_NOT_TRACK: '1'",
            ]
            .contains(&line)
        });
        assert!(sets, "{name} does not set DO_NOT_TRACK: 1");
    }
}

// ---------------------------------------------------------------------------------------------
// Bullet 7: the off switches.

// Bullet 7: each off switch turns counting off: `DO_NOT_TRACK` set to anything but empty, `0`
// or `false`; `PUBLIK_TELEMETRY` `0`, `false` or `off`; `consent.json` `"usage": false`.
#[test]
fn t07_each_off_switch_turns_counting_off() {
    let root = temp();
    let consent = api::consent_path(&publik_dir(root.path()));
    for value in ["1", "true", "yes"] {
        let env = env_of(&[("DO_NOT_TRACK", value)]);
        assert_eq!(
            switch_name(&api::usage_switch(&env, &consent)),
            "off_by_environment",
            "DO_NOT_TRACK={value}"
        );
    }
    for value in ["0", "false", "off"] {
        let env = env_of(&[("PUBLIK_TELEMETRY", value)]);
        assert_eq!(
            switch_name(&api::usage_switch(&env, &consent)),
            "off_by_environment",
            "PUBLIK_TELEMETRY={value}"
        );
    }
    write_json(&consent, &json!({"usage": false}));
    assert_eq!(
        switch_name(&api::usage_switch(&no_env, &consent)),
        "off_by_setting"
    );
    // The environment is named first: the Settings switch then says so (Scope 7).
    let env = env_of(&[("DO_NOT_TRACK", "1")]);
    assert_eq!(
        switch_name(&api::usage_switch(&env, &consent)),
        "off_by_environment"
    );
}

// Bullet 7: `DO_NOT_TRACK` empty, `0` or `false` leaves counting on, as do other values of
// `PUBLIK_TELEMETRY`, no `consent.json`, and one with `"usage": true` or without `usage`.
#[test]
fn t07_do_not_track_empty_0_or_false_leaves_counting_on() {
    let root = temp();
    let consent = api::consent_path(&publik_dir(root.path()));
    assert_eq!(switch_name(&api::usage_switch(&no_env, &consent)), "on");
    for value in ["", "0", "false"] {
        let env = env_of(&[("DO_NOT_TRACK", value)]);
        assert_eq!(
            switch_name(&api::usage_switch(&env, &consent)),
            "on",
            "DO_NOT_TRACK={value:?}"
        );
    }
    for value in ["1", "on", "true"] {
        let env = env_of(&[("PUBLIK_TELEMETRY", value)]);
        assert_eq!(
            switch_name(&api::usage_switch(&env, &consent)),
            "on",
            "PUBLIK_TELEMETRY={value}"
        );
    }
    write_json(&consent, &json!({"usage": true}));
    assert_eq!(switch_name(&api::usage_switch(&no_env, &consent)), "on");
    write_json(&consent, &json!({"ai": "allowed"}));
    assert_eq!(switch_name(&api::usage_switch(&no_env, &consent)), "on");
}

// Bullet 7: under each off switch usage counting sends nothing and writes no `telemetry.json`.
#[tokio::test]
async fn t07_an_off_switch_sends_nothing_and_writes_no_telemetry_json() {
    type Env = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;
    let cases: Vec<(&str, Env, bool)> = vec![
        (
            "DO_NOT_TRACK=1",
            Box::new(env_of(&[("DO_NOT_TRACK", "1")])) as Env,
            false,
        ),
        (
            "PUBLIK_TELEMETRY=off",
            Box::new(env_of(&[("PUBLIK_TELEMETRY", "off")])) as Env,
            false,
        ),
        ("consent usage false", Box::new(no_env) as Env, true),
    ];
    for (case, env, consent_off) in cases {
        let root = temp();
        let dir = publik_dir(root.path());
        if consent_off {
            write_json(&api::consent_path(&dir), &json!({"usage": false}));
        }
        let t = Arc::new(Script::default());
        let sleeper = CountingSleeper::new(2, &t, no_hook());
        count(&t, &sleeper, &dir, env.as_ref()).await;
        assert!(t.requests().is_empty(), "{case}: {:?}", t.routes());
        assert!(
            !api::telemetry_path(&dir).exists(),
            "{case}: telemetry.json was written"
        );
    }
}

// Bullet 7: the switch is read before every event: turned off during a run, the next event is
// not sent; turned on again, the one after is.
#[tokio::test]
async fn t07_switching_off_during_a_run_stops_the_next_event() {
    let root = temp();
    let dir = publik_dir(root.path());
    let consent = api::consent_path(&dir);
    let t = Arc::new(
        Script::default()
            .on(TELEMETRY, fake("telemetry-204"))
            .on(TELEMETRY, fake("telemetry-204")),
    );
    let hook_consent = consent.clone();
    let hook: SleepHook = Box::new(move |n| match n {
        1 => write_json(&hook_consent, &json!({"usage": false})),
        2 => write_json(&hook_consent, &json!({"usage": true})),
        _ => {}
    });
    let sleeper = CountingSleeper::new(2, &t, hook);
    count(&t, &sleeper, &dir, &no_env).await;
    assert_eq!(events(&t), ["app_opened", "active_session"]);
    assert_eq!(
        sleeper.requests_at_each_wait(),
        [1, 1, 2],
        "nothing was sent while the switch was off"
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 8: telemetry.json.

const NOW: &str = T0_RFC3339;

// Bullet 8: a missing `telemetry.json` is created with a lower-case version 4 UUID and
// `created_at`, exactly those two fields, also when the publik folder does not exist yet; the
// next read uses it.
#[test]
fn t08_a_missing_telemetry_json_is_created_with_a_v4_id_and_created_at() {
    let root = temp();
    let path = api::telemetry_path(&publik_dir(root.path()));
    assert_eq!(path, publik_dir(root.path()).join("telemetry.json"));
    assert!(!publik_dir(root.path()).exists());
    let id = api::telemetry_install_id(&path, telemetry_id, NOW);
    assert_eq!(id, TELEMETRY_ID);
    assert_eq!(
        read_json(&path),
        json!({"install_id": TELEMETRY_ID, "created_at": NOW})
    );
    // The next run reads it and makes no new one.
    assert_eq!(api::telemetry_install_id(&path, run_id, NOW), TELEMETRY_ID);
    assert_eq!(
        read_json(&path),
        json!({"install_id": TELEMETRY_ID, "created_at": NOW})
    );

    // With the real generator: a fresh lower-case version 4 UUID.
    let root = temp();
    let path = api::telemetry_path(&publik_dir(root.path()));
    let id = api::telemetry_install_id(&path, redpen_app::publik::new_install_id, NOW);
    assert!(is_v4(&id), "{id}");
    assert_eq!(read_json(&path)["install_id"], id);
}

// Bullet 8: an upper-case UUID in `telemetry.json` is used lower-cased.
#[test]
fn t08_an_upper_case_uuid_is_used_lower_cased() {
    let root = temp();
    let path = api::telemetry_path(&publik_dir(root.path()));
    write_json(
        &path,
        &json!({"install_id": TELEMETRY_ID_UPPER, "created_at": "2026-11-06T12:00:00Z"}),
    );
    assert_eq!(api::telemetry_install_id(&path, run_id, NOW), TELEMETRY_ID);
}

// Bullet 8: a `telemetry.json` that holds no valid UUID gives an id for this run only, and is
// not overwritten.
#[test]
fn t08_garbage_gives_a_per_run_id_and_is_not_overwritten() {
    for garbage in [
        "not json at all".to_string(),
        json!({"install_id": "not-a-uuid", "created_at": NOW}).to_string(),
    ] {
        let root = temp();
        let path = api::telemetry_path(&publik_dir(root.path()));
        fs::create_dir_all(publik_dir(root.path())).expect("the folder");
        fs::write(&path, &garbage).expect("written");
        assert_eq!(api::telemetry_install_id(&path, run_id, NOW), RUN_ID);
        assert_eq!(
            fs::read_to_string(&path).expect("still there"),
            garbage,
            "the file was overwritten"
        );
    }
}

// Error path (Scope 5): a `telemetry.json` that cannot be written (its folder is a file) gives an
// id for this run only, without failing.
#[test]
fn e_a_telemetry_json_that_cannot_be_written_gives_a_per_run_id() {
    let root = temp();
    let not_a_folder = root.path().join("publik");
    fs::write(&not_a_folder, "a file where the publik folder would be").expect("written");
    let path = api::telemetry_path(&not_a_folder);
    assert_eq!(api::telemetry_install_id(&path, run_id, NOW), RUN_ID);
}

// Bullet 8: `telemetry.json` is created with mode 0600 on Linux.
#[cfg(unix)]
#[test]
fn t08_telemetry_json_is_mode_0600() {
    use std::os::unix::fs::PermissionsExt;
    let root = temp();
    let path = api::telemetry_path(&publik_dir(root.path()));
    api::telemetry_install_id(&path, telemetry_id, NOW);
    let mode = fs::metadata(&path).expect("created").permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "mode {mode:o}");
}

// Bullet 8: usage counting writes `telemetry.json` at its first event, `created_at` being the
// clock's time in RFC 3339 UTC (T0 is 2026-09-21T14:13:20Z), and sends that id.
#[tokio::test]
async fn t08_counting_creates_telemetry_json_with_the_clocks_time() {
    let root = temp();
    let dir = publik_dir(root.path());
    let t = Arc::new(Script::default().on(TELEMETRY, fake("telemetry-204")));
    let sleeper = CountingSleeper::new(0, &t, no_hook());
    count(&t, &sleeper, &dir, &no_env).await;
    let file = read_json(&api::telemetry_path(&dir));
    let id = file["install_id"]
        .as_str()
        .expect("an install id")
        .to_string();
    assert!(is_v4(&id), "{id}");
    let created = file["created_at"].as_str().expect("created_at").to_string();
    assert!(
        created.starts_with("2026-09-21T14:13:20") && created.ends_with('Z'),
        "{created}"
    );
    assert_eq!(events(&t), ["app_opened"]);
    assert_eq!(body(&t.requests()[0])["install_id"], id);
}

// Scope 5: the publik folder is `%LOCALAPPDATA%\publik\` on Windows and
// `${XDG_CONFIG_HOME:-~/.config}/publik/` on Linux: the folder the credential's `apps` folder is
// in.
#[test]
fn s_the_publik_folder_is_where_the_credential_folder_is() {
    let root = temp();
    let base = root.path().to_path_buf();
    let var = |name: &str| {
        let set = if cfg!(windows) {
            name == "LOCALAPPDATA"
        } else {
            name == "XDG_CONFIG_HOME"
        };
        set.then(|| base.clone().into_os_string())
    };
    let dir = api::publik_dir_from(&var).expect("a publik folder");
    assert_eq!(dir, root.path().join("publik"));
    let credential = redpen_app::publik::credential_path_from(var);
    assert_eq!(
        credential.parent().and_then(Path::parent),
        Some(dir.as_path())
    );
    assert_eq!(api::consent_path(&dir), dir.join("consent.json"));

    #[cfg(not(windows))]
    {
        let home = root.path().join("home");
        let only_home = |name: &str| (name == "HOME").then(|| home.clone().into_os_string());
        assert_eq!(
            api::publik_dir_from(&only_home),
            Some(home.join(".config").join("publik"))
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Bullet 9: the Settings switch.

// Bullet 9: `usage_counting_set(false)` writes `"usage": false` and keeps the other keys of
// `consent.json`; `true` writes `"usage": true`; the switch then reads as written.
#[test]
fn t09_usage_counting_set_keeps_the_other_keys_of_consent_json() {
    let root = temp();
    let consent = api::consent_path(&publik_dir(root.path()));
    let others = json!({"ai": "allowed", "nested": {"kept": [1, 2, 3]}, "version": 2});
    let mut start = others.clone();
    start["usage"] = json!(true);
    write_json(&consent, &start);

    api::set_usage_setting(&consent, false).expect("written");
    let mut expected = others.clone();
    expected["usage"] = json!(false);
    assert_eq!(read_json(&consent), expected);
    assert_eq!(
        switch_name(&api::usage_switch(&no_env, &consent)),
        "off_by_setting"
    );

    api::set_usage_setting(&consent, true).expect("written");
    expected["usage"] = json!(true);
    assert_eq!(read_json(&consent), expected);
    assert_eq!(switch_name(&api::usage_switch(&no_env, &consent)), "on");
}

// Bullet 9 (Scope 7): a missing `consent.json`, and its folder, are created holding the switch.
#[test]
fn t09_a_missing_consent_json_is_created() {
    let root = temp();
    let consent = api::consent_path(&publik_dir(root.path()));
    api::set_usage_setting(&consent, false).expect("written");
    assert_eq!(read_json(&consent), json!({"usage": false}));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&consent)
            .expect("created")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "mode {mode:o}");
    }
}

// Bullet 9: `usage_counting_get` reports `off_by_environment` under `DO_NOT_TRACK`, whatever
// `consent.json` says, and `shown` says whether the build has an app token.
#[test]
fn t09_usage_counting_get_reports_off_by_environment_under_do_not_track() {
    let root = temp();
    let consent = api::consent_path(&publik_dir(root.path()));
    let env = env_of(&[("DO_NOT_TRACK", "1")]);
    for usage in [true, false] {
        api::set_usage_setting(&consent, usage).expect("written");
        let switch = api::usage_switch(&env, &consent);
        assert_eq!(
            api::usage_counting_view(switch, true),
            json!({"switch": "off_by_environment", "shown": true})
        );
    }
    assert_eq!(
        api::usage_counting_view(api::usage_switch(&no_env, &consent), true),
        json!({"switch": "off_by_setting", "shown": true})
    );
    api::set_usage_setting(&consent, true).expect("written");
    assert_eq!(
        api::usage_counting_view(api::usage_switch(&no_env, &consent), true),
        json!({"switch": "on", "shown": true})
    );
    assert_eq!(
        api::usage_counting_view(UsageSwitch::On, false),
        json!({"switch": "on", "shown": false})
    );
}

// Scope 7, an error the Design notes add: `usage_counting_set` answers the new switch when
// `consent.json` is written, and `Invalid` with its message when it cannot be (here the publik
// folder is a file), leaving the file as it was and sending nothing.
#[test]
fn e_a_usage_choice_that_cannot_be_saved_is_refused_with_its_message() {
    let root = temp();
    let t = Arc::new(Script::default());
    let set = |dir: &Path, on: bool| {
        api::usage_counting_set(
            t.clone(),
            Arc::new(redpen_core::clock::FakeSleeper::new()),
            clock(),
            options(root.path(), true),
            dir,
            on,
        )
    };

    let dir = publik_dir(root.path());
    assert_eq!(
        set(&dir, false),
        Ok(json!({"switch": "off_by_setting", "shown": true}))
    );
    assert_eq!(read_json(&api::consent_path(&dir)), json!({"usage": false}));

    let blocked = root.path().join("not-a-folder");
    fs::write(&blocked, "a file where the publik folder would be").expect("written");
    assert_eq!(
        set(&blocked, true),
        Err(json!({"kind": "Invalid", "message": USAGE_NOT_SAVED}))
    );
    assert_eq!(
        fs::read_to_string(&blocked).expect("still there"),
        "a file where the publik folder would be"
    );
    assert!(t.requests().is_empty(), "{:?}", t.routes());
}

// ---------------------------------------------------------------------------------------------
// Bullet 10: the listing scan's strings.

/// Rust source without its comments (line, block and nested block comments, doc comments
/// included), and every string literal's content in code, in order. String, raw string and
/// character literals are read as such, so a `//` inside a string is not a comment and a `"`
/// in a comment or a character literal opens no string.
fn without_comments(src: &str) -> (String, Vec<String>) {
    let c: Vec<char> = src.chars().collect();
    let n = c.len();
    let mut code = String::new();
    let mut literals = Vec::new();
    let mut i = 0;
    while i < n {
        if c[i] == '/' && c.get(i + 1) == Some(&'/') {
            while i < n && c[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c[i] == '/' && c.get(i + 1) == Some(&'*') {
            let mut depth = 0;
            while i < n {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            code.push(' ');
            continue;
        }
        if c[i] == 'r' && matches!(c.get(i + 1), Some('"') | Some('#')) {
            let mut j = i + 1;
            let mut hashes = 0;
            while c.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if c.get(j) == Some(&'"') {
                let start = j + 1;
                let mut k = start;
                while k < n && !(c[k] == '"' && (1..=hashes).all(|h| c.get(k + h) == Some(&'#'))) {
                    k += 1;
                }
                literals.push(c[start..k.min(n)].iter().collect());
                let end = (k + 1 + hashes).min(n);
                code.extend(&c[i..end]);
                i = end;
                continue;
            }
        }
        if c[i] == '"' {
            let start = i + 1;
            let mut k = start;
            while k < n && c[k] != '"' {
                k += if c[k] == '\\' { 2 } else { 1 };
            }
            literals.push(c[start..k.min(n)].iter().collect());
            let end = (k + 1).min(n);
            code.extend(&c[i..end]);
            i = end;
            continue;
        }
        if c[i] == '\'' {
            if c.get(i + 1) == Some(&'\\') {
                let mut k = i + 3;
                while k < n && c[k] != '\'' {
                    k += 1;
                }
                let end = (k + 1).min(n);
                code.extend(&c[i..end]);
                i = end;
                continue;
            }
            if c.get(i + 2) == Some(&'\'') {
                code.extend(&c[i..i + 3]);
                i += 3;
                continue;
            }
        }
        code.push(c[i]);
        i += 1;
    }
    (code, literals)
}

/// Runs of whitespace as one space.
fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// Bullet 10: the reader of comments and literals the next test uses reads them as Rust does.
#[test]
fn t10_the_comment_reader_tells_code_from_comments() {
    let sample = "//! \"app_opened\"\n/* \"active_session\" /* nested \"x\" */ still */\n\
                  const U: &str = \"https://x.test/api\"; // \"/api/v1/telemetry\"\n\
                  let q = '\"'; let e = '\\''; fn f<'a>(x: &'a str) {}\n\
                  let r = r#\"raw \"quoted\" // kept\"#; let s = \"a \\\" b\";";
    let (code, literals) = without_comments(sample);
    assert_eq!(
        literals,
        ["https://x.test/api", "raw \"quoted\" // kept", "a \\\" b"]
    );
    assert!(!code.contains("app_opened"), "{code}");
    assert!(!code.contains("active_session"), "{code}");
    assert!(!code.contains("telemetry"), "{code}");
    assert!(code.contains("fn f<'a>(x: &'a str)"), "{code}");
}

// Bullet 10: `publik.rs` holds, outside comments, the string literals "/api/v1/installs",
// "/api/v1/telemetry", "app_opened" and "active_session", and `pub const APP_SLUG: &str =
// "redpen";`.
#[test]
fn t10_publik_rs_holds_the_listing_scans_strings_in_code() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("publik.rs");
    let src = fs::read_to_string(&path).expect("publik.rs reads");
    let (code, literals) = without_comments(&src);
    for literal in [
        "/api/v1/installs",
        "/api/v1/telemetry",
        "app_opened",
        "active_session",
    ] {
        assert!(
            literals.iter().any(|l| l == literal),
            "publik.rs has no string literal \"{literal}\" outside comments"
        );
    }
    assert!(
        squeezed(&code).contains("pub const APP_SLUG: &str = \"redpen\";"),
        "publik.rs has no `pub const APP_SLUG: &str = \"redpen\";` outside comments"
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 11: consent at the first AI action.

// Bullet 11: while `providers.chat` is unset, an AI action gives `NeedsConsent`, even with a
// credential on disk and with `PUBLIK_API_KEY` set.
#[test]
fn t11_with_no_ai_choice_an_ai_action_needs_consent_even_with_a_credential() {
    let root = temp();
    write_json(&credential_file(root.path()), &credential(Some(KEY)));
    let status = Arc::new(StatusStore::new(&root.path().join("data"), clock()));
    let resolver = RedpenResolver::new(
        settings(None),
        root.path().join("config"),
        options(root.path(), true),
        status.clone(),
    );
    assert_eq!(resolver.chat().unwrap_err(), AiError::NeedsConsent);

    let o = PublikOptions {
        env: env_with_key,
        ..options(root.path(), true)
    };
    let resolver = RedpenResolver::new(settings(None), root.path().join("config"), o, status);
    assert_eq!(resolver.chat().unwrap_err(), AiError::NeedsConsent);
}

// Bullet 11: choosing publik API with a credential sets the choice and runs the pending action
// at once, with no `POST /installs`; the next AI action goes to publik API with that key.
#[tokio::test]
async fn t11_choosing_publik_with_a_credential_runs_the_pending_action_without_provisioning() {
    let root = temp();
    write_json(&credential_file(root.path()), &credential(Some(KEY)));
    // A wallet read while choosing is allowed, not required.
    let t = Arc::new(Script::default().on(WALLET, fake("wallet-claimed")));
    let (s, shared) = service(
        t.clone(),
        options(root.path(), true),
        root.path(),
        None,
        clock(),
    );
    let outcome = s.connect().await.expect("publik API is chosen");
    assert!(outcome.run_pending, "the pending action runs at once");
    assert!(
        !t.routes().iter().any(|r| r == INSTALLS),
        "{:?}",
        t.routes()
    );
    assert!(t.routes().len() <= 1, "{:?}", t.routes());
    assert_eq!(s.settings().providers.chat, Some(ChatChoice::Publik));
    let saved = Settings::load(&root.path().join("config")).expect("settings.json loads");
    assert_eq!(saved.providers.chat, Some(ChatChoice::Publik));

    let resolver = RedpenResolver::new(
        shared,
        root.path().join("config"),
        options(root.path(), true),
        s.status().clone(),
    );
    let p = resolver.chat().expect("publik API");
    assert_eq!(p.kind, ProviderKind::Publik);
    assert_eq!(p.key.as_ref().map(|k| k.expose_secret()), Some(KEY));
}

// Bullet 11 (Scope 8): with no credential, choosing publik API provisions once, as before.
#[tokio::test]
async fn t11_choosing_publik_without_a_credential_provisions_once() {
    let root = temp();
    let t = Arc::new(
        Script::default()
            .on_fn(INSTALLS, echoing("installs-201-embed"))
            .on(WALLET, fake("wallet-claimed")),
    );
    let (s, _) = service(
        t.clone(),
        options(root.path(), true),
        root.path(),
        None,
        clock(),
    );
    s.connect().await.expect("publik API is chosen");
    assert_eq!(
        t.routes().iter().filter(|r| *r == INSTALLS).count(),
        1,
        "{:?}",
        t.routes()
    );
    assert_eq!(s.settings().providers.chat, Some(ChatChoice::Publik));
}

// ---------------------------------------------------------------------------------------------
// Bullet 12: use as a share, never money.

// Bullet 12: the use line from `remaining_percent` in tenths and `prepaid_remaining_percent`,
// whole numbers rounded down, joined by " · "; none without either.
#[test]
fn t12_the_use_line_is_a_share_rounded_down() {
    assert_eq!(
        api::use_line(Some(823), None).as_deref(),
        Some("82% of your plan left")
    );
    assert_eq!(
        api::use_line(None, Some(40)).as_deref(),
        Some("40% prepaid left")
    );
    assert_eq!(
        api::use_line(Some(823), Some(40)).as_deref(),
        Some("82% of your plan left · 40% prepaid left")
    );
    assert_eq!(api::use_line(None, None), None);
    // Rounded down: 99.9% is 99%, 0.9% is 0%; whole shares stay as they are.
    assert_eq!(
        api::use_line(Some(999), None).as_deref(),
        Some("99% of your plan left")
    );
    assert_eq!(
        api::use_line(Some(9), None).as_deref(),
        Some("0% of your plan left")
    );
    assert_eq!(
        api::use_line(Some(1000), Some(100)).as_deref(),
        Some("100% of your plan left · 100% prepaid left")
    );
    assert_eq!(
        api::use_line(Some(0), Some(0)).as_deref(),
        Some("0% of your plan left · 0% prepaid left")
    );
}

/// Every key of a JSON value, at every depth.
fn all_keys(value: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut stack = vec![value];
    while let Some(v) = stack.pop() {
        match v {
            Value::Object(map) => {
                out.extend(map.keys().cloned());
                stack.extend(map.values());
            }
            Value::Array(items) => stack.extend(items),
            _ => {}
        }
    }
    out
}

/// No dollar figure and no balance line: what the interface receives shows use only as a share.
fn no_money(what: &str, value: &Value) {
    let text = value.to_string();
    assert!(!text.contains('$'), "{what} holds a dollar amount: {text}");
    assert!(!text.contains("14.58"), "{what} holds the balance: {text}");
    assert!(
        !all_keys(value).contains("balance_line"),
        "{what} still has balance_line: {text}"
    );
}

// Bullet 12: after `GET /wallet` with both shares, `provider_status` carries the use line and
// no dollar amount; the status object and the refresh's answer hold none either.
#[tokio::test]
async fn t12_the_status_and_provider_status_hold_no_dollar_amount() {
    let root = temp();
    write_json(&credential_file(root.path()), &credential(Some(KEY)));
    let t = Arc::new(Script::default().on(WALLET, fake("wallet-shares")));
    let (s, _) = service(
        t.clone(),
        options(root.path(), true),
        root.path(),
        Some(ChatChoice::Publik),
        clock(),
    );
    let refreshed = s.refresh().await.expect("the wallet was read");
    assert_eq!(t.routes(), [WALLET]);
    no_money(
        "the refresh's answer",
        &serde_json::to_value(&refreshed).expect("serialises"),
    );
    no_money(
        "the status object",
        &serde_json::to_value(s.status().current()).expect("serialises"),
    );
    let provider_status = serde_json::to_value(s.provider_status()).expect("serialises");
    assert_eq!(
        provider_status["use_line"],
        "82% of your plan left · 40% prepaid left"
    );
    no_money("provider_status", &provider_status);
    let on_disk = fs::read_to_string(root.path().join("data").join("status.json"))
        .expect("status.json is written");
    assert!(!on_disk.contains('$'), "{on_disk}");
}

// Bullet 12: a wallet without either share gives no use line.
#[tokio::test]
async fn t12_a_wallet_without_shares_gives_no_use_line() {
    let root = temp();
    write_json(&credential_file(root.path()), &credential(Some(KEY)));
    let t = Arc::new(Script::default().on(WALLET, fake("wallet-claimed")));
    let (s, _) = service(
        t.clone(),
        options(root.path(), true),
        root.path(),
        Some(ChatChoice::Publik),
        clock(),
    );
    s.refresh().await.expect("the wallet was read");
    let provider_status = serde_json::to_value(s.provider_status()).expect("serialises");
    assert!(
        provider_status.get("use_line").is_none_or(Value::is_null),
        "{provider_status}"
    );
    no_money("provider_status", &provider_status);
}

// Bullet 12: choosing publik API answers with no dollar amount and no balance line.
#[tokio::test]
async fn t12_the_connect_outcome_holds_no_dollar_amount() {
    let root = temp();
    let t = Arc::new(
        Script::default()
            .on_fn(INSTALLS, echoing("03-publik/installs-201-funded"))
            .on(WALLET, fake("wallet-shares")),
    );
    let (s, _) = service(
        t.clone(),
        options(root.path(), true),
        root.path(),
        None,
        clock(),
    );
    let outcome = s.connect().await.expect("connected");
    no_money(
        "the connect outcome",
        &serde_json::to_value(&outcome).expect("serialises"),
    );
}

/// A plagiarism report on publik API: two searches, charged one cent each, the core's footer.
fn publik_report(
    provider: &str,
    provider_line: &str,
) -> redpen_core::plagiarism::report::PlagiarismReport {
    let charge = if provider == "publik" {
        json!(20000)
    } else {
        Value::Null
    };
    serde_json::from_value(json!({
        "sentences": [],
        "summary": "Found on the web: 0 of 2 checked sentences",
        "not_checked": [],
        "provider": provider,
        "provider_line": provider_line,
        "searches": 2,
        "charge_micros": charge,
        "stopped_after": null,
        "stop": null
    }))
    .expect("a report reads")
}

// Bullet 12 (Scope 10): the plagiarism footer reads "Searched with publik API · N searches",
// then " · " and the use line when there is one; never what the searches cost.
#[test]
fn t12_the_plagiarism_footer_names_the_searches_and_the_use_line_only() {
    let core_line = "Searched with publik API · 2 searches · $0.02";
    let view = api::plagiarism_view(
        publik_report("publik", core_line),
        Some("82% of your plan left"),
    );
    assert_eq!(
        view["provider_line"],
        "Searched with publik API · 2 searches · 82% of your plan left"
    );
    no_money("the plagiarism report", &view);

    let view = api::plagiarism_view(publik_report("publik", core_line), None);
    assert_eq!(
        view["provider_line"],
        "Searched with publik API · 2 searches"
    );
    no_money("the plagiarism report", &view);

    let own = "Searched with your Brave Search API key · 2 searches";
    let view = api::plagiarism_view(publik_report("own_key", own), Some("82% of your plan left"));
    assert_eq!(view["provider_line"], own);
}

// ---------------------------------------------------------------------------------------------
// Bullet 13: Sign out.

// Bullet 13: Sign out revokes the install key as module 03's disconnect does, forgets it (the
// install id kept), forgets the status, and the next gate step is `SignIn`, provisioning under
// the kept install id.
#[tokio::test]
async fn t13_sign_out_revokes_forgets_the_key_and_returns_the_gate() {
    let root = temp();
    write_json(&credential_file(root.path()), &credential(Some(KEY)));
    let t = Arc::new(
        Script::default()
            .on(REVOKE, fake("03-publik/revoke-200"))
            .on_fn(INSTALLS, echoing("installs-201-embed"))
            .on(WALLET, fake("wallet-anonymous")),
    );
    let (s, _) = service(
        t.clone(),
        options(root.path(), true),
        root.path(),
        Some(ChatChoice::Publik),
        clock(),
    );
    api::sign_out(&s).await;
    assert_eq!(t.routes(), [REVOKE]);
    let reqs = t.requests();
    assert_eq!(reqs[0].url, "https://publikhq.com/api/v1/installs/revoke");
    key_only_as_bearer(&reqs[0], KEY);
    let file = read_json(&credential_file(root.path()));
    assert!(file.get("key").is_none_or(Value::is_null), "{file}");
    assert_eq!(file["install_id"], INSTALL_ID);
    assert!(s.status().current().is_none(), "the status is forgotten");

    let (next, embed) = api::gate_step(t.as_ref(), &options(root.path(), true)).await;
    assert_eq!(step(&next), json!({"screen": "sign_in"}));
    assert_eq!(embed.as_deref(), Some(WALLET_EMBED));
    assert_eq!(t.routes(), [REVOKE, INSTALLS, WALLET]);
    assert_eq!(body(&t.requests()[1])["install_id"], INSTALL_ID);
}

// ---------------------------------------------------------------------------------------------
// Scope 9: the plan link.

/// A 402 of `name`'s body, as the one client maps it.
fn needs_credit(name: &str, edit: impl FnOnce(&mut Value)) -> AiError {
    let mut body = fake_body(name);
    edit(&mut body);
    map_publik_error(402, &serde_json::to_vec(&body).expect("serialises"))
}

/// What the publik commands work on, signed in, at the fake clock `c`.
fn signed_in(root: &Path, c: &Arc<FakeClock>) -> PublikService {
    write_json(&credential_file(root), &credential(Some(KEY)));
    let (s, _) = service(
        Arc::new(Script::default()),
        options(root, true),
        root,
        Some(ChatChoice::Publik),
        c.clone(),
    );
    s
}

// Scope 9: Get a plan (`open_account_link` kind `plan`) shows the 402's `plan_embed_url`, or
// its `embed_url` while that is absent; the top-up link stays the 402's `top_up_url`.
#[test]
fn s_get_a_plan_shows_the_402s_plan_address_or_else_its_embed_url() {
    let root = temp();
    let c = clock();
    let s = signed_in(root.path(), &c);
    s.status()
        .note_error(&needs_credit("chat-402-plan", |_| {}));
    assert_eq!(
        api::plan_link(&s).as_deref(),
        Ok("https://publikhq.com/embed/plan/fake-plan-ticket")
    );
    assert_eq!(
        api::top_up_link(&s).as_deref(),
        Ok("https://publikhq.com/account/add-credit?app=redpen")
    );

    let root = temp();
    let s = signed_in(root.path(), &c);
    s.status().note_error(&needs_credit("chat-402-plan", |b| {
        b["error"]
            .as_object_mut()
            .expect("an error object")
            .remove("plan_embed_url");
    }));
    assert_eq!(
        api::plan_link(&s).as_deref(),
        Ok("https://publikhq.com/embed/sign-in/fake-402-ticket")
    );
}

// Scope 9: a plan address is used at most 30 minutes after its 402 arrived; later it is never
// shown again from memory.
#[test]
fn s_a_plan_address_is_used_at_most_30_minutes() {
    let root = temp();
    let c = clock();
    let s = signed_in(root.path(), &c);
    s.status()
        .note_error(&needs_credit("chat-402-plan", |_| {}));
    c.advance(THIRTY_MINUTES - Duration::from_secs(1));
    assert_eq!(
        api::plan_link(&s).as_deref(),
        Ok("https://publikhq.com/embed/plan/fake-plan-ticket")
    );
    c.advance(Duration::from_secs(2));
    assert_ne!(
        api::plan_link(&s).as_deref(),
        Ok("https://publikhq.com/embed/plan/fake-plan-ticket"),
        "a plan address older than 30 minutes was used"
    );
}

// Scope 9: a plan address is never written to disk: not in `status.json`, not in the
// credential.
#[test]
fn s_a_plan_address_is_never_written_to_disk() {
    let root = temp();
    let c = clock();
    let s = signed_in(root.path(), &c);
    s.status()
        .note_error(&needs_credit("chat-402-plan", |_| {}));
    let mut written = BTreeMap::new();
    for path in [
        root.path().join("data").join("status.json"),
        credential_file(root.path()),
    ] {
        if let Ok(text) = fs::read_to_string(&path) {
            written.insert(path.display().to_string(), text);
        }
    }
    for (path, text) in written {
        assert!(!text.contains("fake-plan-ticket"), "{path}: {text}");
        assert!(!text.contains("/embed/"), "{path}: {text}");
    }
}

/// The desktop for **Get a plan**: notes each address handed to the system browser or to the
/// sign-in window, fails either when told to, and keeps the window's `on_closed`.
#[derive(Default)]
struct PlanDesktop {
    browser_fails: bool,
    window_fails: bool,
    asked: Mutex<Vec<String>>,
    on_closed: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl PlanDesktop {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("asked is not poisoned").clone()
    }

    /// The person closes the sign-in window.
    fn close(&self) {
        let on_closed = self
            .on_closed
            .lock()
            .expect("on_closed is not poisoned")
            .take()
            .expect("a sign-in window is open");
        on_closed();
    }
}

impl api::PlanOpener for PlanDesktop {
    fn browser(&self, url: &str) -> std::io::Result<()> {
        self.asked
            .lock()
            .expect("asked is not poisoned")
            .push(format!("browser {url}"));
        if self.browser_fails {
            Err(std::io::Error::other("no browser"))
        } else {
            Ok(())
        }
    }

    fn sign_in_window(
        &self,
        url: &str,
        _base_url: &str,
        on_closed: Box<dyn FnOnce() + Send>,
    ) -> Result<bool, String> {
        self.asked
            .lock()
            .expect("asked is not poisoned")
            .push(format!("window {url}"));
        if self.window_fails {
            return Err("the window could not be made".to_string());
        }
        *self.on_closed.lock().expect("on_closed is not poisoned") = Some(on_closed);
        Ok(true)
    }
}

// Scope 9, an error the Design notes add: the plan page shows only in Redpen's sign-in window,
// so when that window cannot be made, Get a plan answers `CouldNotOpenWindow` with the gate's
// sentence for the same window (which the popup, the plagiarism stop and Settings show), and the
// plan page is not handed to the browser instead. When the window opens, its closing is heard,
// so the window that asked can read `GET /wallet` again and offer Try again.
#[tokio::test]
async fn e_get_a_plan_when_the_sign_in_window_cannot_be_made_says_so() {
    let root = temp();
    let c = clock();
    let s = signed_in(root.path(), &c);
    s.status()
        .note_error(&needs_credit("chat-402-plan", |_| {}));
    let plan = "window https://publikhq.com/embed/plan/fake-plan-ticket";

    let desktop = PlanDesktop {
        window_fails: true,
        ..PlanDesktop::default()
    };
    let err = api::get_plan(&s, &desktop)
        .await
        .expect_err("the sign-in window could not be made");
    assert_eq!(
        err,
        json!({"kind": "CouldNotOpenWindow", "message": SIGN_IN_WINDOW_NOT_MADE})
    );
    assert_eq!(desktop.asked(), [plan], "nothing went to the browser");

    let desktop = PlanDesktop::default();
    let closed = api::get_plan(&s, &desktop)
        .await
        .expect("the plan page is shown")
        .expect("a sign-in window to wait for");
    assert_eq!(desktop.asked(), [plan]);
    assert!(closed.try_recv().is_err(), "still open");
    desktop.close();
    assert_eq!(closed.try_recv(), Ok(()));
}

// Scope 9 with module 03's error: with neither plan address in the 402 and none from a fresh
// `GET /wallet`, Get a plan hands the single `top_up_url` to the system browser, and a browser
// that cannot be started is `CouldNotOpen`, "Redpen could not open your browser."
#[tokio::test]
async fn e_get_a_plan_without_a_plan_address_when_the_browser_cannot_start() {
    let root = temp();
    let c = clock();
    write_json(&credential_file(root.path()), &credential(Some(KEY)));
    let t = Arc::new(Script::default().on(WALLET, fake("wallet-claimed")));
    let (s, _) = service(
        t.clone(),
        options(root.path(), true),
        root.path(),
        Some(ChatChoice::Publik),
        c.clone(),
    );
    s.status().note_error(&needs_credit("chat-402-plan", |b| {
        let error = b["error"].as_object_mut().expect("an error object");
        error.remove("plan_embed_url");
        error.remove("embed_url");
    }));
    let desktop = PlanDesktop {
        browser_fails: true,
        ..PlanDesktop::default()
    };
    let err = api::get_plan(&s, &desktop)
        .await
        .expect_err("the browser could not be started");
    assert_eq!(
        err,
        json!({"kind": "CouldNotOpen", "message": MSG_BROWSER_NOT_OPENED})
    );
    assert_eq!(
        desktop.asked(),
        ["browser https://publikhq.com/account/add-credit?app=redpen"]
    );
    assert_eq!(t.routes(), [WALLET], "a fresh plan address was looked for");
}
