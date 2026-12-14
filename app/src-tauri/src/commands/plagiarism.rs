//! The plagiarism check's commands (docs/modules/09-plagiarism-check.md,
//! docs/ARCHITECTURE.md §5): `plagiarism_check`, `plagiarism_retry_failed`, `plagiarism_cancel`,
//! `search_consent_info`, `search_choose`, `copy_citation`, `copy_link` and `open_result`.
//!
//! [`SearchService`] decides, without Tauri, which web search a check uses (contract §6a's
//! order: a saved Brave Search API key first, then publik API when it is chosen and set up,
//! then the search consent) and builds that provider. A check runs only from
//! `plagiarism_check` and `plagiarism_retry_failed`, which only a press in the popup reaches.
//!
//! No result carries a key, and the interface never passes an address: **Open** and **Copy
//! link** name a result of the session's report by its id, and the shell hands that result's
//! address to the system browser or the clipboard. Redpen itself never requests it.

use std::path::PathBuf;
use std::sync::Arc;

use redpen_core::clock::Sleeper;
use redpen_core::flow::SessionError;
use redpen_core::flow::plagiarism::has_failed;
use redpen_core::net::{HttpTransport, url_host};
use redpen_core::plagiarism::{
    CitationStyle, NEEDS_SEARCH_PROVIDER, PlagiarismReport, SEARCH_CONSENT_TITLE,
    SearchConsentInfo, search_consent_info as consent_strings,
};
use redpen_core::provider::{
    BraveSearch, ClaimState, ExposeSecret, ProviderResolver, ProviderTest, SearchError, SearchKind,
    SearchOutcome, SearchProvider, SearchRoute, SecretString, resolve_search,
};
use redpen_core::store::Secrets;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, State};

use super::CommandError;
use super::session::session_error;
use crate::AppState;
use crate::publik::{ConnectOutcome, DISCLOSURE, PublikService, SharedSettings};
use crate::windows::{self, SettingsTarget};

/// The event that tells the popup how far a check is: `{session_id, done, total, provider}`.
pub const PROGRESS_EVENT: &str = "plagiarism_progress";

/// The search key's Test with no key saved.
pub const NO_SEARCH_KEY: &str = "Save a Brave Search API key first.";

/// **Open** when the result's address is not one a browser should be handed.
pub const RESULT_NOT_OPENED: &str = "Redpen could not open that page in your browser.";

/// publik API's web search as the app sends it: through the publik module, so the status
/// headers of each answer update the balance like any other call. One attempt per search.
struct AppPublikSearch {
    service: Arc<PublikService>,
}

#[async_trait::async_trait]
impl SearchProvider for AppPublikSearch {
    async fn search(&self, q: &str, count: u8) -> Result<SearchOutcome, SearchError> {
        self.service.search(q, count).await
    }

    fn kind(&self) -> SearchKind {
        SearchKind::Publik
    }
}

/// Which web search a plagiarism check uses, and the provider for it.
pub struct SearchService {
    transport: Arc<dyn HttpTransport>,
    sleeper: Arc<dyn Sleeper>,
    config_dir: PathBuf,
    settings: SharedSettings,
    publik: Arc<PublikService>,
}

impl std::fmt::Debug for SearchService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchService").finish_non_exhaustive()
    }
}

impl SearchService {
    /// A service reading the search key from `<config_dir>/secrets.json`.
    pub fn new(
        transport: Arc<dyn HttpTransport>,
        sleeper: Arc<dyn Sleeper>,
        config_dir: PathBuf,
        settings: SharedSettings,
        publik: Arc<PublikService>,
    ) -> Self {
        Self {
            transport,
            sleeper,
            config_dir,
            settings,
            publik,
        }
    }

    /// The saved Brave Search API key, if there is one.
    fn search_key(&self) -> Option<SecretString> {
        Secrets::load(&self.config_dir)
            .ok()?
            .search_key
            .filter(|k| !k.expose_secret().trim().is_empty())
    }

    /// Where a press of Plagiarism check goes now.
    pub fn route(&self) -> SearchRoute {
        let choice = self
            .settings
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .providers
            .search;
        resolve_search(
            choice,
            self.search_key().is_some(),
            self.publik.active_credential().is_some(),
        )
    }

    /// The provider a check searches with now, or `None` when the search consent comes first.
    pub fn provider(&self) -> Option<Box<dyn SearchProvider>> {
        match self.route() {
            SearchRoute::OwnKey => {
                let key = self.search_key()?;
                Some(Box::new(BraveSearch::new(
                    self.transport.clone(),
                    key,
                    self.sleeper.clone(),
                )))
            }
            SearchRoute::Publik => Some(Box::new(AppPublikSearch {
                service: self.publik.clone(),
            })),
            SearchRoute::NeedsConsent => None,
        }
    }

    /// The search consent's strings: publik's disclosure while this computer has no publik
    /// credential, the cost line once it has.
    pub fn consent_info(&self) -> SearchConsentInfo {
        consent_strings(self.publik.active_credential().is_some(), DISCLOSURE)
    }

    /// The Test button of Settings → Providers → Web search: one search for `redpen`.
    pub async fn test_key(&self) -> ProviderTest {
        match self.search_key() {
            Some(key) => {
                BraveSearch::new(self.transport.clone(), key, self.sleeper.clone())
                    .test()
                    .await
            }
            None => ProviderTest {
                ok: false,
                message: NO_SEARCH_KEY.to_string(),
            },
        }
    }
}

/// `NeedsSearchConsent`: no way of searching is set up, so the popup shows the search consent,
/// whose strings come with the error. Nothing was sent.
pub fn needs_search_consent(info: &SearchConsentInfo) -> CommandError {
    CommandError(json!({
        "kind": "NeedsSearchConsent",
        "message": SEARCH_CONSENT_TITLE,
        "consent": info,
    }))
}

/// `NeedsSearchProvider`: the consent was cancelled, or neither way of searching is set up
/// where no consent can be shown. Nothing was sent.
pub fn needs_search_provider() -> CommandError {
    CommandError(json!({"kind": "NeedsSearchProvider", "message": NEEDS_SEARCH_PROVIDER}))
}

/// A report as the popup receives it: the report, whose footer on publik API reads "Searched
/// with publik API · N searches" and then the use line when there is one, never an amount of
/// money (module 11, Scope 10; the charge is left out, `charge_micros` null); the claim state;
/// whether Try again has failed sentences to search; and, when a 402 stopped the check, its
/// plan offer (`credit`, the 402's fields as the error carried them).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlagiarismView {
    #[serde(flatten)]
    pub report: PlagiarismReport,
    pub use_line: Option<String>,
    pub claim_state: Option<ClaimState>,
    pub can_retry_failed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit: Option<serde_json::Value>,
}

/// `1 search`, `8 searches`.
fn searches(n: u32) -> String {
    if n == 1 {
        "1 search".to_string()
    } else {
        format!("{n} searches")
    }
}

impl PlagiarismView {
    /// The view of `report`, with `use_line` after the check when publik API searched (it is
    /// dropped for the user's own key).
    pub fn new(mut report: PlagiarismReport, use_line: Option<String>) -> Self {
        let on_publik = report.provider == SearchKind::Publik;
        let use_line = use_line.filter(|_| on_publik);
        if on_publik {
            let mut footer = format!("Searched with publik API · {}", searches(report.searches));
            if let Some(line) = &use_line {
                footer = format!("{footer} · {line}");
            }
            report.provider_line = footer;
            report.charge_micros = None;
        }
        Self {
            can_retry_failed: has_failed(&report),
            claim_state: None,
            use_line,
            credit: None,
            report,
        }
    }

    /// The same view with the claim state after the check, when publik API searched.
    pub fn with_claim_state(mut self, claim_state: Option<ClaimState>) -> Self {
        self.claim_state = claim_state.filter(|_| self.report.provider == SearchKind::Publik);
        self
    }

    /// The same view with the offer of the 402 that stopped the check, if one did.
    pub fn with_credit(mut self, credit: Option<serde_json::Value>) -> Self {
        self.credit = credit
            .filter(|_| self.report.provider == SearchKind::Publik && self.report.stop.is_some());
        self
    }
}

/// What `search_choose` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchChosen {
    /// **Continue with publik API** / **Use publik API**.
    Publik,
    /// **Use my own search key**: Settings → Providers → Web search.
    OwnKey,
}

/// Whether `url` may be handed to the system browser: an `http` or `https` address with a
/// host and no spaces or control characters.
pub fn is_web_link(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && url_host(url).is_some()
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn view(state: &AppState, report: PlagiarismReport) -> PlagiarismView {
    let store = state.publik.status();
    let current = store.current();
    let credit = current
        .as_ref()
        .filter(|s| s.needs_credit)
        .and_then(|_| store.credit_json());
    PlagiarismView::new(report, current.as_ref().and_then(|s| s.use_line()))
        .with_claim_state(current.map(|s| s.claim_state))
        .with_credit(credit)
}

fn error(state: &AppState, e: &SessionError) -> CommandError {
    session_error(e, state.resolver.tier_context().claim_state)
}

/// Sends `plagiarism_progress` to the popup.
fn progress_emitter(
    app: &AppHandle,
    session_id: &str,
    provider: SearchKind,
) -> impl Fn(u32, u32) + Send + Sync + use<> {
    let app = app.clone();
    let session_id = session_id.to_string();
    move |done, total| {
        let payload = json!({
            "session_id": session_id, "done": done, "total": total, "provider": provider,
        });
        if app
            .emit_to(windows::POPUP, PROGRESS_EVENT, payload)
            .is_err()
        {
            tracing::warn!("the plagiarism progress event could not be sent");
        }
    }
}

/// Plagiarism check (popup key 7): the limits first (`TooFew`, `TooMany`), then the web search
/// to use (`NeedsSearchConsent` when none is set up), then the check. Nothing is sent before
/// this command is called.
#[tauri::command(rename_all = "snake_case")]
pub async fn plagiarism_check(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> Result<PlagiarismView, CommandError> {
    state
        .sessions
        .plagiarism_plan(&session_id)
        .map_err(|e| error(&state, &e))?;
    let Some(provider) = state.search.provider() else {
        return Err(needs_search_consent(&state.search.consent_info()));
    };
    let progress = progress_emitter(&app, &session_id, provider.kind());
    let report = state
        .sessions
        .plagiarism_check(&session_id, provider.as_ref(), &progress)
        .await
        .map_err(|e| error(&state, &e))?;
    Ok(view(&state, report))
}

/// Try again, for the sentences the search provider failed on only.
#[tauri::command(rename_all = "snake_case")]
pub async fn plagiarism_retry_failed(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> Result<PlagiarismView, CommandError> {
    let Some(provider) = state.search.provider() else {
        return Err(needs_search_provider());
    };
    let progress = progress_emitter(&app, &session_id, provider.kind());
    let report = state
        .sessions
        .plagiarism_retry_failed(&session_id, provider.as_ref(), &progress)
        .await
        .map_err(|e| error(&state, &e))?;
    Ok(view(&state, report))
}

/// Cancel: no further search is sent; the running check returns what finished.
#[tauri::command(rename_all = "snake_case")]
pub fn plagiarism_cancel(state: State<'_, AppState>, session_id: String) {
    state.sessions.plagiarism_cancel(&session_id);
}

/// The search consent's title, data-path sentence and disclosure or cost line.
#[tauri::command]
pub fn search_consent_info(state: State<'_, AppState>) -> SearchConsentInfo {
    state.search.consent_info()
}

/// The search consent's choice. `publik` sets up this computer if needed and makes publik API
/// the web search, returning the first-run card when it was just set up; `own_key` opens
/// Settings → Providers → Web search.
#[tauri::command]
pub async fn search_choose(
    app: AppHandle,
    state: State<'_, AppState>,
    choice: SearchChosen,
) -> Result<Option<ConnectOutcome>, CommandError> {
    match choice {
        SearchChosen::Publik => Ok(state.publik.choose_for_search().await?),
        SearchChosen::OwnKey => {
            let target = SettingsTarget::new("providers", Some("search"));
            windows::open_settings(&app, &target)
                .map_err(|_| CommandError::invalid(super::settings::SETTINGS_NOT_OPENED))?;
            Ok(None)
        }
    }
}

/// Copy citation: the citation of a result in `style` on the clipboard, and the style
/// remembered for next time.
#[tauri::command(rename_all = "snake_case")]
pub async fn copy_citation(
    state: State<'_, AppState>,
    session_id: String,
    result_id: String,
    style: CitationStyle,
) -> Result<(), CommandError> {
    state
        .sessions
        .copy_citation(&session_id, &result_id, style)
        .await
        .map_err(|e| error(&state, &e))?;
    if state.settings.get().plagiarism.citation_style != style
        && state
            .settings
            .update(&json!({"plagiarism": {"citation_style": style}}))
            .is_err()
    {
        tracing::warn!("the citation style could not be remembered");
    }
    Ok(())
}

/// Copy link: a result's address on the clipboard.
#[tauri::command(rename_all = "snake_case")]
pub async fn copy_link(
    state: State<'_, AppState>,
    session_id: String,
    result_id: String,
) -> Result<(), CommandError> {
    state
        .sessions
        .copy_link(&session_id, &result_id)
        .await
        .map_err(|e| error(&state, &e))
}

/// Open: a result's address handed to the system browser. The interface names the result,
/// never an address.
#[tauri::command(rename_all = "snake_case")]
pub fn open_result(
    state: State<'_, AppState>,
    session_id: String,
    result_id: String,
) -> Result<(), CommandError> {
    let url = state
        .sessions
        .result_url(&session_id, &result_id)
        .map_err(|e| error(&state, &e))?;
    let url = url.trim();
    if !is_web_link(url) || super::publik::browser::open(url).is_err() {
        tracing::warn!("a result could not be opened in the browser");
        return Err(CommandError::invalid(RESULT_NOT_OPENED));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::publik::{Credential, PublikOptions};
    use crate::status::StatusStore;
    use redpen_core::clock::{FakeClock, FakeSleeper};
    use redpen_core::net::{FakeEntry, FakeTransport, HttpRequest};
    use redpen_core::plagiarism::plan;
    use redpen_core::provider::search::{brave_search_request, publik_search_request};
    use redpen_core::store::Settings;
    use redpen_core::store::settings::{ChatChoice, SearchChoice};
    use std::sync::RwLock;

    const BASE: &str = "https://publikhq.com/api/v1";

    struct Fixture {
        _dir: tempfile::TempDir,
        fake: Arc<FakeTransport>,
        settings: SharedSettings,
        config: PathBuf,
        options: PublikOptions,
        publik: Arc<PublikService>,
        search: SearchService,
    }

    fn fixture(entries: Vec<FakeEntry>, app_token: Option<&str>) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        let settings: SharedSettings = Arc::new(RwLock::new(Settings::default()));
        let fake = Arc::new(FakeTransport::scripted(entries));
        let options = PublikOptions {
            credential_path: dir.path().join("publik").join("redpen.json"),
            app_token: app_token.map(str::to_string),
            base_url: BASE.into(),
            app_version: "0.1.0".into(),
            new_install_id: || "00000000-0000-4000-8000-000000000000".into(),
            env: |_| None,
        };
        let status = Arc::new(StatusStore::new(
            &dir.path().join("data"),
            Arc::new(FakeClock::at(0)),
        ));
        let publik = Arc::new(PublikService::new(
            fake.clone(),
            options.clone(),
            config.clone(),
            settings.clone(),
            status,
        ));
        let search = SearchService::new(
            fake.clone(),
            Arc::new(FakeSleeper::new()),
            config.clone(),
            settings.clone(),
            publik.clone(),
        );
        Fixture {
            _dir: dir,
            fake,
            settings,
            config,
            options,
            publik,
            search,
        }
    }

    fn write_credential(f: &Fixture) {
        Credential {
            key: Some(SecretString::from("test-publik-key-a")),
            base_url: BASE.into(),
            install_id: "5f0c8a52-6e0b-4c55-9a3e-2a3f1d9b7c11".into(),
            ..Credential::default()
        }
        .save(&f.options.credential_path)
        .unwrap();
    }

    fn save_search_key(f: &Fixture) {
        Secrets {
            own_key: None,
            search_key: Some(SecretString::from("test-search-key-b")),
        }
        .save(&f.config)
        .unwrap();
    }

    fn choose(f: &Fixture, chat: Option<ChatChoice>, search: Option<SearchChoice>) {
        let mut s = f.settings.write().unwrap();
        s.providers.chat = chat;
        s.providers.search = search;
    }

    #[test]
    fn nothing_set_up_needs_the_consent_even_with_a_local_model_chosen() {
        let f = fixture(Vec::new(), None);
        choose(&f, Some(ChatChoice::Local), None);
        assert_eq!(f.search.route(), SearchRoute::NeedsConsent);
        assert!(f.search.provider().is_none());
        let info = f.search.consent_info();
        assert_eq!(info.title, "Choose how Redpen searches the web");
        assert_eq!(info.disclosure.as_deref(), Some(DISCLOSURE));
        assert_eq!(info.cost_line, None);
        let e = needs_search_consent(&info);
        assert_eq!(e.kind(), Some("NeedsSearchConsent"));
        assert_eq!(e.0["consent"]["data_path"], info.data_path);
        assert_eq!(
            needs_search_provider().0["message"],
            "Plagiarism checks need publik API or a Brave Search API key (Settings → Providers)."
        );
        assert!(f.fake.requests_seen().is_empty());
    }

    #[test]
    fn a_credential_alone_still_asks_and_shows_the_cost_line() {
        let f = fixture(Vec::new(), None);
        write_credential(&f);
        assert_eq!(f.search.route(), SearchRoute::NeedsConsent);
        let info = f.search.consent_info();
        assert_eq!(info.disclosure, None);
        assert_eq!(
            info.cost_line.as_deref(),
            Some("Each search uses some of your publik plan, at most 8 a check.")
        );
        choose(&f, None, Some(SearchChoice::Publik));
        assert_eq!(f.search.route(), SearchRoute::Publik);
        assert_eq!(f.search.provider().unwrap().kind(), SearchKind::Publik);
    }

    #[tokio::test]
    async fn a_saved_search_key_comes_first_and_never_reaches_publik() {
        let key = SecretString::from("test-search-key-b");
        let q = "\"largest coral reef system\"";
        let f = fixture(
            vec![FakeEntry::reply(
                &brave_search_request(&key, q, 5),
                200,
                json!({"web": {"results": []}}),
            )],
            None,
        );
        write_credential(&f);
        save_search_key(&f);
        choose(&f, Some(ChatChoice::Publik), Some(SearchChoice::Publik));
        assert_eq!(f.search.route(), SearchRoute::OwnKey);
        let provider = f.search.provider().unwrap();
        assert_eq!(provider.kind(), SearchKind::OwnKey);
        provider.search(q, 5).await.unwrap();
        let seen = f.fake.requests_seen();
        assert_eq!(seen.len(), 1);
        assert!(
            seen[0]
                .url
                .starts_with("https://api.search.brave.com/res/v1/web/search?q=")
        );
        assert!(seen.iter().all(|r| !r.url.contains("publikhq")));
    }

    #[tokio::test]
    async fn the_publik_route_sends_post_search_with_the_credentials_key() {
        let key = SecretString::from("test-publik-key-a");
        let q = "\"largest coral reef system\"";
        let req = publik_search_request(BASE, &key, q, 5);
        let f = fixture(
            vec![FakeEntry::reply(
                &req,
                200,
                json!({"results": [], "charge_micros": 10000}),
            )],
            None,
        );
        write_credential(&f);
        choose(&f, Some(ChatChoice::Local), Some(SearchChoice::Publik));
        let outcome = f.search.provider().unwrap().search(q, 5).await.unwrap();
        assert_eq!(outcome.charge_micros, Some(10_000));
        let seen: Vec<HttpRequest> = f.fake.requests_seen();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].url, format!("{BASE}/search"));
        let with_key: Vec<&str> = seen[0]
            .headers
            .iter()
            .filter(|(_, v)| v.expose().contains("test-publik-key-a"))
            .map(|(n, _)| n.as_str())
            .collect();
        assert_eq!(with_key, ["Authorization"]);
    }

    #[tokio::test]
    async fn choosing_publik_with_a_credential_sets_web_search_and_sends_nothing() {
        let f = fixture(Vec::new(), None);
        write_credential(&f);
        choose(&f, Some(ChatChoice::Local), None);
        assert_eq!(f.publik.choose_for_search().await.unwrap(), None);
        let s = f.settings.read().unwrap().clone();
        assert_eq!(s.providers.search, Some(SearchChoice::Publik));
        // The AI provider is not touched.
        assert_eq!(s.providers.chat, Some(ChatChoice::Local));
        assert!(f.fake.requests_seen().is_empty());
        assert_eq!(f.search.route(), SearchRoute::Publik);
    }

    #[tokio::test]
    async fn choosing_publik_without_an_app_token_fails_and_changes_nothing() {
        let f = fixture(Vec::new(), None);
        let e = f.publik.choose_for_search().await.unwrap_err();
        assert_eq!(e.kind(), "NoAppToken");
        assert_eq!(f.settings.read().unwrap().providers.search, None);
        assert!(f.fake.requests_seen().is_empty());
    }

    #[tokio::test]
    async fn the_search_keys_test_needs_a_saved_key() {
        let f = fixture(Vec::new(), None);
        let result = f.search.test_key().await;
        assert!(!result.ok);
        assert_eq!(result.message, "Save a Brave Search API key first.");
        assert!(f.fake.requests_seen().is_empty());
    }

    fn report(provider: SearchKind) -> PlagiarismReport {
        let words: Vec<String> = (0..40).map(|i| format!("w{i}")).collect();
        let text = format!("W{}.", &words.join(" ")[1..]);
        PlagiarismReport::new(&plan(&text).unwrap(), provider)
    }

    #[test]
    fn the_publik_footer_has_the_searches_and_the_use_line_and_no_money() {
        let mut checked = report(SearchKind::Publik);
        checked.charge_micros = Some(80_000);
        let v = PlagiarismView::new(
            checked,
            Some("82% of your plan left · 40% prepaid left".into()),
        )
        .with_claim_state(Some(ClaimState::Claimed));
        assert_eq!(
            v.report.provider_line,
            "Searched with publik API · 0 searches · 82% of your plan left · 40% prepaid left"
        );
        assert_eq!(
            v.use_line.as_deref(),
            Some("82% of your plan left · 40% prepaid left")
        );
        assert_eq!(v.claim_state, Some(ClaimState::Claimed));
        assert!(!v.can_retry_failed);
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["provider"], "publik");
        assert!(json["sentences"].is_array());
        assert!(json.get("report").is_none());
        assert_eq!(json["charge_micros"], serde_json::Value::Null);
        assert!(!json.to_string().contains('$'), "{json}");
        // Without a share, the footer ends with the searches.
        let plain = PlagiarismView::new(report(SearchKind::Publik), None);
        assert_eq!(
            plain.report.provider_line,
            "Searched with publik API · 0 searches"
        );

        // The own key has no use line, whatever the publik status says.
        let own = PlagiarismView::new(report(SearchKind::OwnKey), Some("40% prepaid left".into()))
            .with_claim_state(Some(ClaimState::Claimed))
            .with_credit(Some(json!({"kind": "NeedsCredit"})));
        assert_eq!(
            own.report.provider_line,
            "Searched with your Brave Search API key · 0 searches"
        );
        assert_eq!((own.use_line, own.claim_state), (None, None));
        assert_eq!(own.credit, None);
    }

    #[test]
    fn only_web_addresses_are_handed_to_the_browser() {
        assert!(is_web_link("https://www.example.org/reefs/coral"));
        assert!(is_web_link("http://example.org/a?b=c"));
        for bad in [
            "",
            "file:///etc/hosts",
            "javascript:alert(1)",
            "https://",
            "https://example.org/a b",
            "https://user@example.org/",
            "example.org",
        ] {
            assert!(!is_web_link(bad), "{bad}");
        }
    }

    #[test]
    fn a_search_choice_is_one_of_two_names() {
        assert_eq!(
            serde_json::from_value::<SearchChosen>(json!("publik")).unwrap(),
            SearchChosen::Publik
        );
        assert_eq!(
            serde_json::from_value::<SearchChosen>(json!("own_key")).unwrap(),
            SearchChosen::OwnKey
        );
        assert!(serde_json::from_value::<SearchChosen>(json!("local")).is_err());
    }
}
