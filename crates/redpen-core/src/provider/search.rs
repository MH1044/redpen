//! Web search (docs/PUBLIK-CONTRACT.md §6a, docs/PUBLIK-INTEGRATION.md §6.4,
//! docs/modules/09-plagiarism-check.md Scope 9): the two ways the plagiarism check searches,
//! behind one trait, and which of them a check uses.
//!
//! - **publik API** ([`PublikSearch`]): `POST {base_url}/search` with exactly `{"q", "count"}`
//!   and the key in the `Authorization` header only ([`publik_search_request`], which the app's
//!   `publik::search` sends too). Never retried, no idempotency key; a 502 or 504 costs nothing.
//! - **The user's own Brave Search API key** ([`BraveSearch`]): `GET
//!   https://api.search.brave.com/res/v1/web/search?q=<q>&count=<n>` with the key in
//!   `X-Subscription-Token` only. Retried twice on a timeout, a 429 or a 5xx, after 0.5 s and
//!   1 s, through the injected sleeper.
//!
//! [`resolve_search`] is the order of contract §6a: a saved own search key first, then publik
//! API when it is chosen and set up, then the search consent. A local model cannot search.
//! Neither provider ever requests a result page: a result's `url` is only handed to the system
//! browser when the user opens it (invariant 13).

use std::sync::Arc;
use std::time::Duration;

use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::errors::AiError;
use super::publik_errors::{DISCONNECTED, PUBLIK_BUSY, map_publik_error};
use super::retry::{RETRY_DELAYS, is_retryable};
use crate::clock::Sleeper;
use crate::net::{
    HeaderValue, HttpRequest, HttpTransport, TransportError, canonical_json, url_host,
};
use crate::store::settings::SearchChoice;

/// The search endpoint under publik API's base URL.
pub const SEARCH_PATH: &str = "/search";
/// How long a search may take (docs/PUBLIK-INTEGRATION.md §6.4; connect 5 s).
pub const SEARCH_TIMEOUT_SECONDS: u64 = 30;

/// One web result: what the plagiarism check compares and cites. Result pages are never
/// requested; `url` is only ever handed to the system browser when the user opens it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResult {
    pub url: String,
    pub title: String,
    pub snippet: String,
    pub site: String,
    /// The page's date as the search provider gives it (`2026-09-30`), when it gives one.
    pub age: Option<String>,
}

/// The answer to one search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchOutcome {
    pub results: Vec<SearchResult>,
    /// The body's `charge_micros`, else the `x-publik-charge-micros` header; `None` off publik
    /// API and from the cache.
    pub charge_micros: Option<u64>,
    /// Whether the answer came from the cache, so nothing was sent.
    pub from_cache: bool,
}

/// Why a search gave no results. `Display` is the message the interface shows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SearchError {
    /// 402: publik's message, its one link, and the plan offer as for chat (`plan_embed_url`,
    /// `embed_url`, `why`, `features`, see `AiError::NeedsCredit`); the check stops.
    #[error("{message}")]
    NeedsCredit {
        message: String,
        top_up_url: Option<String>,
        plan_embed_url: Option<String>,
        embed_url: Option<String>,
        why: Option<String>,
        features: Vec<String>,
    },
    /// 502 or 504: the search provider failed and nothing was charged; only that sentence is
    /// marked, and Try again is offered.
    #[error("The search provider failed for this sentence; nothing was charged.")]
    ProviderFailed,
    /// 401, or 403 `install_revoked`: offer Reconnect.
    #[error("{}", DISCONNECTED)]
    Disconnected,
    /// 429: publik's message.
    #[error("{0}")]
    RateLimited(String),
    /// 503.
    #[error("{}", PUBLIK_BUSY)]
    Busy,
    /// No answer within 30 seconds.
    #[error("publik API did not answer within 30 seconds. Try again.")]
    Timeout,
    /// No connection could be made.
    #[error("No connection. A plagiarism check needs a connection; checking still works.")]
    Offline,
    /// Any other status, or a request the fake transport has no entry for (code 0).
    #[error("publik API {code}: {message}")]
    Other { code: u16, message: String },
    /// A 2xx whose body is not a search answer.
    #[error("The search answer could not be used.")]
    InvalidAnswer,
    /// Brave Search answered 401 or 403: the user's key was not accepted.
    #[error("Brave Search did not accept the key. Check it in Settings → Providers.")]
    KeyRefused,
    /// Brave Search answered any other status (a 429 or 5xx after the retries included).
    #[error("Brave Search answered {code}. Try again later.")]
    Brave { code: u16 },
}

/// A Brave Search request that got no answer in time ([`SearchError::Timeout`] on the own key).
pub const BRAVE_TIMEOUT: &str = "Brave Search did not answer within 30 seconds.";

impl SearchError {
    /// The variant's name, as the interface receives it.
    pub fn kind(&self) -> &'static str {
        match self {
            SearchError::NeedsCredit { .. } => "NeedsCredit",
            SearchError::ProviderFailed => "ProviderFailed",
            SearchError::Disconnected => "Disconnected",
            SearchError::RateLimited(_) => "RateLimited",
            SearchError::Busy => "Busy",
            SearchError::Timeout => "Timeout",
            SearchError::Offline => "Offline",
            SearchError::Other { .. } => "Other",
            SearchError::InvalidAnswer => "InvalidAnswer",
            SearchError::KeyRefused => "KeyRefused",
            SearchError::Brave { .. } => "Brave",
        }
    }

    /// The message for a search on `kind`: the error's own, except that a timeout on the
    /// user's own key names Brave Search rather than publik API, and an unrecorded request (code
    /// 0, in tests only) is the fake transport's sentence alone.
    pub fn message_for(&self, kind: SearchKind) -> String {
        match (self, kind) {
            (SearchError::Timeout, SearchKind::OwnKey) => BRAVE_TIMEOUT.to_string(),
            // A request the fake transport has no entry for: its own sentence, whoever was asked.
            (SearchError::Other { code: 0, message }, _) => message.clone(),
            _ => self.to_string(),
        }
    }

    /// A 402 with its message and one link, and no plan offer.
    pub fn needs_credit(message: impl Into<String>, top_up_url: Option<String>) -> Self {
        SearchError::NeedsCredit {
            message: message.into(),
            top_up_url,
            plan_embed_url: None,
            embed_url: None,
            why: None,
            features: Vec::new(),
        }
    }

    /// `{"kind", "message"}` plus `top_up_url` or `code` where the variant has one; a 402's
    /// `plan_embed_url`, `embed_url`, `why` and `features` only when present.
    pub fn to_json(&self) -> Value {
        let mut v = json!({"kind": self.kind(), "message": self.to_string()});
        match self {
            SearchError::NeedsCredit {
                top_up_url,
                plan_embed_url,
                embed_url,
                why,
                features,
                ..
            } => {
                v["top_up_url"] = json!(top_up_url);
                if let Some(url) = plan_embed_url {
                    v["plan_embed_url"] = json!(url);
                }
                if let Some(url) = embed_url {
                    v["embed_url"] = json!(url);
                }
                if let Some(why) = why {
                    v["why"] = json!(why);
                }
                if !features.is_empty() {
                    v["features"] = json!(features);
                }
            }
            SearchError::Other { code, .. } | SearchError::Brave { code } => {
                v["code"] = json!(code)
            }
            _ => {}
        }
        v
    }
}

impl Serialize for SearchError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}

/// The body of a search: exactly `{"q", "count"}`.
pub fn search_body(q: &str, count: u8) -> Value {
    json!({"q": q, "count": count})
}

/// Reads a 2xx search answer, `{"results": [{"url", "title", "snippet", "site", "age"}],
/// "charge_micros"}`. A result without a `url` is skipped; a missing `site` is the URL's host.
/// `header_charge` is the response's `x-publik-charge-micros`, used when the body has none.
pub fn parse_search_answer(
    body: &[u8],
    header_charge: Option<&str>,
) -> Result<SearchOutcome, SearchError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| SearchError::InvalidAnswer)?;
    let items = value
        .get("results")
        .and_then(Value::as_array)
        .ok_or(SearchError::InvalidAnswer)?;
    let text = |item: &Value, name: &str| {
        item.get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_default()
    };
    let results = items
        .iter()
        .filter_map(|item| {
            let url = text(item, "url");
            if url.trim().is_empty() {
                return None;
            }
            let mut site = text(item, "site");
            if site.is_empty() {
                site = url_host(&url).unwrap_or_default();
            }
            Some(SearchResult {
                title: text(item, "title"),
                snippet: text(item, "snippet"),
                site,
                age: item
                    .get("age")
                    .and_then(Value::as_str)
                    .filter(|a| !a.trim().is_empty())
                    .map(str::to_string),
                url,
            })
        })
        .collect();
    let charge_micros = value
        .get("charge_micros")
        .and_then(Value::as_u64)
        .or_else(|| header_charge.and_then(|h| h.trim().parse().ok()));
    Ok(SearchOutcome {
        results,
        charge_micros,
        from_cache: false,
    })
}

/// The error for a search response that is not a 2xx: 402 → `NeedsCredit`; 502 and 504 →
/// `ProviderFailed`; the rest as for chat.
pub fn search_error(status: u16, body: &[u8]) -> SearchError {
    match status {
        502 | 504 => SearchError::ProviderFailed,
        _ => match map_publik_error(status, body) {
            AiError::NeedsCredit {
                message,
                top_up_url,
                plan_embed_url,
                embed_url,
                why,
                features,
            } => SearchError::NeedsCredit {
                message,
                top_up_url,
                plan_embed_url,
                embed_url,
                why,
                features,
            },
            AiError::Disconnected => SearchError::Disconnected,
            AiError::PublikRateLimited { message } => SearchError::RateLimited(message),
            AiError::PublikBusy => SearchError::Busy,
            AiError::PublikHttp { code, message } => SearchError::Other { code, message },
            other => SearchError::Other {
                code: status,
                message: other.to_string(),
            },
        },
    }
}

/// The error for a search that got no response.
pub fn search_transport_error(e: TransportError) -> SearchError {
    match e {
        TransportError::Timeout => SearchError::Timeout,
        TransportError::Offline | TransportError::Tls(_) => SearchError::Offline,
        unrecorded @ TransportError::Unrecorded { .. } => SearchError::Other {
            code: 0,
            message: unrecorded.to_string(),
        },
    }
}

// ---------------------------------------------------------------------------------------------
// The two providers.

/// Which way a check searches. The names (`publik`, `own_key`) are the ones the cache key,
/// `usage_daily.provider` and `sent_log.provider` hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    Publik,
    OwnKey,
}

impl SearchKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SearchKind::Publik => "publik",
            SearchKind::OwnKey => "own_key",
        }
    }

    /// How the progress line names it: "publik API" or "your Brave Search API key".
    pub fn label(self) -> &'static str {
        match self {
            SearchKind::Publik => "publik API",
            SearchKind::OwnKey => "your Brave Search API key",
        }
    }
}

/// One web search. The plagiarism check is written against this, so tests give it a provider
/// over the fake transport.
#[async_trait::async_trait]
pub trait SearchProvider: Send + Sync {
    /// Searches for `q` and returns up to `count` results. An implementation sends the query
    /// and nothing else, and never requests a result page.
    async fn search(&self, q: &str, count: u8) -> Result<SearchOutcome, SearchError>;

    /// Which provider this is.
    fn kind(&self) -> SearchKind;
}

/// The request of one publik API search: `POST {base_url}/search` with exactly `{"q",
/// "count"}`, the key as a secret `Authorization: Bearer` header, a 30 second timeout. The one
/// place the request is built: [`PublikSearch`] and the app's `publik::search` both send it.
pub fn publik_search_request(
    base_url: &str,
    key: &SecretString,
    q: &str,
    count: u8,
) -> HttpRequest {
    let url = format!("{}{SEARCH_PATH}", base_url.trim_end_matches('/'));
    HttpRequest::post_json(url, search_body(q, count))
        .header("Content-Type", HeaderValue::plain("application/json"))
        .header(
            "Authorization",
            HeaderValue::secret(format!("Bearer {}", key.expose_secret())),
        )
        .timeout(Duration::from_secs(SEARCH_TIMEOUT_SECONDS))
}

/// publik API's web search with a key and a base URL: the command line's `publik-env` and the
/// fake provider. The app searches through its own publik module, which also reads the status
/// headers. One attempt per search, never more (invariant 9).
pub struct PublikSearch {
    transport: Arc<dyn HttpTransport>,
    base_url: String,
    key: SecretString,
}

impl std::fmt::Debug for PublikSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublikSearch")
            .field("base_url", &self.base_url)
            .field("key", &"***")
            .finish()
    }
}

impl PublikSearch {
    pub fn new(
        transport: Arc<dyn HttpTransport>,
        base_url: impl Into<String>,
        key: impl Into<SecretString>,
    ) -> Self {
        Self {
            transport,
            base_url: base_url.into(),
            key: key.into(),
        }
    }
}

#[async_trait::async_trait]
impl SearchProvider for PublikSearch {
    async fn search(&self, q: &str, count: u8) -> Result<SearchOutcome, SearchError> {
        let req = publik_search_request(&self.base_url, &self.key, q, count);
        let resp = self
            .transport
            .send(req)
            .await
            .map_err(search_transport_error)?;
        tracing::info!(
            provider = "publik",
            endpoint = SEARCH_PATH,
            status = resp.status,
            bytes = resp.body.len(),
            "search answered"
        );
        if (200..=299).contains(&resp.status) {
            parse_search_answer(
                &resp.body,
                resp.header(crate::net::recording::CHARGE_HEADER),
            )
        } else {
            Err(search_error(resp.status, &resp.body))
        }
    }

    fn kind(&self) -> SearchKind {
        SearchKind::Publik
    }
}

/// Brave Search's web search endpoint.
pub const BRAVE_SEARCH_URL: &str = "https://api.search.brave.com/res/v1/web/search";
/// The header that carries the user's Brave Search API key, and nothing else does.
pub const BRAVE_KEY_HEADER: &str = "X-Subscription-Token";
/// What the search key's Test in Settings searches for, with `count` 1.
pub const TEST_QUERY: &str = "redpen";
/// What the search key's Test shows when the search worked.
pub const TEST_WORKS: &str = "Works.";

/// A query-string value, percent-encoded: every byte but the unreserved characters of RFC 3986
/// (letters, digits, `-`, `.`, `_`, `~`) as `%XX` in upper-case hex, so a space is `%20` and a
/// double quote `%22`.
pub fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 3);
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The address of one Brave search: `…/web/search?q=<q>&count=<count>`.
pub fn brave_search_url(q: &str, count: u8) -> String {
    format!("{BRAVE_SEARCH_URL}?q={}&count={count}", percent_encode(q))
}

/// The request of one Brave search: a `GET` of [`brave_search_url`] with the key as a secret
/// `X-Subscription-Token` header and `Accept: application/json`, a 30 second timeout.
pub fn brave_search_request(key: &SecretString, q: &str, count: u8) -> HttpRequest {
    HttpRequest::get(brave_search_url(q, count))
        .header("Accept", HeaderValue::plain("application/json"))
        .header(
            BRAVE_KEY_HEADER,
            HeaderValue::secret(key.expose_secret().to_string()),
        )
        .timeout(Duration::from_secs(SEARCH_TIMEOUT_SECONDS))
}

/// Reads a Brave answer: each of `web.results` maps to `{url, title, snippet: description,
/// site: meta_url.hostname, age: the date part of page_age}`. An answer with no `web` has no
/// results. A result without a `url` is skipped; a missing hostname is the URL's host. A
/// recording that already holds the mapped names (`snippet`, `site`, `age`) reads the same.
pub fn parse_brave_answer(body: &[u8]) -> Result<SearchOutcome, SearchError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| SearchError::InvalidAnswer)?;
    if !value.is_object() {
        return Err(SearchError::InvalidAnswer);
    }
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    let items = value
        .pointer("/web/results")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let results = items
        .iter()
        .filter_map(|item| {
            let url = text(item.get("url")).filter(|u| !u.trim().is_empty())?;
            let site = text(item.pointer("/meta_url/hostname"))
                .or_else(|| text(item.get("site")))
                .filter(|s| !s.is_empty())
                .or_else(|| url_host(&url))
                .unwrap_or_default();
            let age = text(item.get("page_age"))
                .or_else(|| text(item.get("age")))
                .map(|a| a.split('T').next().unwrap_or("").trim().to_string())
                .filter(|a| !a.is_empty());
            Some(SearchResult {
                title: text(item.get("title")).unwrap_or_default(),
                snippet: text(item.get("description"))
                    .or_else(|| text(item.get("snippet")))
                    .unwrap_or_default(),
                site,
                age,
                url,
            })
        })
        .collect();
    Ok(SearchOutcome {
        results,
        charge_micros: None,
        from_cache: false,
    })
}

/// The error for a Brave response that is not a 2xx.
pub fn brave_error(status: u16) -> SearchError {
    match status {
        401 | 403 => SearchError::KeyRefused,
        code => SearchError::Brave { code },
    }
}

/// Web search with the user's own Brave Search API key.
pub struct BraveSearch {
    transport: Arc<dyn HttpTransport>,
    key: SecretString,
    sleeper: Arc<dyn Sleeper>,
}

impl std::fmt::Debug for BraveSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BraveSearch").field("key", &"***").finish()
    }
}

impl BraveSearch {
    pub fn new(
        transport: Arc<dyn HttpTransport>,
        key: impl Into<SecretString>,
        sleeper: Arc<dyn Sleeper>,
    ) -> Self {
        Self {
            transport,
            key: key.into(),
            sleeper,
        }
    }

    /// The Test button of Settings → Providers → Web search: one search for `redpen` with
    /// `count` 1. "Works." or the error's message.
    pub async fn test(&self) -> super::ProviderTest {
        match self.search(TEST_QUERY, 1).await {
            Ok(_) => super::ProviderTest {
                ok: true,
                message: TEST_WORKS.to_string(),
            },
            Err(e) => super::ProviderTest {
                ok: false,
                message: e.message_for(SearchKind::OwnKey),
            },
        }
    }
}

#[async_trait::async_trait]
impl SearchProvider for BraveSearch {
    async fn search(&self, q: &str, count: u8) -> Result<SearchOutcome, SearchError> {
        let req = brave_search_request(&self.key, q, count);
        let mut attempt = 0;
        let outcome = loop {
            let outcome = self.transport.send(req.clone()).await;
            match &outcome {
                Ok(resp) => tracing::info!(
                    provider = "own_key",
                    endpoint = "/web/search",
                    attempt = attempt + 1,
                    status = resp.status,
                    bytes = resp.body.len(),
                    "search answered"
                ),
                Err(_) => tracing::warn!(
                    provider = "own_key",
                    endpoint = "/web/search",
                    attempt = attempt + 1,
                    "search request failed"
                ),
            }
            if attempt < RETRY_DELAYS.len() && is_retryable(&outcome) {
                self.sleeper.sleep(RETRY_DELAYS[attempt]).await;
                attempt += 1;
                continue;
            }
            break outcome;
        };
        let resp = outcome.map_err(search_transport_error)?;
        if (200..=299).contains(&resp.status) {
            parse_brave_answer(&resp.body)
        } else {
            Err(brave_error(resp.status))
        }
    }

    fn kind(&self) -> SearchKind {
        SearchKind::OwnKey
    }
}

// ---------------------------------------------------------------------------------------------
// Which provider, and the cache key.

/// Where a press of Plagiarism check goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchRoute {
    /// The saved Brave Search API key.
    OwnKey,
    /// publik API.
    Publik,
    /// Neither is set up: the search consent, and nothing is sent.
    NeedsConsent,
}

/// Contract §6a's order: a saved own search key always comes first; otherwise publik API when
/// Web search is `publik` and this computer has a publik credential; otherwise the search
/// consent. The AI provider never enters into it, so choosing a local model never turns on web
/// search.
pub fn resolve_search(
    choice: Option<SearchChoice>,
    has_search_key: bool,
    has_publik_credential: bool,
) -> SearchRoute {
    if has_search_key {
        SearchRoute::OwnKey
    } else if choice == Some(SearchChoice::Publik) && has_publik_credential {
        SearchRoute::Publik
    } else {
        SearchRoute::NeedsConsent
    }
}

/// What `ai_cache.model` and `ai_cache.prompt_id` hold for a search.
pub const SEARCH_CACHE_NAME: &str = "search";
/// The version in a search's cache key.
pub const SEARCH_CACHE_VERSION: u32 = 1;

/// The cache key of one search: SHA-256 (64 lowercase hex) of the canonical JSON of
/// `{"provider", "model": "search", "prompt": "search", "prompt_version": 1, "input": {"q",
/// "count"}}`.
pub fn search_cache_key(kind: SearchKind, q: &str, count: u8) -> String {
    let input = json!({
        "provider": kind.as_str(),
        "model": SEARCH_CACHE_NAME,
        "prompt": SEARCH_CACHE_NAME,
        "prompt_version": SEARCH_CACHE_VERSION,
        "input": {"q": q, "count": count},
    });
    crate::net::hash::hex(&Sha256::digest(canonical_json(&input).as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(v: Value) -> Vec<u8> {
        serde_json::to_vec(&v).unwrap()
    }

    #[test]
    fn the_body_is_q_and_count_only() {
        assert_eq!(
            crate::net::canonical_json(&search_body("\"largest coral reef system\"", 5)),
            r#"{"count":5,"q":"\"largest coral reef system\""}"#
        );
    }

    #[test]
    fn an_answer_gives_its_results_and_charge() {
        let body = bytes(json!({
            "object": "search.results", "query": "q", "count": 2, "more": true,
            "results": [
                {"url": "https://en.example.org/wiki/Reef", "title": "Reef", "snippet": "The largest…",
                 "site": "en.example.org", "age": "2026-09-30"},
                {"url": "https://www.example.com/reefs", "title": "Reefs", "snippet": "…", "site": ""},
                {"title": "no url"}
            ],
            "charge_micros": 10000, "request_id": "req_1"
        }));
        let outcome = parse_search_answer(&body, None).unwrap();
        assert_eq!(outcome.results.len(), 2);
        assert_eq!(outcome.results[0].age.as_deref(), Some("2026-09-30"));
        assert_eq!(outcome.results[1].site, "www.example.com");
        assert_eq!(outcome.results[1].age, None);
        assert_eq!(outcome.charge_micros, Some(10000));
        assert!(!outcome.from_cache);
        let without = bytes(json!({"results": []}));
        assert_eq!(
            parse_search_answer(&without, Some("10000"))
                .unwrap()
                .charge_micros,
            Some(10000)
        );
        assert_eq!(
            parse_search_answer(&without, None).unwrap().charge_micros,
            None
        );
    }

    #[test]
    fn a_body_without_results_is_invalid() {
        assert_eq!(
            parse_search_answer(b"{}", None),
            Err(SearchError::InvalidAnswer)
        );
        assert_eq!(
            parse_search_answer(b"<html>", None),
            Err(SearchError::InvalidAnswer)
        );
    }

    #[test]
    fn errors_map_as_the_contract_says() {
        let credit = bytes(json!({"error": {"message": "Add a plan or pack.",
                                            "top_up_url": "https://publikhq.com/wallet"}}));
        assert_eq!(
            search_error(402, &credit),
            SearchError::needs_credit(
                "Add a plan or pack.",
                Some("https://publikhq.com/wallet".into())
            )
        );
        let plan = bytes(json!({"error": {"message": "Your plan is used up.",
            "top_up_url": "https://publikhq.com/wallet",
            "plan_embed_url": "https://publikhq.com/embed/plan/ticket-a",
            "why": "w", "features": ["Plagiarism check"]}}));
        assert_eq!(
            search_error(402, &plan),
            SearchError::NeedsCredit {
                message: "Your plan is used up.".into(),
                top_up_url: Some("https://publikhq.com/wallet".into()),
                plan_embed_url: Some("https://publikhq.com/embed/plan/ticket-a".into()),
                embed_url: None,
                why: Some("w".into()),
                features: vec!["Plagiarism check".into()],
            }
        );
        assert_eq!(
            search_error(402, &plan).to_json()["plan_embed_url"],
            "https://publikhq.com/embed/plan/ticket-a"
        );
        for code in [502, 504] {
            let e = search_error(code, b"{}");
            assert_eq!(e, SearchError::ProviderFailed);
            assert_eq!(
                e.to_string(),
                "The search provider failed for this sentence; nothing was charged."
            );
        }
        assert_eq!(search_error(401, b"{}"), SearchError::Disconnected);
        assert_eq!(search_error(503, b"{}"), SearchError::Busy);
        assert_eq!(
            search_error(429, &bytes(json!({"error": {"message": "Slow down."}}))),
            SearchError::RateLimited("Slow down.".into())
        );
        let bad = search_error(400, &bytes(json!({"error": {"message": "q is too long."}})));
        assert_eq!(bad.to_string(), "publik API 400: q is too long.");
        assert_eq!(bad.to_json()["code"], 400);
    }

    #[test]
    fn transport_failures_have_their_messages() {
        assert_eq!(
            search_transport_error(TransportError::Timeout).to_string(),
            "publik API did not answer within 30 seconds. Try again."
        );
        assert_eq!(
            search_transport_error(TransportError::Offline).to_string(),
            "No connection. A plagiarism check needs a connection; checking still works."
        );
        assert!(matches!(
            search_transport_error(TransportError::Unrecorded {
                hash: "h".into(),
                path: "/search".into()
            }),
            SearchError::Other { code: 0, .. }
        ));
    }

    #[test]
    fn errors_serialise_with_kind_and_message() {
        let e = SearchError::needs_credit("m", None);
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            json!({"kind": "NeedsCredit", "message": "m", "top_up_url": null})
        );
        assert_eq!(SearchError::Busy.kind(), "Busy");
        assert_eq!(
            SearchError::InvalidAnswer.to_string(),
            "The search answer could not be used."
        );
        assert_eq!(SearchError::Disconnected.kind(), "Disconnected");
    }

    // The providers.

    use crate::clock::FakeSleeper;
    use crate::net::{FakeEntry, FakeTransport, Method};

    const Q: &str = "\"largest coral reef system\"";

    fn key() -> SecretString {
        SecretString::from("test-search-key-b")
    }

    #[test]
    fn the_publik_request_is_post_search_with_the_key_only_in_authorization() {
        let req = publik_search_request("https://publikhq.com/api/v1/", &key(), Q, 5);
        assert_eq!(req.method, Method::Post);
        assert_eq!(req.url, "https://publikhq.com/api/v1/search");
        assert_eq!(req.timeout, Duration::from_secs(30));
        assert_eq!(
            req.body,
            crate::net::Body::Json(json!({"q": Q, "count": 5}))
        );
        let with_key: Vec<&str> = req
            .headers
            .iter()
            .filter(|(_, v)| v.expose().contains("test-search-key-b"))
            .map(|(n, _)| n.as_str())
            .collect();
        assert_eq!(with_key, ["Authorization"]);
        assert!(
            req.headers
                .iter()
                .all(|(n, v)| n != "Authorization" || v.is_secret())
        );
        assert!(!format!("{req:?}").contains("test-search-key-b"));
    }

    #[test]
    fn the_brave_request_carries_q_and_count_and_the_key_only_in_its_header() {
        let req = brave_search_request(&key(), Q, 5);
        assert_eq!(req.method, Method::Get);
        assert_eq!(
            req.url,
            "https://api.search.brave.com/res/v1/web/search?q=%22largest%20coral%20reef%20system%22&count=5"
        );
        assert_eq!(req.body, crate::net::Body::Empty);
        let names: Vec<&str> = req.headers.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Accept", "X-Subscription-Token"]);
        assert!(req.headers[1].1.is_secret());
        assert_eq!(req.headers[1].1.expose(), "test-search-key-b");
        assert!(!req.url.contains("test-search-key-b"));
        assert!(!format!("{req:?}").contains("test-search-key-b"));
        assert_eq!(
            crate::net::request_path(&req.url),
            "/web/search?count=5&q=%22largest%20coral%20reef%20system%22"
        );
    }

    #[test]
    fn queries_are_percent_encoded() {
        assert_eq!(percent_encode("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(percent_encode("\"é & 1+1\""), "%22%C3%A9%20%26%201%2B1%22");
    }

    #[test]
    fn a_brave_answer_maps_to_results() {
        let body = bytes(json!({"type": "search", "web": {"results": [
            {"url": "https://www.example.org/reefs", "title": "Reefs",
             "description": "The <strong>largest</strong> coral reef system…",
             "page_age": "2026-09-30T08:15:00", "meta_url": {"hostname": "www.example.org"}},
            {"url": "https://example.com/a", "title": "A", "description": "…"},
            {"title": "no url"}
        ]}}));
        let outcome = parse_brave_answer(&body).unwrap();
        assert_eq!(outcome.results.len(), 2);
        assert_eq!(
            outcome.results[0],
            SearchResult {
                url: "https://www.example.org/reefs".into(),
                title: "Reefs".into(),
                snippet: "The <strong>largest</strong> coral reef system…".into(),
                site: "www.example.org".into(),
                age: Some("2026-09-30".into()),
            }
        );
        assert_eq!(outcome.results[1].site, "example.com");
        assert_eq!(outcome.results[1].age, None);
        assert_eq!(outcome.charge_micros, None);
        // No `web` at all: nothing was found.
        assert!(parse_brave_answer(b"{}").unwrap().results.is_empty());
        assert_eq!(
            parse_brave_answer(b"<html>"),
            Err(SearchError::InvalidAnswer)
        );
        assert_eq!(parse_brave_answer(b"[]"), Err(SearchError::InvalidAnswer));
    }

    #[test]
    fn brave_errors_have_their_messages() {
        for code in [401, 403] {
            assert_eq!(brave_error(code), SearchError::KeyRefused);
        }
        assert_eq!(
            SearchError::KeyRefused.to_string(),
            "Brave Search did not accept the key. Check it in Settings → Providers."
        );
        assert_eq!(
            brave_error(429).to_string(),
            "Brave Search answered 429. Try again later."
        );
        assert_eq!(
            brave_error(500).to_json(),
            json!({"kind": "Brave", "code": 500,
                   "message": "Brave Search answered 500. Try again later."})
        );
        assert_eq!(
            SearchError::Timeout.message_for(SearchKind::OwnKey),
            "Brave Search did not answer within 30 seconds."
        );
        assert_eq!(
            SearchError::Timeout.message_for(SearchKind::Publik),
            "publik API did not answer within 30 seconds. Try again."
        );
        assert_eq!(
            SearchError::Offline.message_for(SearchKind::OwnKey),
            "No connection. A plagiarism check needs a connection; checking still works."
        );
    }

    fn brave(entries: Vec<FakeEntry>) -> (Arc<FakeTransport>, Arc<FakeSleeper>, BraveSearch) {
        let fake = Arc::new(FakeTransport::scripted(entries));
        let sleeper = Arc::new(FakeSleeper::new());
        let search = BraveSearch::new(fake.clone(), key(), sleeper.clone());
        (fake, sleeper, search)
    }

    #[tokio::test]
    async fn brave_retries_twice_on_429_then_gives_the_answer() {
        let req = brave_search_request(&key(), Q, 5);
        let ok = json!({"web": {"results": [{"url": "https://example.org/a", "title": "A",
            "description": "largest coral reef system"}]}});
        let (fake, sleeper, search) = brave(vec![
            FakeEntry::reply(&req, 429, json!({})),
            FakeEntry::reply(&req, 503, json!({})),
            FakeEntry::reply(&req, 200, ok),
        ]);
        let outcome = search.search(Q, 5).await.unwrap();
        assert_eq!(outcome.results.len(), 1);
        assert_eq!(fake.requests_seen().len(), 3);
        assert_eq!(
            sleeper.sleeps(),
            [Duration::from_millis(500), Duration::from_secs(1)]
        );
        assert_eq!(search.kind(), SearchKind::OwnKey);
    }

    #[tokio::test]
    async fn brave_gives_up_after_three_attempts_and_never_retries_a_refused_key() {
        let req = brave_search_request(&key(), Q, 5);
        let (fake, _, search) = brave(vec![FakeEntry::reply(&req, 429, json!({}))]);
        assert_eq!(
            search.search(Q, 5).await,
            Err(SearchError::Brave { code: 429 })
        );
        assert_eq!(fake.requests_seen().len(), 3);

        let (fake, sleeper, search) = brave(vec![FakeEntry::reply(&req, 401, json!({}))]);
        assert_eq!(search.search(Q, 5).await, Err(SearchError::KeyRefused));
        assert_eq!(fake.requests_seen().len(), 1);
        assert!(sleeper.sleeps().is_empty());

        let (fake, _, search) = brave(vec![FakeEntry::failing(&req, TransportError::Timeout)]);
        assert_eq!(search.search(Q, 5).await, Err(SearchError::Timeout));
        assert_eq!(fake.requests_seen().len(), 3);
    }

    #[tokio::test]
    async fn the_search_keys_test_sends_one_search_for_redpen() {
        let req = brave_search_request(&key(), "redpen", 1);
        let (fake, _, search) = brave(vec![FakeEntry::reply(
            &req,
            200,
            json!({"web": {"results": []}}),
        )]);
        let result = search.test().await;
        assert!(result.ok);
        assert_eq!(result.message, "Works.");
        let seen = fake.requests_seen();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].url.ends_with("/web/search?q=redpen&count=1"));

        let (_, _, search) = brave(vec![FakeEntry::reply(&req, 403, json!({}))]);
        let result = search.test().await;
        assert!(!result.ok);
        assert_eq!(
            result.message,
            "Brave Search did not accept the key. Check it in Settings → Providers."
        );
    }

    #[tokio::test]
    async fn publik_search_is_one_attempt_whatever_the_answer() {
        let req = publik_search_request("https://publikhq.com/api/v1", &key(), Q, 5);
        for (status, expected) in [
            (429, SearchError::RateLimited("Slow down.".into())),
            (502, SearchError::ProviderFailed),
            (503, SearchError::Busy),
        ] {
            let fake = Arc::new(FakeTransport::scripted(vec![FakeEntry::reply(
                &req,
                status,
                json!({"error": {"message": "Slow down."}}),
            )]));
            let search = PublikSearch::new(fake.clone(), "https://publikhq.com/api/v1", key());
            assert_eq!(search.search(Q, 5).await, Err(expected));
            assert_eq!(fake.requests_seen().len(), 1, "{status}");
        }
        let fake = Arc::new(FakeTransport::scripted(vec![FakeEntry::reply(
            &req,
            200,
            json!({"results": [{"url": "https://example.org/a", "title": "A",
                "snippet": "s", "site": "example.org"}], "charge_micros": 10000}),
        )]));
        let search = PublikSearch::new(fake.clone(), "https://publikhq.com/api/v1", key());
        let outcome = search.search(Q, 5).await.unwrap();
        assert_eq!(outcome.charge_micros, Some(10_000));
        assert_eq!(search.kind(), SearchKind::Publik);
        assert!(!format!("{search:?}").contains("test-search-key-b"));
    }

    #[test]
    fn the_own_search_key_always_comes_first() {
        use SearchChoice::*;
        for choice in [None, Some(Publik), Some(OwnKey)] {
            for credential in [false, true] {
                assert_eq!(
                    resolve_search(choice, true, credential),
                    SearchRoute::OwnKey
                );
            }
        }
        assert_eq!(
            resolve_search(Some(Publik), false, true),
            SearchRoute::Publik
        );
        assert_eq!(
            resolve_search(Some(Publik), false, false),
            SearchRoute::NeedsConsent
        );
        // Not chosen yet, or the own key chosen and since removed: the consent.
        assert_eq!(resolve_search(None, false, true), SearchRoute::NeedsConsent);
        assert_eq!(
            resolve_search(Some(OwnKey), false, true),
            SearchRoute::NeedsConsent
        );
    }

    #[test]
    fn the_cache_key_is_sha256_of_the_canonical_input() {
        // Written out by hand from the spec: keys sorted, no whitespace.
        let canonical = r#"{"input":{"count":5,"q":"\"a b\""},"model":"search","prompt":"search","prompt_version":1,"provider":"publik"}"#;
        let expected = crate::net::hash::hex(&Sha256::digest(canonical.as_bytes()));
        assert_eq!(search_cache_key(SearchKind::Publik, "\"a b\"", 5), expected);
        assert_ne!(search_cache_key(SearchKind::OwnKey, "\"a b\"", 5), expected);
        assert_ne!(search_cache_key(SearchKind::Publik, "\"a b\"", 1), expected);
        assert_eq!(SearchKind::OwnKey.as_str(), "own_key");
        assert_eq!(SearchKind::Publik.label(), "publik API");
        assert_eq!(SearchKind::OwnKey.label(), "your Brave Search API key");
    }
}
