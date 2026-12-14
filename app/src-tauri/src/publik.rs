//! publik API for Redpen, written from docs/PUBLIK-CONTRACT.md and Publik's published guides
//! (ADR-0011, superseding ADR-0010): the contract's public names, `APP_SLUG = "redpen"`, and rules
//! A1 to A8 of docs/PUBLIK-INTEGRATION.md §2. None of it is copied from Publik's reference
//! module, which states no licence.
//!
//! Module 11 adds what every listed app has: the start-up sign-in (`gate.rs` runs it over
//! [`provision_detailed`] and `GET /wallet`), the sign-in window's addresses
//! ([`openable_embed_url`], [`sign_in_done`]), usage counting with Publik's telemetry v1
//! ([`UsageCounter`]: `app_opened` once per launch after the sign-in, `active_session` every 30
//! minutes, exactly seven fields and no content, off by `DO_NOT_TRACK`, `PUBLIK_TELEMETRY` or
//! `"usage": false` in the shared `consent.json`), the 402 flow's plan page ([`PlanTarget`]),
//! and use shown as a share ([`use_line`]), never as an amount of money. Selected text still
//! leaves only on an explicit action, after the consent view at the first AI action.
//!
//! Where each rule lives:
//!
//! - **A1** the key never reaches the web view: [`Credential`] and [`OwnKey`] hold it as a
//!   `SecretString` whose `Debug` is `***`; every command returns keyless types ([`ConnectOutcome`],
//!   [`PublikStatus`], [`ProviderStatus`], [`ConsentInfo`]).
//! - **A2** `device_name` is [`device_name`]: `Windows PC` or `Linux PC`, never the hostname.
//! - **A3** every request goes over `redpen_core::net::HttpTransport` (reqwest in production,
//!   the fake transport in tests); the key travels only in an `Authorization` header marked
//!   secret.
//! - **A4** chat goes through `redpen_core::provider::AiClient`: [`Credential::provider`] hands it
//!   `{base_url, key, tier}`.
//! - **A5** the status (`status.rs`) is refreshed from `GET /wallet` at start (by the sign-in
//!   gate in a build with an app token; [`PublikService::refresh_at_start`] in one without) and
//!   when Settings opens while publik API is chosen ([`PublikService::refresh`]).
//! - **A6** the tier rule is `redpen_core::provider::tier`; `resolver.rs` feeds it.
//! - **A7** `dialects: ["chat_completions"]` in [`installs_body`].
//! - **A8** [`search`] goes over the transport too and returns `SearchOutcome`; 502 and 504 are
//!   `SearchError::ProviderFailed`.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use redpen_core::clock::{Clock, Sleeper};
use redpen_core::net::{
    Body, HeaderValue, HttpRequest, HttpResponse, HttpTransport, Method, TransportError, url_host,
};
use redpen_core::provider::local::is_local_url;
use redpen_core::provider::publik_errors::{
    self, INSTALL_REVOKED, PROVISION_BUSY_FALLBACK, UNREACHABLE, is_https_link, parse_error_body,
    provision_failed_message,
};
use redpen_core::provider::search::{
    parse_search_answer, publik_search_request, search_error, search_transport_error,
};
use redpen_core::provider::{
    AiError, ClaimState, ProviderKind, ResolvedProvider, SearchError, SearchOutcome,
};
use redpen_core::store::settings::{ChatChoice, RewriteQuality, SearchChoice};
use redpen_core::store::{Settings, SettingsError, local_day};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use crate::status::{PublikStatus, PublikStatusSink, PublikView, StatusStore};
pub use redpen_core::provider::publik_errors::{map_publik_error, top_up_url_from_402};

/// This app's slug on publik.
pub const APP_SLUG: &str = "redpen";
/// The version sent in `POST /installs`.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// publik API's base URL (contract §1).
pub const DEFAULT_BASE_URL: &str = "https://publikhq.com/api/v1";
/// The version of [`DISCLOSURE`] sent as `disclosure_version`.
pub const DISCLOSURE_VERSION: u32 = 1;
/// Shown verbatim under the data-path sentence on the consent view, and accepted, before
/// [`provision`] (contract §3 and §1, Privacy). Redpen's own text (ADR-0010).
pub const DISCLOSURE: &str = "Requests go through publik's servers to a shared AI model account. publik does not train on them and keeps no request bodies beyond a 24-hour fingerprint that stops a request being charged twice. The AI provider's own abuse monitoring applies.";
/// The consent view's title (docs/PUBLIK-INTEGRATION.md §4).
pub const CONSENT_TITLE: &str = "Choose how Redpen uses AI";
/// Redpen's data-path sentence (docs/PUBLIK-INTEGRATION.md §4), character for character.
pub const DATA_PATH: &str = "Checking is done on this computer and needs no AI. Only the text you select and the action you choose go through publik's servers, and only when you press a rewrite button.";
/// When the credential could not be written after a key was minted.
pub const CREDENTIAL_NOT_SAVED: &str =
    "Redpen could not save the publik API setup on this computer. Use your own key for now.";

/// The environment variable that overrides the app token (at build time, and at run time).
pub const ENV_APP_TOKEN: &str = "PUBLIK_APP_TOKEN";
/// The environment variables of contract §4, step 2.
pub const ENV_API_KEY: &str = "PUBLIK_API_KEY";
pub const ENV_BASE_URL: &str = "PUBLIK_API_BASE_URL";

/// publik API's path prefix: the base URL is `https://publikhq.com` followed by it.
pub const API_PREFIX: &str = "/api/v1";
/// The endpoints Redpen uses, as Publik names them. `POST /installs` provisions,
/// `POST /installs/revoke` signs out, `GET /wallet` reads the claim state and the use, and
/// `POST /telemetry` counts the app's use (module 11). The paths below are what follows the
/// prefix, so a base URL ending in `/api/v1` takes them.
pub const INSTALLS_ENDPOINT: &str = "/api/v1/installs";
pub const REVOKE_ENDPOINT: &str = "/api/v1/installs/revoke";
pub const WALLET_ENDPOINT: &str = "/api/v1/wallet";
pub const TELEMETRY_ENDPOINT: &str = "/api/v1/telemetry";
/// `POST /installs`, `POST /installs/revoke` and `GET /wallet` under the base URL.
pub const INSTALLS_PATH: &str = after_api_prefix(INSTALLS_ENDPOINT);
pub const REVOKE_PATH: &str = after_api_prefix(REVOKE_ENDPOINT);
pub const WALLET_PATH: &str = after_api_prefix(WALLET_ENDPOINT);
/// How long a housekeeping request may take (connect 5 s).
pub const HOUSEKEEPING_TIMEOUT: Duration = Duration::from_secs(30);

/// The part of an endpoint after [`API_PREFIX`].
const fn after_api_prefix(endpoint: &'static str) -> &'static str {
    endpoint.split_at(API_PREFIX.len()).1
}

/// The token compiled in by `build.rs`: `publik-app-token.txt`, or `PUBLIK_APP_TOKEN` at build
/// time; empty without one.
const BUILD_APP_TOKEN: &str = env!("REDPEN_PUBLIK_APP_TOKEN");

// ---------------------------------------------------------------------------------------------
// The credential.

/// The per-install credential (contract §3), stored at [`credential_path`] with mode 0600.
/// After Disconnect the key is gone and `install_id` stays, so reconnecting does not create a
/// second install.
#[derive(Clone, Serialize, Deserialize)]
pub struct Credential {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "secret_key")]
    pub key: Option<SecretString>,
    #[serde(default = "default_base_url")]
    pub base_url: String,
    #[serde(default)]
    pub install_id: String,
    #[serde(default)]
    pub claim_url: String,
    #[serde(default)]
    pub claim_state: ClaimState,
    #[serde(default)]
    pub add_credit_url: String,
    #[serde(default)]
    pub cost_sentence: String,
    #[serde(default)]
    pub balance_micros: i64,
}

fn default_base_url() -> String {
    DEFAULT_BASE_URL.to_string()
}

/// No key, publik's base URL, nothing else known.
impl Default for Credential {
    fn default() -> Self {
        Self {
            key: None,
            base_url: default_base_url(),
            install_id: String::new(),
            claim_url: String::new(),
            claim_state: ClaimState::default(),
            add_credit_url: String::new(),
            cost_sentence: String::new(),
            balance_micros: 0,
        }
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credential")
            .field("key", &self.key.as_ref().map(|_| "***"))
            .field("base_url", &self.base_url)
            .field("install_id", &self.install_id)
            .field("claim_state", &self.claim_state)
            .field("balance_micros", &self.balance_micros)
            .finish_non_exhaustive()
    }
}

impl Credential {
    /// Whether the credential holds a usable key.
    pub fn has_key(&self) -> bool {
        self.key
            .as_ref()
            .is_some_and(|k| !k.expose_secret().trim().is_empty())
    }

    /// The provider for a chat call on this credential with `tier` as the model.
    pub fn provider(&self, tier: &str) -> ResolvedProvider {
        ResolvedProvider {
            kind: ProviderKind::Publik,
            base_url: self.base_url.clone(),
            key: self.key.clone(),
            chat_model: tier.to_string(),
        }
    }

    /// `path` under this credential's base URL.
    pub fn url(&self, path: &str) -> String {
        join_url(&self.base_url, path)
    }

    /// Reads the credential at `path`; `None` when there is none or it cannot be read.
    pub fn load(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Writes the credential at `path` atomically, mode 0600 on Unix.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut text = serde_json::to_string_pretty(self).expect("the credential serialises");
        text.push('\n');
        redpen_core::store::write_atomic(path, text.as_bytes(), true)
    }
}

/// `key` as a plain string in the file, and a `SecretString` in memory.
mod secret_key {
    use secrecy::{ExposeSecret, SecretString};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(key: &Option<SecretString>, s: S) -> Result<S::Ok, S::Error> {
        match key {
            Some(k) => s.serialize_str(k.expose_secret()),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<SecretString>, D::Error> {
        let key = Option::<String>::deserialize(d)?;
        Ok(key.filter(|k| !k.trim().is_empty()).map(SecretString::from))
    }
}

/// Where the credential lives (contract §3): `%LOCALAPPDATA%\publik\apps\redpen.json` on Windows,
/// `$XDG_CONFIG_HOME/publik/apps/redpen.json` (or `~/.config/...`) on Linux.
pub fn credential_path() -> PathBuf {
    credential_path_from(|name| std::env::var_os(name))
}

/// [`credential_path`] with the environment read through `var`.
pub fn credential_path_from(var: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    let file = format!("{APP_SLUG}.json");
    publik_dir_from(&var)
        .unwrap_or_else(|| PathBuf::from(".").join("publik"))
        .join("apps")
        .join(file)
}

/// The publik folder every publik app on this computer shares (skills/telemetry.md):
/// `%LOCALAPPDATA%\publik\` on Windows, `${XDG_CONFIG_HOME:-~/.config}/publik/` on Linux. It
/// holds the credentials under `apps/`, and `telemetry.json` and `consent.json`. `None` when the
/// environment names no such folder.
pub fn publik_dir_from(var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        set("LOCALAPPDATA")
            .or_else(|| set("USERPROFILE").map(|home| home.join("AppData").join("Local")))
    } else if cfg!(target_os = "macos") {
        set("HOME").map(|home| home.join("Library").join("Application Support"))
    } else {
        set("XDG_CONFIG_HOME")
            .filter(|p| p.is_absolute())
            .or_else(|| set("HOME").map(|home| home.join(".config")))
    };
    base.map(|b| b.join("publik"))
}

/// This computer's publik folder ([`publik_dir_from`] over the environment).
pub fn publik_dir() -> Option<PathBuf> {
    publik_dir_from(&|name| std::env::var_os(name))
}

// ---------------------------------------------------------------------------------------------
// Choosing the provider (contract §4).

/// The user's own key: any OpenAI-compatible address, key and chat model.
#[derive(Clone)]
pub struct OwnKey {
    pub base_url: String,
    pub key: SecretString,
    pub chat_model: String,
}

impl fmt::Debug for OwnKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnKey")
            .field("base_url", &self.base_url)
            .field("key", &"***")
            .field("chat_model", &self.chat_model)
            .finish()
    }
}

impl OwnKey {
    /// The own key as `AiClient` calls it.
    pub fn provider(&self) -> ResolvedProvider {
        ResolvedProvider::own_key(
            self.base_url.clone(),
            self.key.clone(),
            self.chat_model.clone(),
        )
    }
}

/// Where chat calls go, in the contract's order.
#[derive(Debug, Clone)]
pub enum Resolution {
    /// The user's own key.
    OwnKey(OwnKey),
    /// `PUBLIK_API_KEY` (and `PUBLIK_API_BASE_URL`) in the environment.
    Env(Credential),
    /// The credential file.
    File(Credential),
    /// Nothing is set up: show the consent view.
    NeedsConsent,
}

impl Resolution {
    /// The publik credential, for `Env` and `File`.
    pub fn credential(&self) -> Option<&Credential> {
        match self {
            Resolution::Env(c) | Resolution::File(c) => Some(c),
            Resolution::OwnKey(_) | Resolution::NeedsConsent => None,
        }
    }
}

/// The provider in the contract's order: the user's own key if given; else `PUBLIK_API_KEY`
/// with `PUBLIK_API_BASE_URL` (or publik's base URL); else the credential file, if it holds a
/// key; else `NeedsConsent`.
pub fn resolve_provider(user_key: Option<&OwnKey>) -> Resolution {
    resolve_provider_with(user_key, &env_var, &credential_path())
}

/// [`resolve_provider`] with the environment read through `env` and the credential at `path`.
pub fn resolve_provider_with(
    user_key: Option<&OwnKey>,
    env: &dyn Fn(&str) -> Option<String>,
    path: &Path,
) -> Resolution {
    if let Some(own) = user_key {
        return Resolution::OwnKey(own.clone());
    }
    if let Some(key) = env(ENV_API_KEY).filter(|k| !k.trim().is_empty()) {
        return Resolution::Env(Credential {
            key: Some(SecretString::from(key.trim().to_string())),
            base_url: env(ENV_BASE_URL)
                .map(|b| b.trim().to_string())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(default_base_url),
            ..Credential::default()
        });
    }
    match Credential::load(path) {
        Some(c) if c.has_key() => Resolution::File(c),
        _ => Resolution::NeedsConsent,
    }
}

/// An environment variable, if set to valid Unicode.
fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

// ---------------------------------------------------------------------------------------------
// The app token (contract §2).

/// The `pat_` token in a token file's text: its first line that is neither empty nor a `#`
/// comment, if that line is a `pat_` token. The placeholder file gives `None`.
pub fn parse_app_token(text: &str) -> Option<String> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))?;
    let valid = line.len() > "pat_".len()
        && line.starts_with("pat_")
        && line
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    valid.then(|| line.to_string())
}

/// The app token: `PUBLIK_APP_TOKEN` at run time, else the one compiled in from
/// `publik-app-token.txt` (or `PUBLIK_APP_TOKEN` at build time). `None` for a build without one.
pub fn app_token() -> Option<String> {
    app_token_from(env_var(ENV_APP_TOKEN).as_deref(), BUILD_APP_TOKEN)
}

/// [`app_token`] from a run-time value and the compiled-in text.
pub fn app_token_from(run_time: Option<&str>, built_in: &str) -> Option<String> {
    run_time
        .and_then(parse_app_token)
        .or_else(|| parse_app_token(built_in))
}

/// Whether this build carries an app token, without the run-time override: what the
/// maintainer's setup step adds.
pub fn build_has_app_token() -> bool {
    parse_app_token(BUILD_APP_TOKEN).is_some()
}

// ---------------------------------------------------------------------------------------------
// Use, shown as a share (module 11, Scope 10).

/// The use line from `GET /wallet` (Publik's `/developers`: "show use only as this share; never
/// show a person an amount of money"): `remaining_percent`, kept in tenths, as "N% of your plan
/// left", and `prepaid_remaining_percent` as "N% prepaid left", joined by " · ", each N a whole
/// number rounded down. With neither there is no line. Integer arithmetic only.
pub fn use_line(remaining_tenths: Option<u32>, prepaid_percent: Option<u32>) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(tenths) = remaining_tenths {
        parts.push(format!("{}% of your plan left", tenths.min(1000) / 10));
    }
    if let Some(percent) = prepaid_percent {
        parts.push(format!("{}% prepaid left", percent.min(100)));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

// ---------------------------------------------------------------------------------------------
// Provisioning (contract §5).

/// Why provisioning failed. `Display` is the message the interface shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProvisionError {
    /// This build has no app token.
    NoAppToken,
    /// publik's `error.message`, or the contract's fixed text.
    Failed { message: String },
}

impl fmt::Display for ProvisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProvisionError::NoAppToken => f.write_str(publik_errors::NO_APP_TOKEN),
            ProvisionError::Failed { message } => f.write_str(message),
        }
    }
}

impl std::error::Error for ProvisionError {}

impl From<ProvisionError> for AiError {
    fn from(e: ProvisionError) -> Self {
        match e {
            ProvisionError::NoAppToken => AiError::NoAppToken,
            ProvisionError::Failed { message } => AiError::ProvisionFailed { message },
        }
    }
}

/// Why provisioning failed, with what the sign-in gate needs to tell publik not answering from
/// publik refusing (module 11, Scope 2). [`ProvisionError`] is what the rest of the app shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProvisionFailure {
    /// This build has no app token.
    NoAppToken,
    /// No answer: offline, a timeout, a TLS failure, or (in tests) a request the fake transport
    /// had no entry for.
    Unanswered(TransportError),
    /// An answer that gave no key: its status and the message module 03 shows for it.
    Refused { code: u16, message: String },
    /// A key was minted, but the credential could not be written.
    NotSaved,
}

impl From<ProvisionFailure> for ProvisionError {
    fn from(f: ProvisionFailure) -> Self {
        let message = match f {
            ProvisionFailure::NoAppToken => return ProvisionError::NoAppToken,
            ProvisionFailure::Unanswered(e @ TransportError::Unrecorded { .. }) => e.to_string(),
            ProvisionFailure::Unanswered(_) => UNREACHABLE.to_string(),
            ProvisionFailure::Refused { message, .. } => message,
            ProvisionFailure::NotSaved => CREDENTIAL_NOT_SAVED.to_string(),
        };
        ProvisionError::Failed { message }
    }
}

/// What provisioning and the provider choice read from the computer, gathered once so tests can
/// give their own.
#[derive(Debug, Clone)]
pub struct PublikOptions {
    /// Where the credential is kept.
    pub credential_path: PathBuf,
    /// The `pat_` app token, if this build (or the environment) has one.
    pub app_token: Option<String>,
    /// The base URL `POST /installs` goes to.
    pub base_url: String,
    /// `app_version` in `POST /installs`.
    pub app_version: String,
    /// A fresh install id when there is none to keep.
    pub new_install_id: fn() -> String,
    /// Reads an environment variable (`PUBLIK_API_KEY`, `PUBLIK_API_BASE_URL`).
    pub env: fn(&str) -> Option<String>,
}

impl PublikOptions {
    /// The options of this computer and build: [`credential_path`], [`app_token`],
    /// `PUBLIK_API_BASE_URL` or publik's base URL, [`APP_VERSION`], a random version 4 id.
    pub fn current() -> Self {
        Self {
            credential_path: credential_path(),
            app_token: app_token(),
            base_url: env_var(ENV_BASE_URL)
                .map(|b| b.trim().to_string())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(default_base_url),
            app_version: APP_VERSION.to_string(),
            new_install_id,
            env: env_var,
        }
    }

    /// The provider choice with these options.
    pub fn resolve(&self, user_key: Option<&OwnKey>) -> Resolution {
        resolve_provider_with(user_key, &self.env, &self.credential_path)
    }
}

/// A random version 4 UUID, lower case with hyphens.
pub fn new_install_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// `windows` or `linux` (`std::env::consts::OS`).
pub fn os_name() -> &'static str {
    std::env::consts::OS
}

/// `x86_64` or `aarch64` (`std::env::consts::ARCH`).
pub fn arch_name() -> &'static str {
    std::env::consts::ARCH
}

/// The generic label sent as `device_name` (rule A2): never the hostname.
pub fn device_name() -> &'static str {
    if cfg!(windows) {
        "Windows PC"
    } else if cfg!(target_os = "macos") {
        "Mac"
    } else {
        "Linux PC"
    }
}

/// The body of `POST /installs`, exactly as contract §5 gives it.
pub fn installs_body(app_token: &str, app_version: &str, install_id: &str) -> Value {
    json!({
        "app_token": app_token,
        "app_slug": APP_SLUG,
        "app_version": app_version,
        "os": os_name(),
        "arch": arch_name(),
        "device_name": device_name(),
        "install_id": install_id,
        "disclosure_version": DISCLOSURE_VERSION,
        "dialects": ["chat_completions"],
    })
}

/// Sets up this computer: `POST /installs` with the body of contract §5 (no auth header), and
/// the credential written with mode 0600 before it returns. Uses [`PublikOptions::current`].
pub async fn provision(t: &dyn HttpTransport) -> Result<Credential, ProvisionError> {
    provision_with(t, &PublikOptions::current()).await
}

/// [`provision`] with these options.
///
/// - The `install_id` kept in the credential is reused (Reconnect never creates a second
///   install); otherwise a fresh one.
/// - **201**, or **200** with a key: the new credential.
/// - **200** with `key: null`: the key already on disk is kept; with no key on disk, one more
///   attempt under a fresh `install_id`.
/// - **403** `install_revoked`: one more attempt under a fresh `install_id`.
/// - **429**: `error.message`; anything else: `error.message` or "publik API could not set up
///   this computer (code). Use your own key for now."; no answer: "publik API is unreachable
///   right now. Use your own key for now." A second failure gives its own message.
pub async fn provision_with(
    t: &dyn HttpTransport,
    o: &PublikOptions,
) -> Result<Credential, ProvisionError> {
    provision_detailed(t, o)
        .await
        .map(|(cred, _)| cred)
        .map_err(ProvisionError::from)
}

/// [`provision_with`], giving the answer's body with the credential (the sign-in gate reads its
/// `embed_url`), and the failure in detail.
pub async fn provision_detailed(
    t: &dyn HttpTransport,
    o: &PublikOptions,
) -> Result<(Credential, Value), ProvisionFailure> {
    let token = o.app_token.clone().ok_or(ProvisionFailure::NoAppToken)?;
    let existing = Credential::load(&o.credential_path);
    let mut install_id = existing
        .as_ref()
        .map(|c| c.install_id.trim().to_string())
        .filter(|id| !id.is_empty())
        .unwrap_or_else(o.new_install_id);
    let mut minted_again = false;
    loop {
        let req = HttpRequest::post_json(
            join_url(&o.base_url, INSTALLS_PATH),
            installs_body(&token, &o.app_version, &install_id),
        )
        .header("Content-Type", HeaderValue::plain("application/json"))
        .timeout(HOUSEKEEPING_TIMEOUT);
        let resp = t.send(req).await.map_err(provision_transport_error)?;
        tracing::info!(status = resp.status, "publik API answered POST /installs");
        let body = resp.json().unwrap_or(Value::Null);
        let new_key = body
            .get("key")
            .and_then(Value::as_str)
            .filter(|k| !k.trim().is_empty());
        let code = resp.status;
        let failed = |fallback: String| ProvisionFailure::Refused {
            code,
            message: parse_error_body(&resp.body).message.unwrap_or(fallback),
        };
        match resp.status {
            200 | 201 if new_key.is_some() => {
                let key = SecretString::from(new_key.unwrap_or_default().trim().to_string());
                let cred = save_new(o, credential_from(&body, key, &o.base_url, &install_id))?;
                return Ok((cred, body));
            }
            200 => {
                let kept = existing
                    .as_ref()
                    .filter(|c| c.has_key() && c.install_id.trim() == install_id)
                    .and_then(|c| c.key.clone());
                if let Some(key) = kept {
                    let base = existing
                        .as_ref()
                        .map(|c| c.base_url.clone())
                        .unwrap_or_else(|| o.base_url.clone());
                    let cred = save_new(o, credential_from(&body, key, &base, &install_id))?;
                    return Ok((cred, body));
                }
                if !minted_again {
                    minted_again = true;
                    install_id = (o.new_install_id)();
                    continue;
                }
                return Err(failed(provision_failed_message(200)));
            }
            403 if parse_error_body(&resp.body).code.as_deref() == Some(INSTALL_REVOKED)
                && !minted_again =>
            {
                minted_again = true;
                install_id = (o.new_install_id)();
                continue;
            }
            429 => return Err(failed(PROVISION_BUSY_FALLBACK.to_string())),
            code => return Err(failed(provision_failed_message(code))),
        }
    }
}

/// Writes the new credential before handing it back.
fn save_new(o: &PublikOptions, c: Credential) -> Result<Credential, ProvisionFailure> {
    match c.save(&o.credential_path) {
        Ok(()) => Ok(c),
        Err(_) => {
            tracing::warn!("the publik credential could not be written");
            Err(ProvisionFailure::NotSaved)
        }
    }
}

/// The credential from a `POST /installs` answer (contract §5): `key`, `base_url`,
/// `install_id`, `claim_url`, `claim_state`, `balance_micros`, `wallet {balance_micros,
/// add_credit_url, claim_state}` and `disclosure {cost}` as `cost_sentence`.
fn credential_from(
    body: &Value,
    key: SecretString,
    base_url: &str,
    install_id: &str,
) -> Credential {
    let wallet = body.get("wallet").filter(|w| w.is_object());
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    let either =
        |name: &str| text(body.get(name)).or_else(|| text(wallet.and_then(|w| w.get(name))));
    Credential {
        key: Some(key),
        base_url: text(body.get("base_url"))
            .filter(|b| b.starts_with("https://") || b.starts_with("http://"))
            .unwrap_or_else(|| base_url.to_string()),
        install_id: text(body.get("install_id"))
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| install_id.to_string()),
        claim_url: either("claim_url").unwrap_or_default(),
        claim_state: either("claim_state")
            .and_then(|s| ClaimState::parse(&s))
            .unwrap_or_default(),
        add_credit_url: either("add_credit_url").unwrap_or_default(),
        cost_sentence: text(body.get("cost_sentence"))
            .or_else(|| text(body.get("disclosure").and_then(|d| d.get("cost"))))
            .unwrap_or_default(),
        balance_micros: body
            .get("balance_micros")
            .and_then(Value::as_i64)
            .or_else(|| {
                wallet
                    .and_then(|w| w.get("balance_micros"))
                    .and_then(Value::as_i64)
            })
            .unwrap_or(0),
    }
}

/// No answer to `POST /installs`.
fn provision_transport_error(e: TransportError) -> ProvisionFailure {
    tracing::warn!("POST /installs got no answer");
    ProvisionFailure::Unanswered(e)
}

/// `{base}{path}` without a doubled slash.
pub(crate) fn join_url(base: &str, path: &str) -> String {
    format!("{}{path}", base.trim_end_matches('/'))
}

/// A request with the key as `Authorization: Bearer`, marked secret (rule A3).
pub(crate) fn with_bearer(req: HttpRequest, key: &SecretString) -> HttpRequest {
    req.header(
        "Authorization",
        HeaderValue::secret(format!("Bearer {}", key.expose_secret())),
    )
}

// ---------------------------------------------------------------------------------------------
// Disconnect, the wallet, the self-test.

/// Disconnect (contract §5, observed): `POST {base_url}/installs/revoke` with the key, best
/// effort, then the key is forgotten and `install_id` kept.
pub async fn disconnect(t: &dyn HttpTransport) {
    disconnect_at(t, &credential_path()).await
}

/// [`disconnect`] for the credential at `path`.
pub async fn disconnect_at(t: &dyn HttpTransport, path: &Path) {
    let Some(mut cred) = Credential::load(path) else {
        return;
    };
    if let Some(key) = cred.key.clone().filter(|_| cred.has_key()) {
        let req = with_bearer(
            HttpRequest {
                method: Method::Post,
                url: cred.url(REVOKE_PATH),
                headers: Vec::new(),
                body: Body::Empty,
                timeout: HOUSEKEEPING_TIMEOUT,
            },
            &key,
        );
        match t.send(req).await {
            Ok(resp) => tracing::info!(status = resp.status, "publik API answered the revoke"),
            Err(_) => tracing::warn!("the revoke got no answer; the key is forgotten anyway"),
        }
    }
    cred.key = None;
    if cred.save(path).is_err() {
        tracing::warn!("the publik credential could not be rewritten without its key");
    }
}

/// `GET {base_url}/wallet` with the key. The answer, or the error for a failed one.
pub async fn wallet(t: &dyn HttpTransport, cred: &Credential) -> Result<HttpResponse, AiError> {
    let key = cred
        .key
        .clone()
        .filter(|_| cred.has_key())
        .ok_or(AiError::NeedsConsent)?;
    let req = with_bearer(
        HttpRequest::get(cred.url(WALLET_PATH)).timeout(HOUSEKEEPING_TIMEOUT),
        &key,
    );
    let resp = t.send(req).await.map_err(|e| match e {
        TransportError::Timeout => AiError::PublikTimeout {
            seconds: HOUSEKEEPING_TIMEOUT.as_secs(),
        },
        TransportError::Offline | TransportError::Tls(_) => AiError::Offline,
        TransportError::Unrecorded { hash, path } => AiError::Unrecorded { hash, path },
    })?;
    tracing::info!(status = resp.status, "publik API answered GET /wallet");
    if (200..=299).contains(&resp.status) {
        Ok(resp)
    } else {
        Err(map_publik_error(resp.status, &resp.body))
    }
}

/// The built-app self-test (contract §3, test 18): provisions for real, then reads `GET
/// /wallet` with the new key, and gives exactly one line, `publik self-test: ok redpen <version>
/// (install <first 8 characters of install_id>)` or `publik self-test: failed: <message>`.
pub async fn self_test(t: &dyn HttpTransport, app_version: &str) -> String {
    let mut o = PublikOptions::current();
    o.app_version = app_version.to_string();
    self_test_with(t, &o).await
}

/// [`self_test`] with these options.
pub async fn self_test_with(t: &dyn HttpTransport, o: &PublikOptions) -> String {
    let cred = match provision_with(t, o).await {
        Ok(c) => c,
        Err(e) => return format!("publik self-test: failed: {e}"),
    };
    match wallet(t, &cred).await {
        Ok(_) => format!(
            "publik self-test: ok {APP_SLUG} {} (install {})",
            o.app_version,
            cred.install_id.chars().take(8).collect::<String>()
        ),
        Err(e) => format!("publik self-test: failed: {e}"),
    }
}

// ---------------------------------------------------------------------------------------------
// The sign-in window's addresses (module 11, Scope 3).

/// Whether the sign-in window may show `address`: an `https` address with a host, or an `http`
/// one on this computer while the API base URL is on this computer too (the fake servers of
/// tests). Never `file:`, `javascript:` or a custom scheme.
pub fn openable_embed_url(address: &str, base_url: &str) -> bool {
    let address = address.trim();
    if address.chars().any(|c| c.is_whitespace() || c.is_control()) || url_host(address).is_none() {
        return false;
    }
    let scheme = address
        .split_once("://")
        .map(|(s, _)| s.to_ascii_lowercase());
    match scheme.as_deref() {
        Some("https") => true,
        Some("http") => is_local_url(address) && is_local_url(base_url),
        _ => false,
    }
}

/// Whether the sign-in window has reached the end of the sign-in: an address on the host of
/// `embed_url` whose path starts with `/embed/done`.
pub fn sign_in_done(address: &str, embed_url: &str) -> bool {
    let (Some(host), Some(embed_host)) = (url_host(address), url_host(embed_url)) else {
        return false;
    };
    host == embed_host && url_path(address).is_some_and(|p| p.starts_with("/embed/done"))
}

/// The path of an `http` or `https` address: what follows the host and port, up to a `?` or
/// `#`; `/` when there is nothing.
fn url_path(address: &str) -> Option<&str> {
    let (_, rest) = address.split_once("://")?;
    let start = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let path = rest[start..].split(['?', '#']).next().unwrap_or("");
    Some(if path.is_empty() { "/" } else { path })
}

/// A sign-in page's address in an answer of `POST /installs` or `GET /wallet`: `embed_url`, at
/// the top level or under `wallet`.
pub fn embed_url_in(body: &Value) -> Option<String> {
    text_field(body, "embed_url")
}

/// A fresh plan page's address in a `GET /wallet` answer: `plan_embed_url`, at the top level or
/// under `wallet`; only an `https` address.
pub fn plan_embed_url_in(body: &Value) -> Option<String> {
    text_field(body, "plan_embed_url").filter(|u| is_https_link(u))
}

/// A string field of an answer, at the top level or under `wallet`, trimmed and not empty.
fn text_field(body: &Value, name: &str) -> Option<String> {
    let wallet = body.get("wallet").filter(|w| w.is_object());
    body.get(name)
        .or_else(|| wallet.and_then(|w| w.get(name)))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

// ---------------------------------------------------------------------------------------------
// Usage counting: Publik's telemetry v1 (skills/telemetry.md; module 11, Scope 5).

/// Where the usage events go, unless `PUBLIK_TELEMETRY_URL` names another address.
pub const TELEMETRY_URL: &str = "https://publikhq.com/api/v1/telemetry";
/// One `active_session` every 30 minutes while Redpen runs.
pub const USAGE_INTERVAL: Duration = Duration::from_secs(30 * 60);
/// How long one event may take; the answer is ignored either way.
pub const USAGE_TIMEOUT: Duration = Duration::from_secs(5);
/// The environment variables of the telemetry guide.
pub const ENV_DO_NOT_TRACK: &str = "DO_NOT_TRACK";
pub const ENV_TELEMETRY: &str = "PUBLIK_TELEMETRY";
pub const ENV_TELEMETRY_URL: &str = "PUBLIK_TELEMETRY_URL";
pub const ENV_TELEMETRY_DEBUG: &str = "PUBLIK_TELEMETRY_DEBUG";

/// The two events of telemetry v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageEvent {
    /// Once per launch, right after the sign-in gate passes.
    AppOpened,
    /// Every 30 minutes while Redpen runs, the first 30 minutes after `app_opened`.
    ActiveSession,
}

impl UsageEvent {
    /// The event's name in the request.
    pub fn as_str(&self) -> &'static str {
        match self {
            UsageEvent::AppOpened => "app_opened",
            UsageEvent::ActiveSession => "active_session",
        }
    }
}

/// Whether usage counting is on, and what turned it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageSwitch {
    On,
    /// `DO_NOT_TRACK` or `PUBLIK_TELEMETRY` says so.
    OffByEnvironment,
    /// `consent.json` in the publik folder has `"usage": false` (the Settings switch).
    OffBySetting,
}

/// `dir/telemetry.json`: the install id every publik app on this computer shares.
pub fn telemetry_path(dir: &Path) -> PathBuf {
    dir.join("telemetry.json")
}

/// `dir/consent.json`: the usage switch every publik app on this computer shares.
pub fn consent_path(dir: &Path) -> PathBuf {
    dir.join("consent.json")
}

/// Whether the environment turns usage counting off: `DO_NOT_TRACK` set to anything but empty,
/// `0` or `false`, or `PUBLIK_TELEMETRY` set to `0`, `false` or `off` (letter case ignored).
pub fn usage_off_by_environment(env: &dyn Fn(&str) -> Option<String>) -> bool {
    let value = |name: &str| env(name).map(|v| v.trim().to_ascii_lowercase());
    let do_not_track =
        value(ENV_DO_NOT_TRACK).is_some_and(|v| !v.is_empty() && v != "0" && v != "false");
    let telemetry_off =
        value(ENV_TELEMETRY).is_some_and(|v| matches!(v.as_str(), "0" | "false" | "off"));
    do_not_track || telemetry_off
}

/// Whether usage counting is on now: the environment first, then `"usage": false` in
/// `consent` (a missing or unreadable file leaves it on).
pub fn usage_switch(env: &dyn Fn(&str) -> Option<String>, consent: &Path) -> UsageSwitch {
    if usage_off_by_environment(env) {
        return UsageSwitch::OffByEnvironment;
    }
    let off = std::fs::read_to_string(consent)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|v| v.get("usage") == Some(&Value::Bool(false)));
    if off {
        UsageSwitch::OffBySetting
    } else {
        UsageSwitch::On
    }
}

/// The Settings switch: writes `"usage": on` into `consent`, keeping its other keys, creating
/// the file when it is missing (mode 0600 on Unix). A file that is not a JSON object is
/// replaced.
pub fn set_usage_setting(consent: &Path, on: bool) -> std::io::Result<()> {
    let mut value = std::fs::read_to_string(consent)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    value["usage"] = Value::Bool(on);
    let mut text = serde_json::to_string_pretty(&value).expect("a JSON object serialises");
    text.push('\n');
    redpen_core::store::write_atomic(consent, text.as_bytes(), true)
}

/// Whether `id` is a UUID in its usual 8-4-4-4-12 form.
fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// The shared install id of `telemetry.json` at `path`: a valid UUID there, in lower case;
/// for a missing file, `new_id()`, written as `{"install_id", "created_at": now}` (mode 0600 on
/// Unix); for a file that cannot be read or holds no valid UUID, `new_id()` for this run only,
/// and the file is left as it is.
pub fn telemetry_install_id(path: &Path, new_id: fn() -> String, now: &str) -> String {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| {
                v.get("install_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .map(str::to_string)
            })
            .filter(|id| is_uuid(id))
            .map(|id| id.to_ascii_lowercase())
            .unwrap_or_else(|| new_id().to_ascii_lowercase()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let id = new_id().to_ascii_lowercase();
            let mut text = serde_json::to_string_pretty(&json!({
                "install_id": id,
                "created_at": now,
            }))
            .expect("a JSON object serialises");
            text.push('\n');
            if redpen_core::store::write_atomic(path, text.as_bytes(), true).is_err() {
                tracing::info!("telemetry.json could not be written; the id is for this run only");
            }
            id
        }
        Err(_) => new_id().to_ascii_lowercase(),
    }
}

/// An instant as RFC 3339 in UTC, `2026-12-07T09:30:00Z`, with the core's integer calendar.
pub fn rfc3339_utc(now_ms: i64) -> String {
    let seconds = now_ms.div_euclid(1000).rem_euclid(86_400);
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        local_day(now_ms, 0),
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

/// `os` in a usage event: `windows` or `linux` (`macos` where it is built, which Redpen is not).
pub fn usage_os() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// `arch` in a usage event: `x64` or `arm64`, and none on any other architecture.
pub fn usage_arch() -> Option<&'static str> {
    usage_arch_for(std::env::consts::ARCH)
}

/// [`usage_arch`] for the architecture named `arch` (`std::env::consts::ARCH`).
pub fn usage_arch_for(arch: &str) -> Option<&'static str> {
    match arch {
        "x86_64" => Some("x64"),
        "aarch64" => Some("arm64"),
        _ => None,
    }
}

/// The body of a usage event, exactly the telemetry guide's fields and no others: `v`, `app`,
/// `install_id`, `event`, `app_version` (no leading `v`), `os` and, on x64 or arm64, `arch`.
pub fn usage_body(install_id: &str, event: UsageEvent, os: &str, arch: Option<&str>) -> Value {
    let mut body = json!({
        "v": 1,
        "app": APP_SLUG,
        "install_id": install_id,
        "event": event.as_str(),
        "app_version": APP_VERSION.trim_start_matches('v'),
        "os": os,
    });
    if let Some(arch) = arch {
        body["arch"] = json!(arch);
    }
    body
}

/// Where the usage events go: `PUBLIK_TELEMETRY_URL` when it is `https`, or `http` on this
/// computer; [`TELEMETRY_URL`] otherwise.
pub fn telemetry_url_from(env: &dyn Fn(&str) -> Option<String>) -> String {
    env(ENV_TELEMETRY_URL)
        .map(|u| u.trim().to_string())
        .filter(|u| {
            u.chars().all(|c| !c.is_whitespace() && !c.is_control())
                && (is_https_link(u)
                    || (u.to_ascii_lowercase().starts_with("http://") && is_local_url(u)))
        })
        .unwrap_or_else(|| TELEMETRY_URL.to_string())
}

/// One usage event: `POST url` with `body`, the install key (when there is one) as a secret
/// `Authorization: Bearer` header, and a 5-second timeout. Never retried; the answer's status,
/// or `None` when no answer came, is only ever logged.
pub async fn send_usage(
    t: &dyn HttpTransport,
    url: &str,
    key: Option<&SecretString>,
    body: &Value,
) -> Option<u16> {
    let mut req = HttpRequest::post_json(url, body.clone())
        .header("Content-Type", HeaderValue::plain("application/json"))
        .timeout(USAGE_TIMEOUT);
    if let Some(key) = key {
        req = with_bearer(req, key);
    }
    match t.send(req).await {
        Ok(resp) => {
            tracing::info!(status = resp.status, "publik API answered a usage event");
            Some(resp.status)
        }
        Err(_) => {
            tracing::info!("a usage event got no answer");
            None
        }
    }
}

/// The line `PUBLIK_TELEMETRY_DEBUG=1` prints to stderr per attempt:
/// `publik-telemetry: app_opened -> 204`, or `-> failed` when no answer came.
pub fn usage_debug_line(event: UsageEvent, status: Option<u16>) -> String {
    let result = status.map_or_else(|| "failed".to_string(), |s| s.to_string());
    format!("publik-telemetry: {} -> {result}", event.as_str())
}

/// Where one usage event goes and what it carries, for [`count_event`].
struct UsageTarget<'a> {
    url: &'a str,
    key: Option<&'a SecretString>,
    /// The publik folder: `consent.json` and `telemetry.json`.
    dir: Option<&'a Path>,
    env: &'a (dyn Fn(&str) -> Option<String> + Send + Sync),
    clock: &'a dyn Clock,
    new_id: fn() -> String,
    arch: Option<&'a str>,
    /// The install id for this run, once read or made.
    id: &'a Mutex<Option<String>>,
}

impl UsageTarget<'_> {
    /// The switch now.
    fn switch(&self) -> UsageSwitch {
        match self.dir {
            Some(dir) => usage_switch(self.env, &consent_path(dir)),
            None if usage_off_by_environment(self.env) => UsageSwitch::OffByEnvironment,
            None => UsageSwitch::On,
        }
    }

    /// The install id for this run, read or made on first use.
    fn install_id(&self) -> String {
        let mut kept = self.id.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(id) = kept.as_ref() {
            return id.clone();
        }
        let id = match self.dir {
            Some(dir) => telemetry_install_id(
                &telemetry_path(dir),
                self.new_id,
                &rfc3339_utc(self.clock.now_ms()),
            ),
            None => (self.new_id)().to_ascii_lowercase(),
        };
        *kept = Some(id.clone());
        id
    }
}

/// One usage event, if counting is on now (the switch is read before every event): `None` when
/// it is off, nothing sent and nothing written; else `Some` of the answer's status (`None`
/// inside when no answer came), which changes nothing.
async fn count_event(
    t: &dyn HttpTransport,
    target: &UsageTarget<'_>,
    event: UsageEvent,
) -> Option<Option<u16>> {
    if target.switch() != UsageSwitch::On {
        return None;
    }
    let body = usage_body(&target.install_id(), event, usage_os(), target.arch);
    let status = send_usage(t, target.url, target.key, &body).await;
    if (target.env)(ENV_TELEMETRY_DEBUG).as_deref() == Some("1") {
        eprintln!("{}", usage_debug_line(event, status));
    }
    Some(status)
}

/// Usage counting for as long as Redpen runs, once the gate has passed: `app_opened`, then an
/// `active_session` after every [`USAGE_INTERVAL`] of `sleeper`. The switch is read from `env`
/// and `consent.json` in the publik folder `dir` before every event; the install id comes from
/// `telemetry.json` there (`created_at` from `clock`); `key` is the bearer; `url` the address
/// ([`telemetry_url_from`]). Answers are ignored and nothing is retried.
pub async fn keep_counting(
    t: &dyn HttpTransport,
    sleeper: &dyn Sleeper,
    clock: &dyn Clock,
    url: &str,
    key: Option<&SecretString>,
    dir: &Path,
    env: &(dyn Fn(&str) -> Option<String> + Send + Sync),
) {
    let id = Mutex::new(None);
    let target = UsageTarget {
        url,
        key,
        dir: Some(dir),
        env,
        clock,
        new_id: new_install_id,
        arch: usage_arch(),
        id: &id,
    };
    count_event(t, &target, UsageEvent::AppOpened).await;
    loop {
        sleeper.sleep(USAGE_INTERVAL).await;
        count_event(t, &target, UsageEvent::ActiveSession).await;
    }
}

/// Usage counting for one run of Redpen: the switch, the shared install id (read or made at the
/// first event that is sent, then kept for the run) and the events themselves.
pub struct UsageCounter {
    transport: Arc<dyn HttpTransport>,
    sleeper: Arc<dyn Sleeper>,
    clock: Arc<dyn Clock>,
    options: PublikOptions,
    dir: Option<PathBuf>,
    arch: Option<&'static str>,
    install_id: Mutex<Option<String>>,
}

impl fmt::Debug for UsageCounter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UsageCounter")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl UsageCounter {
    /// A counter sending over `transport`, waiting with `sleeper`, with the publik folder `dir`
    /// (`None`: no file is read or written, and the id is for this run only). `options` give
    /// the environment and the credential the install key comes from.
    pub fn new(
        transport: Arc<dyn HttpTransport>,
        sleeper: Arc<dyn Sleeper>,
        clock: Arc<dyn Clock>,
        options: PublikOptions,
        dir: Option<PathBuf>,
    ) -> Self {
        Self {
            transport,
            sleeper,
            clock,
            options,
            dir,
            arch: usage_arch(),
            install_id: Mutex::new(None),
        }
    }

    /// The same counter as if it ran on the architecture named `arch` (tests).
    pub fn with_arch(mut self, arch: &str) -> Self {
        self.arch = usage_arch_for(arch);
        self
    }

    /// Whether a build with this counter shows the switch: only one with an app token.
    pub fn shown(&self) -> bool {
        self.options.app_token.is_some()
    }

    /// What one event of this counter goes with; `key` and `url` are read for each event.
    fn target<'a>(
        &'a self,
        url: &'a str,
        key: Option<&'a SecretString>,
        env: &'a (dyn Fn(&str) -> Option<String> + Send + Sync),
    ) -> UsageTarget<'a> {
        UsageTarget {
            url,
            key,
            dir: self.dir.as_deref(),
            env,
            clock: self.clock.as_ref(),
            new_id: self.options.new_install_id,
            arch: self.arch,
            id: &self.install_id,
        }
    }

    /// The switch now: read before every event, so a change applies to the next one.
    pub fn switch(&self) -> UsageSwitch {
        self.target("", None, &self.options.env).switch()
    }

    /// The Settings switch: `"usage": on` in `consent.json`.
    pub fn set(&self, on: bool) -> std::io::Result<()> {
        let dir = self
            .dir
            .as_ref()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no publik folder"))?;
        set_usage_setting(&consent_path(dir), on)
    }

    /// One event, if counting is on now: `None` when it is off (nothing sent, nothing
    /// written), else `Some` of the answer's status (`None` inside when no answer came). The
    /// install key is the credential's as it is now.
    pub async fn send(&self, event: UsageEvent) -> Option<Option<u16>> {
        let key = self
            .options
            .resolve(None)
            .credential()
            .filter(|c| c.has_key())
            .and_then(|c| c.key.clone());
        let url = telemetry_url_from(&self.options.env);
        let target = self.target(&url, key.as_ref(), &self.options.env);
        count_event(self.transport.as_ref(), &target, event).await
    }

    /// `app_opened`, then an `active_session` after every [`USAGE_INTERVAL`]; `sessions` ends
    /// it after that many (tests), and `None` runs as long as Redpen does. Nothing is sent
    /// while `signed_in` says no (after Sign out, until the gate passes again).
    pub async fn keep_counting(
        &self,
        sessions: Option<u32>,
        signed_in: &(dyn Fn() -> bool + Send + Sync),
    ) {
        if signed_in() {
            self.send(UsageEvent::AppOpened).await;
        }
        let mut sent = 0;
        while sessions.is_none_or(|n| sent < n) {
            self.sleeper.sleep(USAGE_INTERVAL).await;
            if signed_in() {
                self.send(UsageEvent::ActiveSession).await;
            }
            sent += 1;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Web search (contract §6a, rule A8).

/// One web search: `POST {base_url}/search` with exactly `{"q", "count"}` and the key only in
/// the `Authorization` header, never retried. 402 → `NeedsCredit`; 502 and 504 →
/// `ProviderFailed` (nothing was charged); the rest as for chat.
pub async fn search(
    t: &dyn HttpTransport,
    cred: &Credential,
    q: &str,
    count: u8,
) -> Result<SearchOutcome, SearchError> {
    search_tracked(t, cred, q, count, None).await
}

/// [`search`], with the response's status headers read into `status` like any other.
pub async fn search_tracked(
    t: &dyn HttpTransport,
    cred: &Credential,
    q: &str,
    count: u8,
    status: Option<&StatusStore>,
) -> Result<SearchOutcome, SearchError> {
    let key = cred
        .key
        .clone()
        .filter(|_| cred.has_key())
        .ok_or(SearchError::Disconnected)?;
    // The one request of a publik search, built in the core (module 09).
    let req = publik_search_request(&cred.base_url, &key, q, count);
    let resp = match t.send(req).await {
        Ok(resp) => resp,
        Err(e) => return Err(search_transport_error(e)),
    };
    tracing::info!(
        status = resp.status,
        bytes = resp.body.len(),
        "publik API answered a search"
    );
    if let Some(store) = status {
        store.on_response(resp.status, &resp.headers);
    }
    let result = if (200..=299).contains(&resp.status) {
        parse_search_answer(&resp.body, resp.header("x-publik-charge-micros"))
    } else {
        Err(search_error(resp.status, &resp.body))
    };
    if let (Err(e), Some(store)) = (&result, status) {
        store.note_search_error(e);
    }
    result
}

// ---------------------------------------------------------------------------------------------
// What the commands return.

/// The consent view's text (`consent_info`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConsentInfo {
    pub title: String,
    pub data_path: String,
    pub disclosure: String,
    pub disclosure_version: u32,
}

/// The consent view's title, data-path sentence and [`DISCLOSURE`].
pub fn consent_info() -> ConsentInfo {
    ConsentInfo {
        title: CONSENT_TITLE.to_string(),
        data_path: DATA_PATH.to_string(),
        disclosure: DISCLOSURE.to_string(),
        disclosure_version: DISCLOSURE_VERSION,
    }
}

/// What `publik_connect` returns after **Continue with publik API**: the status (no key, no
/// amount of money), and that the pending action runs now. The first-run card is gone (module
/// 11): signing in moved to the gate, and a 402 explains itself with the plan offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectOutcome {
    pub status: PublikView,
    /// Always true: the pending action runs at once.
    pub run_pending: bool,
    /// The use line, when `GET /wallet` gave a share ([`use_line`]).
    pub use_line: Option<String>,
    /// The `/installs` answer's cost sentence, verbatim (empty when nothing was provisioned).
    pub cost_sentence: String,
    pub claim_url: String,
    pub claim_state: ClaimState,
}

impl ConnectOutcome {
    /// The outcome for the credential `cred`, with `status` as the store holds it now.
    pub fn new(cred: &Credential, status: &PublikStatus) -> Self {
        let view = PublikView::from(status);
        Self {
            run_pending: true,
            use_line: view.use_line.clone(),
            cost_sentence: cred.cost_sentence.clone(),
            claim_url: cred.claim_url.clone(),
            claim_state: status.claim_state,
            status: view,
        }
    }
}

/// What `provider_status` returns: the chosen AI provider and, while publik API is set up, its
/// status and use line (no key and no amount of money, module 11), and while a 402 stands, its
/// plan offer (`credit`, the 402's fields as the error carried them).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProviderStatus {
    pub chat: Option<ChatChoice>,
    pub publik: Option<PublikView>,
    pub use_line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit: Option<Value>,
}

/// The links `open_account_link` can open: never a URL from the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// The credential's `claim_url` (Sign in with publik).
    Claim,
    /// The credential's `add_credit_url` (Add a plan or pack).
    AddCredit,
    /// The `top_up_url` of the last 402.
    TopUp,
    /// **Get a plan** after a 402 (module 11, Scope 9): the plan page in Redpen's sign-in
    /// window ([`PublikService::plan_target`]), never the system browser unless the 402 had no
    /// plan address.
    Plan,
}

/// Where **Get a plan** goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanTarget {
    /// The plan page, shown in Redpen's sign-in window.
    Window(String),
    /// The 402's single `top_up_url`, handed to the system browser.
    Browser(String),
}

/// Why no link was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// There is no such link now.
    NoLink,
    /// The system browser could not be started.
    CouldNotOpen,
    /// Redpen's sign-in window, where **Get a plan** shows the plan page, could not be made
    /// (module 11): the gate's sentence for the same window.
    CouldNotOpenWindow,
}

impl LinkError {
    pub fn kind(&self) -> &'static str {
        match self {
            LinkError::NoLink => "NoLink",
            LinkError::CouldNotOpen => "CouldNotOpen",
            LinkError::CouldNotOpenWindow => "CouldNotOpenWindow",
        }
    }
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            LinkError::NoLink => "There is no publik link to open right now.",
            LinkError::CouldNotOpen => "Redpen could not open your browser.",
            LinkError::CouldNotOpenWindow => crate::gate::SIGN_IN_NOT_OPENED,
        })
    }
}

impl Serialize for LinkError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        json!({"kind": self.kind(), "message": self.to_string()}).serialize(s)
    }
}

/// `set_providers`: each field given replaces the setting; a field left out stays.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ProvidersPatch {
    pub chat: Option<ChatChoice>,
    pub rewrite_quality: Option<RewriteQuality>,
    pub search: Option<SearchChoice>,
}

/// Settings shared by the commands and the resolver.
pub type SharedSettings = Arc<RwLock<Settings>>;

// ---------------------------------------------------------------------------------------------
// The service behind the commands.

/// Everything the publik commands do, without Tauri, so tests drive it with a fake transport.
pub struct PublikService {
    transport: Arc<dyn HttpTransport>,
    options: PublikOptions,
    config_dir: PathBuf,
    settings: SharedSettings,
    status: Arc<StatusStore>,
}

impl fmt::Debug for PublikService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublikService")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl PublikService {
    /// A service over this transport and these options; Settings are saved under `config_dir`.
    pub fn new(
        transport: Arc<dyn HttpTransport>,
        options: PublikOptions,
        config_dir: PathBuf,
        settings: SharedSettings,
        status: Arc<StatusStore>,
    ) -> Self {
        Self {
            transport,
            options,
            config_dir,
            settings,
            status,
        }
    }

    /// The options in use.
    pub fn options(&self) -> &PublikOptions {
        &self.options
    }

    /// The transport every request goes through.
    pub fn transport(&self) -> &Arc<dyn HttpTransport> {
        &self.transport
    }

    /// The status store.
    pub fn status(&self) -> &Arc<StatusStore> {
        &self.status
    }

    /// The settings.
    pub fn settings(&self) -> Settings {
        self.settings
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The credential file, if there is one.
    pub fn credential(&self) -> Option<Credential> {
        Credential::load(&self.options.credential_path)
    }

    /// The publik credential chat would use now (environment, then file), if any.
    pub fn active_credential(&self) -> Option<Credential> {
        self.options.resolve(None).credential().cloned()
    }

    /// `publik_connect`, after the user chose **Continue with publik API** on the consent view:
    /// makes publik API the AI provider so the pending action runs at once. It provisions
    /// (`POST /installs`) only when no credential exists, or when publik API disconnected this
    /// computer (Reconnect); after the sign-in gate it sends nothing.
    pub async fn connect(&self) -> Result<ConnectOutcome, AiError> {
        let disconnected = self.status.current().is_some_and(|s| s.disconnected);
        let outcome = match self.active_credential() {
            Some(cred) if !disconnected => self.outcome_for(&cred),
            _ => self.provision().await?,
        };
        let patch = ProvidersPatch {
            chat: Some(ChatChoice::Publik),
            ..ProvidersPatch::default()
        };
        if self.set_providers(patch).is_err() {
            tracing::warn!("publik API could not be saved as the AI provider");
        }
        Ok(outcome)
    }

    /// The outcome for a credential already on this computer, nothing sent.
    fn outcome_for(&self, cred: &Credential) -> ConnectOutcome {
        let status = self
            .status
            .current()
            .unwrap_or_else(|| PublikStatus::new(cred.claim_state, cred.balance_micros, 0));
        ConnectOutcome::new(cred, &status)
    }

    /// Sets up this computer (`POST /installs`) and writes the status, without choosing publik
    /// API for anything: [`PublikService::connect`] then makes it the AI provider, and the
    /// search consent makes it the web search (module 09).
    pub async fn provision(&self) -> Result<ConnectOutcome, AiError> {
        let cred = provision_with(self.transport.as_ref(), &self.options).await?;
        let status = PublikStatus::new(cred.claim_state, cred.balance_micros, 0);
        self.status.replace(status);
        let status = self.status.current().expect("the status was just set");
        Ok(ConnectOutcome::new(&cred, &status))
    }

    /// **Continue with publik API** (or **Use publik API**) on the search consent: sets up this
    /// computer if it is not yet (`Some`, with the first-run card), and makes publik API the
    /// web search. The AI provider is left as it is.
    pub async fn choose_for_search(&self) -> Result<Option<ConnectOutcome>, AiError> {
        // Reconnect after publik API disconnected this computer provisions again under the kept
        // install id, as for a rewrite.
        let disconnected = self.status.current().is_some_and(|s| s.disconnected);
        let outcome = match self.active_credential() {
            Some(_) if !disconnected => None,
            _ => Some(self.provision().await?),
        };
        let patch = ProvidersPatch {
            search: Some(SearchChoice::Publik),
            ..ProvidersPatch::default()
        };
        if self.set_providers(patch).is_err() {
            tracing::warn!("publik API could not be saved as the web search");
        }
        Ok(outcome)
    }

    /// `publik_disconnect`: revoke (best effort), forget the key, keep `install_id`, forget the
    /// status.
    pub async fn disconnect(&self) {
        disconnect_at(self.transport.as_ref(), &self.options.credential_path).await;
        self.status.clear();
    }

    /// `publik_refresh` (Settings opening): `GET /wallet`, only while publik API is the chosen
    /// AI provider and a credential exists. `NotConfigured` while another provider is chosen,
    /// `NeedsConsent` with no credential; neither sends anything.
    pub async fn refresh(&self) -> Result<PublikStatus, AiError> {
        if self.settings().providers.chat != Some(ChatChoice::Publik) {
            return Err(AiError::NotConfigured);
        }
        let cred = self.active_credential().ok_or(AiError::NeedsConsent)?;
        match wallet(self.transport.as_ref(), &cred).await {
            Ok(resp) => Ok(self.status.on_wallet(&resp)),
            Err(e) => {
                self.status.note_error(&e);
                Err(e)
            }
        }
    }

    /// The refresh at start of a build without an app token (one with a token reads the wallet
    /// in its sign-in gate): `GET /wallet` exactly when [`PublikService::refresh`] would send
    /// it, otherwise nothing (`None`).
    pub async fn refresh_at_start(&self) -> Option<Result<PublikStatus, AiError>> {
        let chosen = self.settings().providers.chat == Some(ChatChoice::Publik);
        if !chosen || self.active_credential().is_none() {
            return None;
        }
        Some(self.refresh().await)
    }

    /// `GET /wallet` with the credential on this computer, whatever provider is chosen: after
    /// the plan page closes (module 11, Scope 9). `NeedsConsent` without a credential, nothing
    /// sent.
    pub async fn read_wallet(&self) -> Result<HttpResponse, AiError> {
        let cred = self.active_credential().ok_or(AiError::NeedsConsent)?;
        match wallet(self.transport.as_ref(), &cred).await {
            Ok(resp) => {
                self.status.on_wallet(&resp);
                Ok(resp)
            }
            Err(e) => {
                self.status.note_error(&e);
                Err(e)
            }
        }
    }

    /// The base URL chat and the sign-in window compare against: the credential's, else the
    /// options'.
    pub fn base_url(&self) -> String {
        self.active_credential()
            .map(|c| c.base_url)
            .unwrap_or_else(|| self.options.base_url.clone())
    }

    /// `provider_status`.
    pub fn provider_status(&self) -> ProviderStatus {
        let publik = self.active_credential().and_then(|_| self.status.current());
        let credit = publik
            .as_ref()
            .filter(|s| s.needs_credit)
            .and_then(|_| self.status.credit_json());
        let view = publik.as_ref().map(PublikView::from);
        ProviderStatus {
            chat: self.settings().providers.chat,
            use_line: view.as_ref().and_then(|v| v.use_line.clone()),
            publik: view,
            credit,
        }
    }

    /// The address of `kind`: the credential's claim or add-credit link, or the last 402's
    /// top-up link, which `open_account_link` hands to the system browser; for `Plan`, the last
    /// 402's plan page while it is at most 30 minutes old, which only the sign-in window shows
    /// (see [`PublikService::plan_target`]). Only an `https` address.
    pub fn account_link(&self, kind: LinkKind) -> Result<String, LinkError> {
        let url = match kind {
            LinkKind::Claim => self.credential().map(|c| c.claim_url),
            LinkKind::AddCredit => self.credential().map(|c| c.add_credit_url),
            LinkKind::TopUp => self.status.pending_top_up(),
            LinkKind::Plan => self.status.plan_address(),
        };
        url.filter(|u| is_https_link(u))
            .map(|u| u.trim().to_string())
            .ok_or(LinkError::NoLink)
    }

    /// Where **Get a plan** goes (module 11, Scope 9): the last 402's `plan_embed_url` (or,
    /// while it has none, its `embed_url`) while it is at most 30 minutes old; older, or with no
    /// such 402, the `plan_embed_url` of a fresh `GET /wallet`; else the 402's `top_up_url` in
    /// the system browser. An address the sign-in window cannot show is never used.
    pub async fn plan_target(&self) -> Result<PlanTarget, LinkError> {
        let base = self.base_url();
        let fresh = self
            .status
            .plan_address()
            .filter(|u| openable_embed_url(u, &base));
        if let Some(url) = fresh {
            return Ok(PlanTarget::Window(url));
        }
        if self.active_credential().is_some()
            && let Ok(resp) = self.read_wallet().await
            && let Some(url) = resp
                .json()
                .as_ref()
                .and_then(plan_embed_url_in)
                .filter(|u| openable_embed_url(u, &base))
        {
            return Ok(PlanTarget::Window(url));
        }
        self.account_link(LinkKind::TopUp).map(PlanTarget::Browser)
    }

    /// `set_providers`: applies the patch, saves `settings.json`, and returns the settings.
    /// Nothing changes when the file cannot be written.
    pub fn set_providers(&self, patch: ProvidersPatch) -> Result<Settings, SettingsError> {
        let mut settings = self.settings.write().unwrap_or_else(|e| e.into_inner());
        let mut next = settings.clone();
        if let Some(chat) = patch.chat {
            next.providers.chat = Some(chat);
        }
        if let Some(quality) = patch.rewrite_quality {
            next.providers.rewrite_quality = quality;
        }
        if let Some(search) = patch.search {
            next.providers.search = Some(search);
        }
        next.save(&self.config_dir)?;
        *settings = next.clone();
        Ok(next)
    }

    /// One web search on the active credential, its headers read into the status.
    pub async fn search(&self, q: &str, count: u8) -> Result<SearchOutcome, SearchError> {
        let cred = self.active_credential().ok_or(SearchError::Disconnected)?;
        search_tracked(self.transport.as_ref(), &cred, q, count, Some(&self.status)).await
    }
}

#[cfg(test)]
mod tests;
