//! Module 09 tests in the core (docs/modules/09-plagiarism-check.md, Acceptance tests): the plan
//! (limits, sentences, phrases, the eight that are searched), matching, citations, the two search
//! providers and the check itself, driven end to end with `FakeTransport`. A test named `tNN_…`
//! covers bullet NN, `e_…` an error path of Scope 12, and `s_…` a Scope bullet the numbered list
//! leaves implicit. The reducer half of bullets 13, 16 and 18 is in
//! app/src/state/09-plagiarism.test.ts; the golden cases of bullets 1, 2, 3, 4, 7 and 8 are in
//! tests/cases/09-plagiarism-check.
//!
//! Expected values come from the spec (its messages, thresholds and the citation table of Scope
//! 8), Unicode UAX #29 (sentence and word boundaries), FIPS 180-4 (SHA-256), module 03's
//! hand-written publik answers in tests/cases/03-publik, module 04's redaction corpus and the
//! fixtures below, which are true by construction; the arithmetic is in
//! tests/cases/09-plagiarism-check/REFERENCE.md. Nothing here is taken from Redpen's own output.
//!
//! The spec's Design notes name the pure functions (`plan`, `strength`, `cite`, `find_spans`,
//! `resolve_search`) and the two providers, and leave the check's exact arguments open. Every
//! call into the module goes through `mod api`, which hands plans, reports and errors back as
//! the JSON the interface receives, so a different signature changes one line there and no
//! expected value. The JSON readers below accept a sentence's state either nested
//! (`"state": {"state": "search", "query": …}`) or flat.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use redpen_core::clock::{FakeClock, FakeSleeper};
use redpen_core::net::{
    Body, FakeEntry, FakeTransport, HttpRequest, Method, TransportError, canonical_json,
};
use redpen_core::provider::{AiClient, NoopStatusSink};
use redpen_core::store::Db;
use redpen_core::store::settings::SearchChoice;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

// ---------------------------------------------------------------------------------------------
// The module's API. Everything outside this block uses only names the spec or earlier modules
// give.

mod api {
    use std::ops::Range;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use redpen_core::clock::Sleeper;
    use redpen_core::flow::plagiarism as flow;
    use redpen_core::net::HttpTransport;
    use redpen_core::plagiarism::cite::Date;
    use redpen_core::plagiarism::{CitationStyle, PlagiarismError, PlagiarismReport};
    use redpen_core::provider::{AiClient, SecretString};
    use serde::Serialize;
    use serde_json::{Value, json};

    pub use redpen_core::provider::search::{
        BraveSearch, PublikSearch, SearchError, SearchKind, SearchProvider, SearchResult,
        SearchRoute, resolve_search,
    };

    fn to_json<T: Serialize>(value: &T) -> Value {
        serde_json::to_value(value).expect("a plagiarism result serialises")
    }

    /// `{"kind", "message"}`, as the command line prints it and the popup receives it.
    fn error_json(e: &PlagiarismError) -> Value {
        let kind = match e {
            PlagiarismError::TooFew { .. } => "TooFew",
            PlagiarismError::TooMany { .. } => "TooMany",
            #[allow(unreachable_patterns)]
            _ => "Other",
        };
        json!({"kind": kind, "message": e.to_string()})
    }

    /// `plan(text)`: the plan as JSON, or the error.
    pub fn plan(text: &str) -> Result<Value, Value> {
        redpen_core::plagiarism::plan(text)
            .map(|p| to_json(&p))
            .map_err(|e| error_json(&e))
    }

    /// `strength(query, snippet)`.
    pub fn strength(query: &str, snippet: &str) -> f32 {
        redpen_core::plagiarism::strength(query, snippet)
    }

    /// `cite(result, style, accessed)` with the style by its settings name and the access date
    /// as `YYYY-MM-DD`.
    pub fn cite(result: &SearchResult, style: &str, accessed: &str) -> String {
        let style = match style {
            "apa7" => CitationStyle::Apa7,
            "mla9" => CitationStyle::Mla9,
            "chicago18" => CitationStyle::Chicago18,
            other => panic!("no citation style {other}"),
        };
        let accessed = Date::parse(accessed).expect("an ISO date");
        redpen_core::plagiarism::cite::cite(result, style, accessed)
    }

    /// `Date::parse`, as whether the text is an ISO date.
    pub fn is_iso_date(text: &str) -> bool {
        Date::parse(text).is_some()
    }

    /// `find_spans(text)`.
    pub fn find_spans(text: &str) -> Vec<Range<usize>> {
        redpen_core::redact::find_spans(text)
    }

    /// publik API's search over a transport, a base URL and a key.
    pub fn publik(
        transport: Arc<dyn HttpTransport>,
        base_url: &str,
        key: &str,
    ) -> Arc<dyn SearchProvider> {
        Arc::new(PublikSearch::new(
            transport,
            base_url.to_string(),
            SecretString::from(key.to_string()),
        ))
    }

    /// The own Brave Search API key over a transport, with the sleeper its retries wait on.
    pub fn brave(
        transport: Arc<dyn HttpTransport>,
        key: &str,
        sleeper: Arc<dyn Sleeper>,
    ) -> Arc<dyn SearchProvider> {
        Arc::new(BraveSearch::new(
            transport,
            SecretString::from(key.to_string()),
            sleeper,
        ))
    }

    /// One search through a provider: the outcome as JSON, or the error itself.
    pub async fn search(
        provider: &dyn SearchProvider,
        q: &str,
        count: u8,
    ) -> Result<Value, SearchError> {
        provider.search(q, count).await.map(|o| to_json(&o))
    }

    /// The message the interface shows for a search error on this kind of provider.
    pub fn message_for(e: &SearchError, own_key: bool) -> String {
        e.message_for(if own_key {
            SearchKind::OwnKey
        } else {
            SearchKind::Publik
        })
    }

    /// `search_consent_info`, as the popup receives it: what the search consent shows on a
    /// computer with or without a publik credential, given publik's disclosure.
    pub fn search_consent_info(has_credential: bool, disclosure: &str) -> Value {
        to_json(&redpen_core::plagiarism::search_consent_info(
            has_credential,
            disclosure,
        ))
    }

    /// What the check says once the search consent was cancelled.
    pub fn needs_search_provider() -> &'static str {
        redpen_core::plagiarism::NEEDS_SEARCH_PROVIDER
    }

    /// The Plagiarism check button's tooltip.
    pub fn button_tooltip() -> &'static str {
        redpen_core::plagiarism::BUTTON_TOOLTIP
    }

    /// The lines always shown below the list of sources.
    pub fn disclaimer() -> &'static str {
        redpen_core::plagiarism::report::DISCLAIMER
    }

    /// The parts a check runs over, and the last report, which Try again starts from. The
    /// client holds the search cache, the usage counts, the sent log and the clock.
    pub struct Check {
        pub provider: Arc<dyn SearchProvider>,
        pub client: Arc<AiClient>,
        pub last: Mutex<Option<PlagiarismReport>>,
    }

    /// The check (`redpen_core::flow::plagiarism::run`): the report as JSON, or the error.
    /// `cancel_after` presses Cancel once that many searches have finished.
    pub async fn run(c: &Check, text: &str, cancel_after: Option<u32>) -> Result<Value, Value> {
        let cancel = AtomicBool::new(false);
        let progress = |done: u32, _total: u32| {
            if cancel_after.is_some_and(|n| done >= n) {
                cancel.store(true, Ordering::SeqCst);
            }
        };
        let check = flow::Check {
            provider: c.provider.as_ref(),
            store: c.client.as_ref(),
            progress: &progress,
            cancel: &cancel,
        };
        let report = flow::run(text, &check).await.map_err(|e| error_json(&e))?;
        let value = to_json(&report);
        *c.last.lock().expect("the last report") = Some(report);
        Ok(value)
    }

    /// Try again for the sentences whose search provider failed (`plagiarism_retry_failed`).
    pub async fn retry_failed(c: &Check) -> Value {
        let previous = c
            .last
            .lock()
            .expect("the last report")
            .take()
            .expect("a check ran before Try again");
        let cancel = AtomicBool::new(false);
        let check = flow::Check {
            provider: c.provider.as_ref(),
            store: c.client.as_ref(),
            progress: &flow::no_progress,
            cancel: &cancel,
        };
        let report = flow::retry_failed(&previous, &check).await;
        let value = to_json(&report);
        *c.last.lock().expect("the last report") = Some(report);
        value
    }
}

use api::{SearchError, SearchResult, SearchRoute};

// ---------------------------------------------------------------------------------------------
// Constants and messages, each from the spec section named beside it.

/// publik API's base URL (docs/PUBLIK-CONTRACT.md §3).
const BASE: &str = "https://publikhq.com/api/v1";
/// Invented keys, too short for the hygiene test's key shapes.
const KEY: &str = "pk_test_fake09";
const BRAVE_KEY: &str = "brave-fake-key-09";
/// Scope 9: the vendor's documented endpoint.
const BRAVE_URL: &str = "https://api.search.brave.com/res/v1/web/search";
/// 2026-10-26T12:00:00Z: 1,767,225,600 s at 2026-01-01, plus 298 days and 12 hours.
const T0: i64 = 1_793_016_000_000;
const TODAY: &str = "2026-10-26";

// Scope 1.
const MSG_TOO_FEW_23: &str =
    "Select at least 40 words for a plagiarism check (this selection has 23).";
const MSG_TOO_MANY_1812: &str =
    "Select at most 1,500 words for a plagiarism check (this selection has 1,812).";
// Scope 4 and the Design notes' not-checked lines.
const MSG_NONE: &str = "No sentence could be checked.";
// Scope 12.
const MSG_PROVIDER_FAILED: &str =
    "The search provider failed for this sentence; nothing was charged.";
const MSG_DISCONNECTED: &str = "publik API disconnected this computer.";
const MSG_BUSY: &str = "publik API is busy; try again in a moment";
const MSG_TIMEOUT: &str = "publik API did not answer within 30 seconds. Try again.";
const MSG_OFFLINE: &str =
    "No connection. A plagiarism check needs a connection; checking still works.";
const MSG_BRAVE_KEY: &str =
    "Brave Search did not accept the key. Check it in Settings → Providers.";
const MSG_BRAVE_TIMEOUT: &str = "Brave Search did not answer within 30 seconds.";
const MSG_OWN_KEY_HINT: &str = " Or use your own search key in Settings.";

// ---------------------------------------------------------------------------------------------
// Fixtures, true by construction.

/// The repository root: the first ancestor of this crate that holds the workspace Cargo.toml.
fn repo_root() -> PathBuf {
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    loop {
        if let Ok(text) = fs::read_to_string(dir.join("Cargo.toml"))
            && text.contains("[workspace]")
        {
            return dir;
        }
        assert!(dir.pop(), "no workspace Cargo.toml above the crate");
    }
}

fn cases(module: &str) -> PathBuf {
    repo_root().join("tests").join("cases").join(module)
}

const NOUNS: [&str; 23] = [
    "lantern",
    "gate",
    "ferry",
    "warehouse",
    "chapel",
    "bridge",
    "tavern",
    "lighthouse",
    "bakery",
    "workshop",
    "library",
    "stable",
    "fountain",
    "market",
    "tower",
    "cottage",
    "windmill",
    "granary",
    "schoolhouse",
    "boathouse",
    "forge",
    "orchard",
    "station",
];
const COLOURS: [&str; 23] = [
    "crimson",
    "yellow",
    "green",
    "white",
    "blue",
    "orange",
    "grey",
    "purple",
    "scarlet",
    "brown",
    "silver",
    "golden",
    "black",
    "pink",
    "violet",
    "turquoise",
    "ivory",
    "maroon",
    "olive",
    "amber",
    "indigo",
    "copper",
    "bronze",
];

/// The words of harbour sentence `i`: 11 words, so its one window is the whole sentence
/// (L = min(12, 11)) and its query is these words in double quotes.
fn phrase(i: usize) -> String {
    format!(
        "The {} near the old harbour was painted bright {} again",
        NOUNS[i], COLOURS[i]
    )
}

fn sentence(i: usize) -> String {
    format!("{}.", phrase(i))
}

fn query(i: usize) -> String {
    format!("\"{}\"", phrase(i))
}

/// Harbour sentences 0 to n − 1, one space apart: n sentences of 11 words.
fn harbour(n: usize) -> String {
    (0..n).map(sentence).collect::<Vec<_>>().join(" ")
}

/// `n` words in sentences of at most seven, so the count is exact and nothing is searchable.
fn words(n: usize) -> String {
    let mut out = String::new();
    for i in 0..n {
        if i % 7 == 0 {
            out.push_str(if i == 0 { "Tide" } else { " Tide" });
        } else {
            out.push_str(" tide");
        }
        if i % 7 == 6 || i == n - 1 {
            out.push('.');
        }
    }
    out
}

/// A 20-word sentence whose words 6 to 16 (from 0) have six letters or more. The windows from
/// word 5 and from word 6 both hold all eleven; the earlier one wins (REFERENCE.md).
const TWENTY: &str = "We saw in the end that seventeen northern harbours through several winters quietly gathered remarkable merchants because tides were calm.";
const TWENTY_QUERY: &str = "\"that seventeen northern harbours through several winters quietly gathered remarkable merchants because\"";

/// 24 words (the address is two, `ana` and `example.com`). Every window but the first overlaps
/// the address; without that rule the last window, with eleven long words, would win.
const WITH_EMAIL: &str = "We had to ask if you can send the new list to ana@example.com before Thursday morning because several northern customers requested corrected invoices.";
const WITH_EMAIL_QUERY: &str = "\"We had to ask if you can send the new list to\"";

/// 15 words with the number as word 8: each of the four 12-word windows holds it.
const WITH_NUMBER: &str = "Your replacement order has shipped today under number 123456789 from the northern warehouse this week.";

/// 10 words, 9 of them between the marks: 90%.
const QUOTED: &str = "Remember “the river keeps its own slow patient counsel always”.";

/// A 12-word sentence: 10 word 3-grams, so thresholds fall on whole tenths.
const TWELVE: &str =
    "Silver herring crowded the narrow channel before every autumn storm reached land.";
const TWELVE_QUERY: &str =
    "\"Silver herring crowded the narrow channel before every autumn storm reached land\"";

fn result(url: &str, title: &str, snippet: &str, site: &str, age: Option<&str>) -> Value {
    json!({"url": url, "title": title, "snippet": snippet, "site": site, "age": age})
}

/// A result whose snippet holds harbour sentence `i` whole: strength 1.0.
fn copy_of(i: usize) -> Value {
    result(
        &format!("https://archive.example.org/harbour/{i}"),
        "Harbour notes",
        &format!(
            "From the notebook: <strong>{}</strong>, as the keeper wrote.",
            phrase(i)
        ),
        "archive.example.org",
        Some("2026-09-30"),
    )
}

fn search_request(q: &str) -> HttpRequest {
    HttpRequest::post_json(format!("{BASE}/search"), json!({"q": q, "count": 5}))
}

/// publik's answer to `q`: these results and a charge of one cent.
fn found(q: &str, results: Vec<Value>) -> FakeEntry {
    FakeEntry::reply(
        &search_request(q),
        200,
        json!({"results": results, "charge_micros": 10000}),
    )
}

/// One of module 03's hand-written publik answers, as the answer to `q`.
fn publik_fake(q: &str, name: &str) -> FakeEntry {
    let path = cases("03-publik").join(format!("{name}.fake.json"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let fake: Value = serde_json::from_str(&text).expect("a fake answer is JSON");
    let status = u16::try_from(fake["status"].as_u64().expect("a status")).expect("a status");
    let mut entry = FakeEntry::reply(&search_request(q), status, fake["body"].clone());
    if let Some(headers) = fake["headers"].as_object() {
        for (name, value) in headers {
            entry
                .headers
                .push((name.clone(), value.as_str().unwrap_or_default().to_string()));
        }
    }
    entry
}

/// Empty answers for harbour sentences `range`.
fn nothing_for(range: std::ops::Range<usize>) -> Vec<FakeEntry> {
    range.map(|i| found(&query(i), Vec::new())).collect()
}

/// Percent-encodes everything but the unreserved characters; a space as `space`.
fn encode(text: &str, space: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(b));
            }
            b' ' => out.push_str(space),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// The Brave request for `q`, in both spellings of a space a URL may carry.
fn brave_requests(q: &str, count: u8) -> Vec<HttpRequest> {
    ["%20", "+"]
        .iter()
        .map(|space| HttpRequest::get(format!("{BRAVE_URL}?q={}&count={count}", encode(q, space))))
        .collect()
}

/// Brave answering `q` with `status` and `body`, whichever way the space is written.
fn brave_reply(q: &str, count: u8, status: u16, body: Value) -> Vec<FakeEntry> {
    brave_requests(q, count)
        .iter()
        .map(|r| FakeEntry::reply(r, status, body.clone()))
        .collect()
}

fn brave_failing(q: &str, error: TransportError) -> Vec<FakeEntry> {
    brave_requests(q, 5)
        .iter()
        .map(|r| FakeEntry::failing(r, error.clone()))
        .collect()
}

fn brave_nothing() -> Value {
    json!({"web": {"results": []}})
}

/// The query string of a URL, decoded: `(name, value)` pairs in the order sent.
fn query_pairs(url: &str) -> Vec<(String, String)> {
    let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (name, value) = p.split_once('=').unwrap_or((p, ""));
            (decode(name), decode(value))
        })
        .collect()
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).expect("two hex digits");
                out.push(u8::from_str_radix(hex, 16).expect("two hex digits"));
                i += 2;
            }
            other => out.push(other),
        }
        i += 1;
    }
    String::from_utf8(out).expect("a query decodes to UTF-8")
}

// ---------------------------------------------------------------------------------------------
// The desk a check runs on, with the fakes kept for the assertions.

struct Desk {
    check: api::Check,
    net: Arc<FakeTransport>,
    client: Arc<AiClient>,
    sleeper: Arc<FakeSleeper>,
}

fn desk(entries: Vec<FakeEntry>, own_key: bool) -> Desk {
    let net = Arc::new(FakeTransport::scripted(entries));
    desk_on(net, own_key)
}

fn desk_on(net: Arc<FakeTransport>, own_key: bool) -> Desk {
    let clock = Arc::new(FakeClock::at(T0));
    let sleeper = Arc::new(FakeSleeper::new());
    let client = Arc::new(AiClient::new(
        net.clone(),
        Db::open_in_memory().expect("an in-memory redpen.db"),
        clock,
        sleeper.clone(),
        Arc::new(NoopStatusSink),
    ));
    let provider = if own_key {
        api::brave(net.clone(), BRAVE_KEY, sleeper.clone())
    } else {
        api::publik(net.clone(), BASE, KEY)
    };
    Desk {
        check: api::Check {
            provider,
            client: client.clone(),
            last: Mutex::new(None),
        },
        net,
        client,
        sleeper,
    }
}

impl Desk {
    async fn run(&self, text: &str) -> Value {
        api::run(&self.check, text, None)
            .await
            .unwrap_or_else(|e| panic!("the check was refused: {e}"))
    }

    fn requests(&self) -> Vec<HttpRequest> {
        self.net.requests_seen()
    }

    /// The `q` of every publik search sent, in order.
    fn queries(&self) -> Vec<String> {
        self.requests()
            .iter()
            .map(|r| match &r.body {
                Body::Json(v) => v["q"].as_str().unwrap_or_default().to_string(),
                Body::Empty => String::new(),
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------------------------
// Readers of the JSON the interface receives.

fn sentences(v: &Value) -> &Vec<Value> {
    v["sentences"].as_array().expect("sentences")
}

/// A sentence's state name, nested under `state` or flat.
fn state_of(s: &Value) -> String {
    match &s["state"] {
        Value::String(name) => name.clone(),
        nested => nested["state"].as_str().unwrap_or_default().to_string(),
    }
}

/// A `search` sentence's query, nested under `state` or flat.
fn query_of(s: &Value) -> Option<String> {
    s["state"]["query"]
        .as_str()
        .or_else(|| s["query"].as_str())
        .map(str::to_string)
}

fn states(plan: &Value) -> Vec<String> {
    sentences(plan).iter().map(state_of).collect()
}

fn index_of(s: &Value) -> usize {
    usize::try_from(s["index"].as_u64().expect("an index")).expect("an index")
}

/// The `index` of every sentence in this state.
fn indices_in(plan: &Value, state: &str) -> Vec<usize> {
    sentences(plan)
        .iter()
        .filter(|s| state_of(s) == state)
        .map(index_of)
        .collect()
}

/// The sentence's own text: its span, without the white space around it.
fn span_text<'a>(text: &'a str, s: &Value) -> &'a str {
    let start = usize::try_from(s["start"].as_u64().expect("start")).expect("start");
    let end = usize::try_from(s["end"].as_u64().expect("end")).expect("end");
    text[start..end].trim()
}

fn labels(report: &Value) -> Vec<Option<String>> {
    sentences(report)
        .iter()
        .map(|s| s["label"].as_str().map(str::to_string))
        .collect()
}

fn sources(s: &Value) -> &Vec<Value> {
    s["sources"].as_array().expect("sources")
}

fn lines(report: &Value) -> Vec<String> {
    report["not_checked"]
        .as_array()
        .expect("not_checked")
        .iter()
        .map(|l| l.as_str().unwrap_or_default().to_string())
        .collect()
}

fn text_of(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Bullet 1: the limits.

#[test]
fn t01_23_words_are_too_few_and_1812_too_many() {
    let few = api::plan(&words(23)).expect_err("23 words");
    assert_eq!(few["kind"], "TooFew");
    assert_eq!(few["message"], MSG_TOO_FEW_23);

    let many = api::plan(&words(1812)).expect_err("1,812 words");
    assert_eq!(many["kind"], "TooMany");
    assert_eq!(many["message"], MSG_TOO_MANY_1812);
}

#[test]
fn t01_the_limits_are_40_and_1500_words_inclusive() {
    let e = api::plan(&words(39)).expect_err("39 words");
    assert_eq!(
        e["message"],
        "Select at least 40 words for a plagiarism check (this selection has 39)."
    );
    assert!(api::plan(&words(40)).is_ok(), "40 words are enough");
    assert!(api::plan(&words(1500)).is_ok(), "1,500 words are allowed");
    let e = api::plan(&words(1501)).expect_err("1,501 words");
    assert_eq!(
        e["message"],
        "Select at most 1,500 words for a plagiarism check (this selection has 1,501)."
    );
    // No words at all is too few as well.
    assert_eq!(api::plan("").expect_err("empty")["kind"], "TooFew");
}

#[tokio::test]
async fn t01_neither_limit_sends_a_request() {
    for (text, kind, message) in [
        (words(23), "TooFew", MSG_TOO_FEW_23),
        (words(1812), "TooMany", MSG_TOO_MANY_1812),
    ] {
        for own_key in [false, true] {
            let d = desk(Vec::new(), own_key);
            let e = api::run(&d.check, &text, None)
                .await
                .expect_err("outside the limits");
            assert_eq!(e["kind"], kind);
            assert_eq!(e["message"], message);
            assert!(d.requests().is_empty(), "{:?}", d.requests());
            assert!(d.client.db().usage_rows().expect("usage").is_empty());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Bullet 2: sentences.

#[test]
fn t02_sentences_of_5_8_and_20_words_and_a_quoted_one() {
    let five = "The harbour was quiet today.";
    let eight = "Two fishing boats waited beside the stone pier.";
    let text = format!("{five} {eight} {TWENTY} {QUOTED}");
    let plan = api::plan(&text).expect("43 words");
    assert_eq!(
        states(&plan),
        ["too_short", "search", "search", "quoted"],
        "{plan}"
    );
    let all = sentences(&plan);
    for (i, (s, (own, count))) in all
        .iter()
        .zip([(five, 5), (eight, 8), (TWENTY, 20), (QUOTED, 10)])
        .enumerate()
    {
        assert_eq!(s["index"], i);
        assert_eq!(s["words"], count, "{s}");
        assert_eq!(span_text(&text, s), own);
    }
    // Eight words: L = min(12, 8), so the one window is the sentence.
    assert_eq!(
        query_of(&all[1]).as_deref(),
        Some("\"Two fishing boats waited beside the stone pier\"")
    );
    assert_eq!(plan["not_searched"], 0);
}

#[test]
fn t02_quoted_means_80_percent_between_any_pair_of_marks() {
    // Each first sentence has 10 words; `inside` of them lie between the marks.
    let filler = harbour(4);
    for (first, inside) in [
        (
            "Remember “the river keeps its own slow patient counsel always”.",
            9,
        ),
        (
            "Remember again “the river keeps its own slow patient counsel”.",
            8,
        ),
        (
            "Remember again \"the river keeps its own slow patient counsel\".",
            8,
        ),
        (
            "Remember again «the river keeps its own slow patient counsel».",
            8,
        ),
        (
            "Remember once again “the river keeps its own slow patient”.",
            7,
        ),
        (
            "Remember once again \"the river keeps its own slow patient\".",
            7,
        ),
    ] {
        let text = format!("{first} {filler}");
        let plan = api::plan(&text).expect("54 words");
        let s = &sentences(&plan)[0];
        assert_eq!(s["words"], 10, "{first}");
        let expected = if inside >= 8 { "quoted" } else { "search" };
        assert_eq!(state_of(s), expected, "{inside} of 10 words in {first}");
    }
}

// ---------------------------------------------------------------------------------------------
// Bullet 3: the phrase.

#[test]
fn t03_a_20_word_sentence_gives_its_12_word_window() {
    let text = format!("{TWENTY} {}", harbour(2));
    let plan = api::plan(&text).expect("42 words");
    let s = &sentences(&plan)[0];
    assert_eq!(s["words"], 20);
    assert_eq!(state_of(s), "search");
    assert_eq!(query_of(s).as_deref(), Some(TWENTY_QUERY));
}

#[test]
fn t03_a_window_holding_an_email_address_is_never_chosen() {
    let text = format!("{WITH_EMAIL} {}", harbour(2));
    let plan = api::plan(&text).expect("46 words");
    let s = &sentences(&plan)[0];
    assert_eq!(s["words"], 24);
    assert_eq!(state_of(s), "search");
    assert_eq!(query_of(s).as_deref(), Some(WITH_EMAIL_QUERY));
    for s in sentences(&plan) {
        let q = query_of(s).unwrap_or_default();
        assert!(!q.contains("ana"), "{q}");
        assert!(!q.contains("example.com"), "{q}");
    }
}

#[test]
fn t03_a_number_in_every_window_makes_the_sentence_private() {
    let text = format!("{WITH_NUMBER} {}", harbour(3));
    let plan = api::plan(&text).expect("48 words");
    let s = &sentences(&plan)[0];
    assert_eq!(s["words"], 15);
    assert_eq!(state_of(s), "private_details");
    assert_eq!(query_of(s), None);
    assert!(!plan.to_string().contains("123456789"), "{plan}");
    // The same words without the number are searched.
    let clean = WITH_NUMBER.replace("123456789", "seventeen");
    let plan = api::plan(&format!("{clean} {}", harbour(3))).expect("48 words");
    assert_eq!(state_of(&sentences(&plan)[0]), "search");
}

// Scope 3: a query over 400 characters loses words from its end until it fits. Twelve words of
// 40 letters make 12 × 40 + 11 + 2 = 493 characters; nine make 9 × 40 + 8 + 2 = 370 and ten 411.
#[test]
fn s_a_query_over_400_characters_loses_words_from_its_end() {
    let long: Vec<String> = "bcdfghjklmnp"
        .chars()
        .enumerate()
        .map(|(i, c)| {
            let word = c.to_string().repeat(40);
            if i == 0 { word.to_uppercase() } else { word }
        })
        .collect();
    let text = format!("{}. {}", long.join(" "), harbour(3));
    let plan = api::plan(&text).expect("45 words");
    let s = &sentences(&plan)[0];
    assert_eq!(s["words"], 12);
    let q = query_of(s).expect("a query");
    assert_eq!(q, format!("\"{}\"", long[..9].join(" ")));
    assert_eq!(q.chars().count(), 370);
}

// ---------------------------------------------------------------------------------------------
// Bullet 4: which sentences.

#[test]
fn t04_23_sentences_search_eight_spread_across_the_text() {
    let text = harbour(23);
    let plan = api::plan(&text).expect("253 words");
    assert_eq!(sentences(&plan).len(), 23);
    let chosen = [0, 3, 6, 9, 13, 16, 19, 22];
    assert_eq!(indices_in(&plan, "search"), chosen);
    assert_eq!(indices_in(&plan, "not_selected").len(), 15);
    assert_eq!(plan["not_searched"], 15);
    for i in chosen {
        let s = &sentences(&plan)[i];
        assert_eq!(query_of(s), Some(query(i)));
        assert_eq!(span_text(&text, s), sentence(i));
    }
}

// The eight are chosen among the searchable sentences only: a short sentence in front moves
// every index by one. Nine searchable give round(i × 8 / 7): 0, 1, 2, 3, 5, 6, 7, 8.
#[test]
fn t04_only_searchable_sentences_are_counted() {
    let text = format!("It was late. {}", harbour(23));
    let plan = api::plan(&text).expect("256 words");
    assert_eq!(indices_in(&plan, "too_short"), [0]);
    assert_eq!(
        indices_in(&plan, "search"),
        [1, 4, 7, 10, 14, 17, 20, 23],
        "{plan}"
    );
    assert_eq!(plan["not_searched"], 15);

    let plan = api::plan(&harbour(9)).expect("99 words");
    assert_eq!(indices_in(&plan, "search"), [0, 1, 2, 3, 5, 6, 7, 8]);
    assert_eq!(indices_in(&plan, "not_selected"), [4]);
    assert_eq!(plan["not_searched"], 1);

    let plan = api::plan(&harbour(8)).expect("88 words");
    assert_eq!(indices_in(&plan, "search"), [0, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(plan["not_searched"], 0);
}

#[tokio::test]
async fn t04_the_report_says_how_many_were_not_searched() {
    let chosen = [0, 3, 6, 9, 13, 16, 19, 22];
    let entries = chosen
        .iter()
        .map(|&i| found(&query(i), Vec::new()))
        .collect();
    let d = desk(entries, false);
    let report = d.run(&harbour(23)).await;
    assert_eq!(
        lines(&report),
        ["15 sentences not checked (a check searches 8)"]
    );
    // One search per phrase, in text order.
    let sent: Vec<String> = chosen.iter().map(|&i| query(i)).collect();
    assert_eq!(d.queries(), sent);
    assert_eq!(report["searches"], 8);

    // Nine searchable sentences leave one: the singular.
    let entries = [0, 1, 2, 3, 5, 6, 7, 8]
        .iter()
        .map(|&i| found(&query(i), Vec::new()))
        .collect();
    let d = desk(entries, false);
    let report = d.run(&harbour(9)).await;
    assert_eq!(
        lines(&report),
        ["1 sentence not checked (a check searches 8)"]
    );
}

// The Design notes' not-checked lines, in the order of Scope 2, 3 and 4, each with its count.
#[tokio::test]
async fn s_the_not_checked_lines_come_in_order_with_their_counts() {
    let text = format!(
        "It was late. Nobody came. We went home. {QUOTED} {} {WITH_NUMBER} {}",
        QUOTED.replace("Remember", "Consider"),
        harbour(23)
    );
    // Sentences 0 to 5 are set aside, so harbour sentence i is sentence i + 6.
    let entries = [0, 3, 6, 9, 13, 16, 19, 22]
        .iter()
        .map(|&i| found(&query(i), Vec::new()))
        .collect();
    let d = desk(entries, false);
    let report = d.run(&text).await;
    assert_eq!(
        lines(&report),
        [
            "3 sentences too short to check (fewer than 8 words)",
            "2 sentences quoted, not checked",
            "1 sentence not checked: contains private details",
            "15 sentences not checked (a check searches 8)",
        ]
    );
    assert_eq!(
        report["summary"],
        "Found on the web: 0 of 8 checked sentences · Similar text: 0"
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 5: the requests.

#[tokio::test]
async fn t05_publik_sends_exactly_post_search_with_the_key_in_authorization_only() {
    let q = query(0);
    let net = Arc::new(FakeTransport::scripted(vec![found(&q, vec![copy_of(0)])]));
    let provider = api::publik(net.clone(), BASE, KEY);
    let outcome = api::search(provider.as_ref(), &q, 5).await.expect("a 200");
    assert_eq!(outcome["charge_micros"], 10000);
    assert_eq!(outcome["from_cache"], false);
    assert_eq!(outcome["results"].as_array().map(Vec::len), Some(1));

    let seen = net.requests_seen();
    assert_eq!(seen.len(), 1);
    let req = &seen[0];
    assert_eq!(req.method, Method::Post);
    assert_eq!(req.url, format!("{BASE}/search"));
    let Body::Json(body) = &req.body else {
        panic!("a search has a JSON body");
    };
    // Exactly `q` and `count`: the phrase in double quotes, five results.
    assert_eq!(
        canonical_json(body),
        format!("{{\"count\":5,\"q\":\"\\\"{}\\\"\"}}", phrase(0))
    );
    assert_eq!(req.timeout, Duration::from_secs(30));

    let with_key: Vec<&String> = req
        .headers
        .iter()
        .filter(|(_, v)| v.expose().contains(KEY))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(with_key.len(), 1, "{with_key:?}");
    assert!(with_key[0].eq_ignore_ascii_case("authorization"));
    let (_, value) = req
        .headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("authorization"))
        .expect("an Authorization header");
    assert_eq!(value.expose(), format!("Bearer {KEY}"));
    assert!(value.is_secret(), "the key is a secret header value");
    assert!(!req.url.contains(KEY));
    assert!(!body.to_string().contains(KEY));
    assert!(!format!("{req:?}").contains(KEY), "{req:?}");
    // A search carries no idempotency key (docs/PUBLIK-INTEGRATION.md §6.4).
    assert!(
        !req.headers
            .iter()
            .any(|(n, _)| n.to_ascii_lowercase().contains("idempotency")),
        "{req:?}"
    );
    assert_eq!(text_of(&json!(provider.kind())), "publik");
}

#[tokio::test]
async fn t05_the_own_key_sends_the_brave_request_with_the_key_in_its_header_only() {
    let q = query(0);
    let body = json!({"web": {"results": [{
        "url": "https://www.example.org/reefs/coral",
        "title": "Coral reefs of the world",
        "description": "Reefs grow <strong>slowly</strong>.",
        "page_age": "2026-09-30T08:15:00",
        "meta_url": {"hostname": "www.example.org", "scheme": "https"},
        "language": "en"
    }, {
        "url": "https://ocean.example.net/growth",
        "title": "How fast do reefs grow?",
        "description": "A few millimetres a year.",
        "meta_url": {"hostname": "ocean.example.net"}
    }]}});
    let net = Arc::new(FakeTransport::scripted(brave_reply(&q, 5, 200, body)));
    let sleeper = Arc::new(FakeSleeper::new());
    let provider = api::brave(net.clone(), BRAVE_KEY, sleeper.clone());
    let outcome = api::search(provider.as_ref(), &q, 5).await.expect("a 200");

    // Scope 9: each result of `web.results` maps to url, title, snippet, site and age.
    assert_eq!(
        outcome["results"],
        json!([
            {"url": "https://www.example.org/reefs/coral", "title": "Coral reefs of the world",
             "snippet": "Reefs grow <strong>slowly</strong>.", "site": "www.example.org",
             "age": "2026-09-30"},
            {"url": "https://ocean.example.net/growth", "title": "How fast do reefs grow?",
             "snippet": "A few millimetres a year.", "site": "ocean.example.net", "age": null}
        ])
    );
    assert_eq!(outcome["charge_micros"], Value::Null);
    assert_eq!(outcome["from_cache"], false);

    let seen = net.requests_seen();
    assert_eq!(seen.len(), 1);
    let req = &seen[0];
    assert_eq!(req.method, Method::Get);
    assert_eq!(req.body, Body::Empty);
    assert_eq!(req.url.split('?').next(), Some(BRAVE_URL));
    let mut pairs = query_pairs(&req.url);
    pairs.sort();
    assert_eq!(
        pairs,
        [("count".to_string(), "5".to_string()), ("q".to_string(), q)]
    );
    assert!(!req.url.contains(BRAVE_KEY));

    let with_key: Vec<&String> = req
        .headers
        .iter()
        .filter(|(_, v)| v.expose().contains(BRAVE_KEY))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(with_key.len(), 1, "{with_key:?}");
    assert!(with_key[0].eq_ignore_ascii_case("x-subscription-token"));
    let (_, token) = req
        .headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("x-subscription-token"))
        .expect("the token header");
    assert_eq!(token.expose(), BRAVE_KEY);
    assert!(token.is_secret(), "the key is a secret header value");
    let (_, accept) = req
        .headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("accept"))
        .expect("an Accept header");
    assert_eq!(accept.expose(), "application/json");
    assert!(!format!("{req:?}").contains(BRAVE_KEY), "{req:?}");
    assert!(sleeper.sleeps().is_empty());
    assert_eq!(text_of(&json!(provider.kind())), "own_key");
}

// ---------------------------------------------------------------------------------------------
// Bullet 6: strength.

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn t06_identical_text_has_strength_one() {
    let q = query(0);
    assert!(close(api::strength(&q, &phrase(0)), 1.0));
    assert!(close(api::strength(&q, &q), 1.0));
    // The snippet may hold more than the phrase.
    let longer = format!("In the notes: {}, and more besides.", phrase(0));
    assert!(close(api::strength(&q, &longer), 1.0));
    // Lower case, and compatibility forms folded by NFKC (full-width letters here).
    assert!(close(api::strength(&q, &phrase(0).to_uppercase()), 1.0));
    assert!(close(
        api::strength(
            "\"coral reefs grow slowly\"",
            "ｃｏｒａｌ reefs grow slowly"
        ),
        1.0
    ));
    assert!(close(
        api::strength(&q, "Opening hours of the museum."),
        0.0
    ));
}

// A 10-word query has 8 word 3-grams; 6 consecutive shared words are 4 of them.
#[test]
fn t06_six_consecutive_words_of_a_ten_word_query_are_a_half() {
    let q = "\"warmer seasons bleach the coral and leave pale skeletons behind\"";
    let snippet = "Some seasons bleach the coral and leave nothing standing.";
    let s = api::strength(q, snippet);
    assert!(close(s, 0.5), "{s}");
    // Similar text: at least 0.3, under 0.6.
    assert!((0.3..0.6).contains(&s));
    // Seven consecutive words are 5 of 8: Found on the web.
    let s = api::strength(q, "Some seasons bleach the coral and leave pale reefs.");
    assert!(close(s, 0.625), "{s}");
    // A query of fewer than three words has no 3-gram.
    assert!(close(api::strength("\"coral reefs\"", "coral reefs"), 0.0));
}

#[test]
fn t06_tags_and_entities_match_as_plain_text() {
    let q = "\"Smith & Jones opened their northern office\"";
    let snippet =
        "<strong>Smith</strong> &amp; <strong>Jones</strong> opened their <em>northern</em> office";
    assert!(close(api::strength(q, snippet), 1.0));
    // Curly and straight apostrophes and quotes, and the other entities of Scope 6.
    let q = "\"the reef's edge is a living wall\"";
    for snippet in [
        "the reef&#39;s edge is a living wall",
        "the reef’s edge is a living wall",
        "&quot;the reef's edge is a living wall&quot;",
        "“the reef's edge is a living wall”",
        "&lt;the reef's edge&gt; is a living wall",
    ] {
        let s = api::strength(q, snippet);
        assert!(close(s, 1.0), "{snippet}: {s}");
    }
    let s = api::strength(
        "\"the reef’s edge is a living wall\"",
        "The reef's edge is a living wall.",
    );
    assert!(close(s, 1.0), "{s}");
}

// Scope 6 and the Design notes: labels are decided on the integer strength, Found at 600 and
// Similar at 300; a weaker result is not shown; results are listed by strength, then by search
// order. TWELVE has 10 word 3-grams, so k consecutive shared words give (k − 2) × 100.
#[tokio::test]
async fn s_labels_fall_at_600_and_300_and_sources_are_listed_by_strength() {
    let r = |n: u32, snippet: &str| {
        result(
            &format!("https://pages.example.org/{n}"),
            &format!("Page {n}"),
            snippet,
            "pages.example.org",
            None,
        )
    };
    let results = vec![
        r(1, "Rain fell before every autumn storm that year."),
        r(2, "Boats left the narrow channel before every tide."),
        r(
            3,
            "Each year herring crowded the narrow channel before every autumn festival.",
        ),
        r(
            4,
            "Tourists crowded the narrow channel before every autumn regatta.",
        ),
        r(
            5,
            "They say herring crowded the narrow channel before every autumn market.",
        ),
    ];
    let mut entries = vec![found(TWELVE_QUERY, results)];
    entries.extend(nothing_for(0..7));
    let d = desk(entries, false);
    let report = d.run(&format!("{TWELVE} {}", harbour(7))).await;

    let first = &sentences(&report)[0];
    assert_eq!(query_of(first).as_deref(), Some(TWELVE_QUERY));
    assert_eq!(first["label"], "found");
    let listed: Vec<(String, String, u64)> = sources(first)
        .iter()
        .map(|s| {
            (
                text_of(&s["title"]).to_string(),
                text_of(&s["label"]).to_string(),
                s["strength_permille"].as_u64().expect("a strength"),
            )
        })
        .collect();
    let row =
        |title: &str, label: &str, permille: u64| (title.to_string(), label.to_string(), permille);
    assert_eq!(
        listed,
        [
            row("Page 3", "found", 600),
            row("Page 5", "found", 600),
            row("Page 4", "similar", 500),
            row("Page 2", "similar", 300),
        ]
    );
    let ids: Vec<&str> = sources(first)
        .iter()
        .map(|s| text_of(&s["result_id"]))
        .collect();
    assert_eq!(ids, ["p1", "p2", "p3", "p4"]);
    assert_eq!(
        report["summary"],
        "Found on the web: 1 of 8 checked sentences · Similar text: 0"
    );
}

// ---------------------------------------------------------------------------------------------
// Bullets 7 and 14: a recorded run, and what the transport saw.

fn recorded_case() -> (String, Arc<FakeTransport>) {
    let case = cases("09-plagiarism-check").join("t07-two-found-one-similar");
    let text = fs::read_to_string(case.join("input.txt")).expect("the case's input");
    let net = FakeTransport::from_file(&case.join("recording.json")).expect("the case's recording");
    (text, Arc::new(net))
}

#[tokio::test]
async fn t07_a_recorded_run_with_two_found_and_one_similar() {
    let (text, net) = recorded_case();
    let d = desk_on(net, false);
    let report = d.run(&text).await;

    assert_eq!(
        report["summary"],
        "Found on the web: 2 of 8 checked sentences · Similar text: 1"
    );
    let found = Some("found".to_string());
    let similar = Some("similar".to_string());
    assert_eq!(
        labels(&report),
        [
            found,
            None,
            similar,
            None,
            Some("found".to_string()),
            None,
            None,
            None
        ]
    );
    let all = sentences(&report);
    assert_eq!(all.len(), 8);
    for s in all {
        assert_eq!(s["searched"], true, "{s}");
        assert_eq!(s["failed"], Value::Null);
        assert_eq!(state_of(s), "search");
    }
    assert_eq!(
        span_text(&text, &all[0]),
        "Coral reefs grow slowly in warm shallow water near the coast."
    );
    assert_eq!(
        span_text(&text, &all[4]),
        "Warmer seasons bleach the coral and leave pale skeletons behind."
    );

    // The strongest first; the unrelated result is not shown (REFERENCE.md has the 3-grams).
    let first = sources(&all[0]);
    assert_eq!(first.len(), 2, "{first:?}");
    assert_eq!(first[0]["url"], "https://www.example.org/reefs/coral");
    assert_eq!(first[0]["title"], "Coral reefs of the world");
    assert_eq!(first[0]["age"], "2026-09-30");
    assert_eq!(first[0]["label"], "found");
    assert_eq!(first[0]["strength_permille"], 1000);
    assert_eq!(first[1]["url"], "https://ocean.example.net/growth");
    assert_eq!(first[1]["label"], "similar");
    assert_eq!(first[1]["strength_permille"], 333);
    assert!(sources(&all[1]).is_empty());
    assert_eq!(sources(&all[2])[0]["strength_permille"], 444);
    assert_eq!(sources(&all[2])[0]["label"], "similar");
    assert_eq!(sources(&all[4])[0]["strength_permille"], 625);
    assert_eq!(sources(&all[4])[0]["label"], "found");

    assert_eq!(report["provider"], "publik");
    assert_eq!(report["searches"], 8);
    assert_eq!(report["charge_micros"], 80000);
    assert_eq!(report["stopped_after"], Value::Null);
    assert_eq!(report["stop"], Value::Null);
    assert_eq!(lines(&report), Vec::<String>::new());
    let footer = text_of(&report["provider_line"]);
    assert!(
        footer.starts_with("Searched with publik API · 8 searches · $0.08"),
        "{footer}"
    );
    // Invariant 6: what the interface receives carries no key.
    assert!(!report.to_string().contains(KEY));
}

// Invariants 2 and 13: across the whole check the transport sees eight searches and nothing
// else; no result page is requested.
#[tokio::test]
async fn t14_the_transport_sees_only_search_requests() {
    let (text, net) = recorded_case();
    let d = desk_on(net, false);
    d.run(&text).await;
    let seen = d.requests();
    assert_eq!(seen.len(), 8);
    for req in &seen {
        assert_eq!(req.method, Method::Post);
        assert_eq!(req.url, format!("{BASE}/search"));
        let Body::Json(body) = &req.body else {
            panic!("a search has a JSON body");
        };
        let mut keys: Vec<&String> = body.as_object().expect("an object").keys().collect();
        keys.sort();
        assert_eq!(keys, ["count", "q"], "{body}");
        assert_eq!(body["count"], 5);
        // Each phrase: in double quotes, at most 12 words.
        let q = text_of(&body["q"]);
        assert!(q.starts_with('"') && q.ends_with('"'), "{q}");
        assert!(q.split_whitespace().count() <= 12, "{q}");
        assert!(text.contains(q.trim_matches('"')), "{q}");
        for host in [
            "example.org",
            "example.net",
            "example.com",
            "reefwatch.example",
        ] {
            assert!(!req.url.contains(host), "{}", req.url);
        }
    }
}

#[tokio::test]
async fn t14_the_own_key_check_sees_only_brave_searches() {
    let page = json!({"web": {"results": [{
        "url": "https://archive.example.org/harbour/0",
        "title": "Harbour notes",
        "description": phrase(0),
        "page_age": "2026-09-30T08:15:00",
        "meta_url": {"hostname": "archive.example.org"}
    }]}});
    let mut entries = brave_reply(&query(0), 5, 200, page);
    for i in 1..8 {
        entries.extend(brave_reply(&query(i), 5, 200, brave_nothing()));
    }
    let d = desk(entries, true);
    let report = d.run(&harbour(8)).await;
    assert_eq!(sentences(&report)[0]["label"], "found");
    assert_eq!(sources(&sentences(&report)[0])[0]["age"], "2026-09-30");

    let seen = d.requests();
    assert_eq!(seen.len(), 8);
    for (i, req) in seen.iter().enumerate() {
        assert_eq!(req.method, Method::Get);
        assert_eq!(req.url.split('?').next(), Some(BRAVE_URL));
        let mut pairs = query_pairs(&req.url);
        pairs.sort();
        assert_eq!(
            pairs,
            [
                ("count".to_string(), "5".to_string()),
                ("q".to_string(), query(i))
            ]
        );
        assert!(!req.url.contains("archive.example.org"));
    }
    // Scope 11: no charge off publik API, and the footer names the key.
    assert_eq!(report["provider"], "own_key");
    assert_eq!(report["charge_micros"], Value::Null);
    assert_eq!(
        report["provider_line"],
        "Searched with your Brave Search API key · 8 searches"
    );
    assert!(!report.to_string().contains(BRAVE_KEY));
}

// ---------------------------------------------------------------------------------------------
// Bullet 8: citations.

fn reefs(title: &str, age: Option<&str>) -> SearchResult {
    SearchResult {
        url: "https://www.example.org/reefs/coral".to_string(),
        title: title.to_string(),
        snippet: "Coral reefs grow slowly.".to_string(),
        site: "www.example.org".to_string(),
        age: age.map(str::to_string),
    }
}

#[test]
fn t08_the_six_strings_of_scope_8() {
    let dated = reefs("Coral reefs of the world", Some("2026-09-30"));
    let undated = reefs("Coral reefs of the world", None);
    for (style, with_date, without) in [
        (
            "apa7",
            "Coral reefs of the world. (2026, September 30). example.org. https://www.example.org/reefs/coral",
            "Coral reefs of the world. (n.d.). example.org. Retrieved October 26, 2026, from https://www.example.org/reefs/coral",
        ),
        (
            "mla9",
            "\"Coral reefs of the world.\" example.org, 30 Sept. 2026, www.example.org/reefs/coral. Accessed 26 Oct. 2026.",
            "\"Coral reefs of the world.\" example.org, www.example.org/reefs/coral. Accessed 26 Oct. 2026.",
        ),
        (
            "chicago18",
            "example.org. \"Coral reefs of the world.\" September 30, 2026. https://www.example.org/reefs/coral.",
            "example.org. \"Coral reefs of the world.\" Accessed October 26, 2026. https://www.example.org/reefs/coral.",
        ),
    ] {
        assert_eq!(api::cite(&dated, style, TODAY), with_date, "{style}");
        assert_eq!(api::cite(&undated, style, TODAY), without, "{style}");
        // An age that is not an ISO date is no published date.
        for age in ["3 days ago", "2026-09", "September 30, 2026", ""] {
            let vague = reefs("Coral reefs of the world", Some(age));
            assert_eq!(api::cite(&vague, style, TODAY), without, "{style} {age:?}");
        }
    }
    assert!(api::is_iso_date("2026-09-30"));
    assert!(!api::is_iso_date("3 days ago"));
    assert!(!api::is_iso_date("2026-13-01"));
}

#[test]
fn t08_a_title_ending_in_a_question_or_exclamation_mark_gets_no_full_stop() {
    for (title, mark) in [("Are reefs dying?", '?'), ("Save the reefs!", '!')] {
        let dated = reefs(title, Some("2026-09-30"));
        assert_eq!(
            api::cite(&dated, "apa7", TODAY),
            format!(
                "{title} (2026, September 30). example.org. https://www.example.org/reefs/coral"
            )
        );
        assert_eq!(
            api::cite(&dated, "mla9", TODAY),
            format!(
                "\"{title}\" example.org, 30 Sept. 2026, www.example.org/reefs/coral. Accessed 26 Oct. 2026."
            )
        );
        assert_eq!(
            api::cite(&dated, "chicago18", TODAY),
            format!(
                "example.org. \"{title}\" September 30, 2026. https://www.example.org/reefs/coral."
            )
        );
        for style in ["apa7", "mla9", "chicago18"] {
            for r in [&dated, &reefs(title, None)] {
                let c = api::cite(r, style, TODAY);
                assert!(!c.contains(&format!("{mark}.")), "{style}: {c}");
            }
        }
    }
}

#[test]
fn t08_an_access_date_in_march_is_mar_in_mla_and_march_elsewhere() {
    let undated = reefs("Coral reefs of the world", None);
    assert_eq!(
        api::cite(&undated, "apa7", "2026-03-05"),
        "Coral reefs of the world. (n.d.). example.org. Retrieved March 5, 2026, from https://www.example.org/reefs/coral"
    );
    assert_eq!(
        api::cite(&undated, "mla9", "2026-03-05"),
        "\"Coral reefs of the world.\" example.org, www.example.org/reefs/coral. Accessed 5 Mar. 2026."
    );
    assert_eq!(
        api::cite(&undated, "chicago18", "2026-03-05"),
        "example.org. \"Coral reefs of the world.\" Accessed March 5, 2026. https://www.example.org/reefs/coral."
    );
}

// Scope 8: MLA abbreviates every month except May, June and July; the other styles never do.
#[test]
fn t08_every_month_in_each_date_form() {
    let months = [
        ("January", "Jan."),
        ("February", "Feb."),
        ("March", "Mar."),
        ("April", "Apr."),
        ("May", "May"),
        ("June", "June"),
        ("July", "July"),
        ("August", "Aug."),
        ("September", "Sept."),
        ("October", "Oct."),
        ("November", "Nov."),
        ("December", "Dec."),
    ];
    for (i, (long, mla)) in months.iter().enumerate() {
        let iso = format!("2025-{:02}-09", i + 1);
        let dated = reefs("Coral reefs of the world", Some(&iso));
        assert_eq!(
            api::cite(&dated, "apa7", &iso),
            format!(
                "Coral reefs of the world. (2025, {long} 9). example.org. https://www.example.org/reefs/coral"
            )
        );
        assert_eq!(
            api::cite(&dated, "mla9", &iso),
            format!(
                "\"Coral reefs of the world.\" example.org, 9 {mla} 2025, www.example.org/reefs/coral. Accessed 9 {mla} 2025."
            )
        );
        assert_eq!(
            api::cite(&dated, "chicago18", &iso),
            format!(
                "example.org. \"Coral reefs of the world.\" {long} 9, 2025. https://www.example.org/reefs/coral."
            )
        );
    }
}

// Scope 8: MLA drops `http://` as it drops `https://`; only a leading `www.` leaves the site.
#[test]
fn t08_mla_drops_the_scheme_and_the_site_loses_only_a_leading_www() {
    let plain = SearchResult {
        url: "http://notes.example.org/www.html".to_string(),
        title: "Field notes".to_string(),
        snippet: String::new(),
        site: "notes.example.org".to_string(),
        age: None,
    };
    assert_eq!(
        api::cite(&plain, "mla9", TODAY),
        "\"Field notes.\" notes.example.org, notes.example.org/www.html. Accessed 26 Oct. 2026."
    );
    assert_eq!(
        api::cite(&plain, "chicago18", TODAY),
        "notes.example.org. \"Field notes.\" Accessed October 26, 2026. http://notes.example.org/www.html."
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 9: a 402 stops the check.

#[tokio::test]
async fn t09_a_402_on_the_third_search_stops_the_check() {
    let mut entries = vec![
        found(&query(0), vec![copy_of(0)]),
        found(&query(1), Vec::new()),
        publik_fake(&query(2), "search-402"),
    ];
    entries.extend(nothing_for(3..8));
    let d = desk(entries, false);
    let text = harbour(8);
    let report = d.run(&text).await;

    // Two searches before it, the third itself, none after.
    assert_eq!(d.queries(), [query(0), query(1), query(2)]);
    assert_eq!(report["stopped_after"], 2);
    assert_eq!(report["searches"], 2);
    assert_eq!(
        report["summary"],
        "Stopped after 2 of 8 searches · Found on the web: 1 of 2 checked sentences · Similar text: 0"
    );
    // The finished results are kept.
    assert_eq!(sentences(&report)[0]["label"], "found");
    assert_eq!(report["charge_micros"], 20000);

    // publik's own message, then the own-key hint; exactly one link, the top-up link.
    let message = "This computer has $0.00 of publik balance. Link it to a publik account for $0.05 of free use.";
    assert_eq!(
        report["stop"]["message"],
        format!("{message}{MSG_OWN_KEY_HINT}")
    );
    assert_eq!(
        report["stop"]["link"],
        "https://publikhq.com/claim/fake-claim-token"
    );
    let whole = report.to_string();
    assert_eq!(whole.matches("https://publikhq.com/").count(), 1, "{whole}");
    assert!(!whole.contains("add-credit"), "{whole}");

    // Nothing was cached for the third: a second check answers the first two from the cache
    // and asks for the third again, and for nothing else.
    let again = d.run(&text).await;
    assert_eq!(
        d.queries(),
        [query(0), query(1), query(2), query(2)],
        "the second check"
    );
    assert_eq!(again["stopped_after"], 2);
    assert_eq!(sentences(&again)[0]["label"], "found");
}

// ---------------------------------------------------------------------------------------------
// Bullet 10: a 502 marks one sentence.

#[tokio::test]
async fn t10_a_502_on_the_fourth_search_marks_that_sentence_only() {
    for name in ["search-502", "search-504"] {
        let mut entries = nothing_for(0..3);
        // Answered in turn: the failure first, a copy of the sentence on Try again.
        entries.push(publik_fake(&query(3), name));
        entries.push(found(&query(3), vec![copy_of(3)]));
        entries.extend(nothing_for(4..8));
        let d = desk(entries, false);
        let text = harbour(8);
        let report = d.run(&text).await;

        // The other seven run, and the fourth is sent once: no automatic retry.
        let all: Vec<String> = (0..8).map(query).collect();
        assert_eq!(d.queries(), all, "{name}");
        let failed: Vec<Value> = sentences(&report)
            .iter()
            .map(|s| s["failed"].clone())
            .collect();
        let mut expected = vec![Value::Null; 8];
        expected[3] = json!(MSG_PROVIDER_FAILED);
        assert_eq!(failed, expected, "{name}");
        assert!(text_of(&failed[3]).contains("nothing was charged"));
        assert_eq!(report["searches"], 7);
        assert_eq!(report["charge_micros"], 70000);
        assert_eq!(report["stopped_after"], Value::Null);
        assert!(sources(&sentences(&report)[3]).is_empty());

        // Try again sends only the fourth.
        let retried = api::retry_failed(&d.check).await;
        let mut after = all.clone();
        after.push(query(3));
        assert_eq!(d.queries(), after, "{name}");
        let fourth = &sentences(&retried)[3];
        assert_eq!(fourth["failed"], Value::Null);
        assert_eq!(fourth["label"], "found");
        assert_eq!(sources(fourth).len(), 1);
        assert_eq!(sentences(&retried).len(), 8);
    }
}

// ---------------------------------------------------------------------------------------------
// Bullet 11: the cache.

#[tokio::test]
async fn t11_a_second_identical_check_sends_nothing_and_costs_nothing() {
    let mut entries = vec![found(&query(0), vec![copy_of(0)])];
    entries.extend(nothing_for(1..8));
    let d = desk(entries, false);
    let text = harbour(8);
    let first = d.run(&text).await;
    assert_eq!(d.requests().len(), 8);
    assert_eq!(first["charge_micros"], 80000);

    let second = d.run(&text).await;
    assert_eq!(d.requests().len(), 8, "the second check sent a request");
    assert_eq!(second["charge_micros"], 0);
    assert_eq!(second["searches"], 8);
    let footer = text_of(&second["provider_line"]);
    assert!(
        footer.starts_with("Searched with publik API · 8 searches · $0.00"),
        "{footer}"
    );
    // The cached results are compared as the fresh ones were.
    assert_eq!(labels(&second), labels(&first));
    assert_eq!(second["summary"], first["summary"]);
    assert_eq!(
        sources(&sentences(&second)[0])[0]["strength_permille"],
        1000
    );
}

// Design notes: the cache key is SHA-256 of the canonical `{"provider", "model": "search",
// "prompt": "search", "prompt_version": 1, "input": {"q", "count"}}`, kept in `ai_cache`.
#[tokio::test]
async fn s_a_search_is_cached_under_its_documented_key() {
    let mut entries = vec![found(&query(0), vec![copy_of(0)])];
    entries.extend(nothing_for(1..8));
    let d = desk(entries, false);
    d.run(&harbour(8)).await;

    let canonical = format!(
        "{{\"input\":{{\"count\":5,\"q\":\"\\\"{}\\\"\"}},\"model\":\"search\",\"prompt\":\"search\",\"prompt_version\":1,\"provider\":\"publik\"}}",
        phrase(0)
    );
    let key: String = Sha256::digest(canonical.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let db = d.client.db();
    assert_eq!(db.cache_len().expect("the cache"), 8);
    let row = db
        .cache_get(&key, 0)
        .expect("the cache")
        .expect("the first search is cached under its key");
    assert_eq!(row.provider, "publik");
    assert_eq!(row.model, "search");
    assert_eq!(row.prompt_id, "search");
    assert_eq!(row.prompt_version, 1);
    assert!(!row.response_json.contains(KEY));
}

// Design notes: with answers remembered for 0 days nothing is written to `ai_cache`.
#[tokio::test]
async fn s_with_zero_days_nothing_is_kept_on_disk() {
    let d = desk(nothing_for(0..8), false);
    d.client.set_remember_answers_days(0);
    d.run(&harbour(8)).await;
    assert_eq!(d.client.db().cache_len().expect("the cache"), 0);
}

// ---------------------------------------------------------------------------------------------
// Bullet 12: the own key comes first, and only it is retried.

#[test]
fn t12_a_saved_search_key_always_comes_first() {
    let publik = Some(SearchChoice::Publik);
    let own = Some(SearchChoice::OwnKey);
    // (choice, a search key is saved, a publik credential exists) → the route.
    for (choice, has_key, has_credential, route) in [
        (publik, true, true, SearchRoute::OwnKey),
        (publik, true, false, SearchRoute::OwnKey),
        (own, true, true, SearchRoute::OwnKey),
        (None, true, true, SearchRoute::OwnKey),
        (None, true, false, SearchRoute::OwnKey),
        (publik, false, true, SearchRoute::Publik),
        (publik, false, false, SearchRoute::NeedsConsent),
        (None, false, true, SearchRoute::NeedsConsent),
        (None, false, false, SearchRoute::NeedsConsent),
        (own, false, true, SearchRoute::NeedsConsent),
        (own, false, false, SearchRoute::NeedsConsent),
    ] {
        assert_eq!(
            api::resolve_search(choice, has_key, has_credential),
            route,
            "{choice:?}, key {has_key}, credential {has_credential}"
        );
    }
}

#[tokio::test]
async fn t12_a_brave_429_is_retried_twice_and_a_publik_429_never() {
    let q = query(0);

    // Brave: 429, 429, then the answer, after 0.5 s and 1 s.
    let mut entries = brave_reply(&q, 5, 429, json!({}));
    entries.extend(brave_reply(&q, 5, 429, json!({})));
    entries.extend(brave_reply(&q, 5, 200, brave_nothing()));
    let net = Arc::new(FakeTransport::scripted(entries));
    let sleeper = Arc::new(FakeSleeper::new());
    let provider = api::brave(net.clone(), BRAVE_KEY, sleeper.clone());
    api::search(provider.as_ref(), &q, 5)
        .await
        .expect("the third attempt answers");
    assert_eq!(net.requests_seen().len(), 3);
    assert_eq!(
        sleeper.sleeps(),
        [Duration::from_millis(500), Duration::from_secs(1)]
    );
    for req in net.requests_seen() {
        assert!(req.url.starts_with(BRAVE_URL), "{}", req.url);
        assert!(!req.url.ends_with("/search"), "{}", req.url);
    }

    // Brave: three 429s are the end of it.
    let net = Arc::new(FakeTransport::scripted(brave_reply(&q, 5, 429, json!({}))));
    let sleeper = Arc::new(FakeSleeper::new());
    let provider = api::brave(net.clone(), BRAVE_KEY, sleeper.clone());
    let e = api::search(provider.as_ref(), &q, 5)
        .await
        .expect_err("429 three times");
    assert_eq!(e, SearchError::Brave { code: 429 });
    assert_eq!(
        api::message_for(&e, true),
        "Brave Search answered 429. Try again later."
    );
    assert_eq!(net.requests_seen().len(), 3);
    assert_eq!(sleeper.sleeps().len(), 2);

    // publik API: one request, never another (invariant 9).
    let net = Arc::new(FakeTransport::scripted(vec![publik_fake(&q, "chat-429")]));
    let provider = api::publik(net.clone(), BASE, KEY);
    let e = api::search(provider.as_ref(), &q, 5)
        .await
        .expect_err("a 429");
    assert_eq!(
        e,
        SearchError::RateLimited(
            "This computer is sending requests too quickly. Wait a minute, then try again."
                .to_string()
        )
    );
    assert_eq!(net.requests_seen().len(), 1);
}

// Invariant 9, for every answer a retry could follow: publik API gets each search once.
#[tokio::test]
async fn t12_publik_searches_are_never_retried() {
    let q = query(0);
    for name in [
        "chat-500",
        "chat-503",
        "search-502",
        "search-504",
        "chat-429",
    ] {
        let net = Arc::new(FakeTransport::scripted(vec![publik_fake(&q, name)]));
        let provider = api::publik(net.clone(), BASE, KEY);
        api::search(provider.as_ref(), &q, 5).await.expect_err(name);
        assert_eq!(net.requests_seen().len(), 1, "{name}");
    }
    let timeout = FakeEntry::failing(&search_request(&q), TransportError::Timeout);
    let net = Arc::new(FakeTransport::scripted(vec![timeout]));
    let provider = api::publik(net.clone(), BASE, KEY);
    let e = api::search(provider.as_ref(), &q, 5)
        .await
        .expect_err("a timeout");
    assert_eq!(e, SearchError::Timeout);
    assert_eq!(api::message_for(&e, false), MSG_TIMEOUT);
    assert_eq!(net.requests_seen().len(), 1);
}

// ---------------------------------------------------------------------------------------------
// Bullet 13: no way to search yet.

// With only a local model chosen for chat, no search key and `providers.search` unset, the
// check has no route: the consent of Scope 10 comes first, and nothing is sent. The popup's
// half (the consent view, Cancel and its message) is in app/src/state/09-plagiarism.test.ts.
#[test]
fn t13_no_search_key_and_no_choice_needs_the_search_consent() {
    for has_credential in [false, true] {
        assert_eq!(
            api::resolve_search(None, false, has_credential),
            SearchRoute::NeedsConsent
        );
    }
    // Scope 9: what the check says once that consent is cancelled.
    assert_eq!(
        api::needs_search_provider(),
        "Plagiarism checks need publik API or a Brave Search API key (Settings → Providers)."
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 16: the search consent's strings. The popup's half (the consent view, the first-run
// card at $0.00) is in app/src/state/09-plagiarism.test.ts.

/// publik's disclosure (docs/modules/03-publik.md), which the shell passes in verbatim.
const DISCLOSURE: &str = "Requests go through publik's servers to a shared AI model account. publik does not train on them and keeps no request bodies beyond a 24-hour fingerprint that stops a request being charged twice. The AI provider's own abuse monitoring applies.";

#[test]
fn t16_the_search_consent_shows_its_strings_exactly() {
    let title = "Choose how Redpen searches the web";
    let data_path = "A plagiarism check sends up to eight short phrases from the text you selected, each at most twelve words, to a web search, and nothing else. It runs only when you press Plagiarism check.";

    // No publik credential yet: the disclosure, verbatim, and no cost line.
    let info = api::search_consent_info(false, DISCLOSURE);
    assert_eq!(info["title"], title);
    assert_eq!(info["data_path"], data_path);
    assert_eq!(info["disclosure"], DISCLOSURE);
    assert_eq!(info["cost_line"], Value::Null);

    // With a credential: the cost line instead.
    let info = api::search_consent_info(true, DISCLOSURE);
    assert_eq!(info["title"], title);
    assert_eq!(info["data_path"], data_path);
    assert_eq!(info["disclosure"], Value::Null);
    assert_eq!(
        info["cost_line"],
        "publik API charges one cent a search, at most $0.08 a check."
    );
    // Contract §9: money is in dollars.
    assert!(!info.to_string().to_lowercase().contains("credit"));
}

// Scope 7 and 11: the two fixed strings of the report view.
#[test]
fn s_the_tooltip_and_the_disclaimer_read_as_the_spec_says() {
    assert_eq!(
        api::button_tooltip(),
        "Up to 8 searches · up to $0.08 with publik API"
    );
    assert_eq!(
        api::disclaimer(),
        "Redpen compares your text with search result snippets and does not open the pages. A match means the words appear on the web, not that they were copied. Check a citation against the page before you use it."
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 15: the sent log, and the log file.

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl LogBuffer {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("the log is not poisoned")).into_owned()
    }
}

impl io::Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .expect("the log is not poisoned")
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn t15_the_sent_log_records_each_query_with_its_endpoint() {
    let mut entries = vec![found(&query(0), vec![copy_of(0)])];
    entries.extend(nothing_for(1..8));
    let d = desk(entries, false);
    d.client.set_sent_log(true);
    d.run(&harbour(8)).await;

    let mut rows = d.client.db().sent_log_list().expect("the sent log");
    rows.sort_by_key(|r| r.id);
    assert_eq!(rows.len(), 8);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.endpoint, "/search");
        assert_eq!(row.provider, "publik");
        assert_eq!(row.feature, "plagiarism");
        assert_eq!(row.sent_text.trim_matches('"'), phrase(i), "row {i}");
        assert!(!row.sent_text.contains(KEY));
    }
}

#[tokio::test]
async fn t15_with_the_sent_log_off_nothing_is_recorded() {
    let d = desk(nothing_for(0..8), false);
    d.run(&harbour(8)).await;
    assert!(d.client.db().sent_log_list().expect("the log").is_empty());
}

// Scope 13 and docs/ARCHITECTURE.md §8: the `tracing` output of a whole check, on either
// provider, holds no query text, no result URL, no URL with a query string and no key.
#[test]
fn t15_the_log_holds_no_query_result_url_or_key() {
    for own_key in [false, true] {
        let log = LogBuffer::default();
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        // The other tests of this file run the same code on other threads, with no subscriber.
        // While only one subscriber exists, `tracing` decides whether a log line is of interest
        // from the thread that meets it first, so such a thread would switch the line off for
        // this test too. A second subscriber kept alive makes it ask every one of them, and
        // the lines met before are asked about again.
        let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime");
            runtime.block_on(async {
                let entries = if own_key {
                    let page = json!({"web": {"results": [{
                        "url": "https://archive.example.org/harbour/0",
                        "title": "Harbour notes",
                        "description": phrase(0),
                        "meta_url": {"hostname": "archive.example.org"}
                    }]}});
                    let mut entries = brave_reply(&query(0), 5, 200, page);
                    for i in 1..8 {
                        entries.extend(brave_reply(&query(i), 5, 200, brave_nothing()));
                    }
                    entries
                } else {
                    let mut entries = vec![found(&query(0), vec![copy_of(0)])];
                    entries.extend(nothing_for(1..7));
                    entries.push(publik_fake(&query(7), "search-402"));
                    entries
                };
                let d = desk(entries, own_key);
                d.client.set_sent_log(true);
                d.run(&harbour(8)).await;
                assert_eq!(d.requests().len(), 8);
            });
        });

        let written = log.text();
        assert!(
            !written.trim().is_empty(),
            "the check wrote no log line, so this test proves nothing"
        );
        let first = phrase(0);
        for never in [
            first.as_str(),
            "near the old harbour",
            "painted bright",
            "lantern",
            "painted%20bright",
            "painted+bright",
            "archive.example.org",
            "Harbour notes",
            "fake-claim-token",
            "?q=",
            KEY,
            BRAVE_KEY,
        ] {
            assert!(
                !written.contains(never),
                "the log carries {never:?}:\n{written}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Bullet 17: usage.

#[tokio::test]
async fn t17_usage_counts_one_plagiarism_call_per_search_and_sums_the_charge() {
    let mut entries = vec![found(&query(0), vec![copy_of(0)])];
    entries.extend(nothing_for(1..8));
    let d = desk(entries, false);
    let text = harbour(8);
    d.run(&text).await;

    let db = d.client.db();
    let row = db
        .usage(TODAY, "publik", "plagiarism")
        .expect("usage")
        .expect("a row for today's plagiarism searches");
    assert_eq!(row.calls, 8);
    assert_eq!(row.charge_micros, 80000);
    assert_eq!(db.usage_rows().expect("usage").len(), 1);
    assert_eq!(
        redpen_core::provider::Feature::Plagiarism.as_str(),
        "plagiarism"
    );

    // A check answered from the cache searches nothing and is charged nothing.
    d.run(&text).await;
    let row = db
        .usage(TODAY, "publik", "plagiarism")
        .expect("usage")
        .expect("the same row");
    assert_eq!(row.calls, 8);
    assert_eq!(row.charge_micros, 80000);
}

#[tokio::test]
async fn t17_searches_with_the_own_key_are_counted_without_a_charge() {
    let mut entries = Vec::new();
    for i in 0..8 {
        entries.extend(brave_reply(&query(i), 5, 200, brave_nothing()));
    }
    let d = desk(entries, true);
    d.run(&harbour(8)).await;
    let row = d
        .client
        .db()
        .usage(TODAY, "own_key", "plagiarism")
        .expect("usage")
        .expect("a row for the own key's searches");
    assert_eq!(row.calls, 8);
    assert_eq!(row.charge_micros, 0);
}

// ---------------------------------------------------------------------------------------------
// Bullet 18, the core half: Cancel.

#[tokio::test]
async fn t18_cancel_after_three_keeps_three_results_and_sends_no_fourth() {
    let mut entries = vec![found(&query(0), vec![copy_of(0)])];
    entries.extend(nothing_for(1..8));
    let d = desk(entries, false);
    let report = api::run(&d.check, &harbour(8), Some(3))
        .await
        .expect("a cancelled check still reports");
    assert_eq!(d.queries(), [query(0), query(1), query(2)]);
    assert_eq!(report["searches"], 3);
    let searched: Vec<bool> = sentences(&report)
        .iter()
        .map(|s| s["searched"] == true)
        .collect();
    assert_eq!(
        searched,
        [true, true, true, false, false, false, false, false]
    );
    assert_eq!(sentences(&report)[0]["label"], "found");
    assert_eq!(report["charge_micros"], 30000);
}

// ---------------------------------------------------------------------------------------------
// Bullet 19: the redaction detector.

#[test]
fn t19_find_spans_covers_exactly_what_redact_replaces() {
    let path = cases("04-rewrite-engine").join("redaction.jsonl");
    let corpus = fs::read_to_string(&path).expect("module 04's redaction corpus");
    let mut checked = 0;
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let case: Value = serde_json::from_str(line).expect("a corpus line is JSON");
        let id = text_of(&case["id"]);
        let text = text_of(&case["text"]);
        let entities = case["entities"].as_array().expect("entities");
        let spans = api::find_spans(text);

        // In text order and apart from one another.
        for pair in spans.windows(2) {
            assert!(pair[0].end <= pair[1].start, "{id}: {spans:?}");
        }
        // Putting each span's marker in its place gives the corpus's redacted text.
        let mut rebuilt = String::new();
        let mut at = 0;
        for span in &spans {
            let value = &text[span.clone()];
            let marker = entities
                .iter()
                .find(|e| e["value"] == value)
                .map(|e| text_of(&e["marker"]))
                .unwrap_or_else(|| panic!("{id}: {value:?} is not one of the corpus's entities"));
            rebuilt.push_str(&text[at..span.start]);
            rebuilt.push_str(marker);
            at = span.end;
        }
        rebuilt.push_str(&text[at..]);
        assert_eq!(rebuilt, text_of(&case["redacted"]), "{id}");

        // And `redact()` itself agrees, so the two can never part.
        let (redacted, found) = redpen_core::redact::redact(text).expect("no marker collision");
        assert_eq!(redacted, rebuilt, "{id}");
        let mut values: Vec<&str> = spans.iter().map(|s| &text[s.clone()]).collect();
        values.dedup();
        for entity in &found {
            assert!(values.contains(&entity.value.as_str()), "{id}: {entity:?}");
        }
        checked += 1;
    }
    assert!(checked >= 19, "only {checked} corpus lines were read");
    assert!(api::find_spans("Nothing private here.").is_empty());
}

// ---------------------------------------------------------------------------------------------
// Bullet 20: nothing to check, and a refused key.

#[tokio::test]
async fn t20_a_selection_with_no_searchable_sentence_sends_nothing() {
    // Four short sentences (20 words), two quoted (20) and one with a number in every window (15).
    let text = format!(
        "The harbour was quiet today. Nobody walked along the pier. A gull watched the nets. \
         Rain came in at dusk. {QUOTED} {} {WITH_NUMBER}",
        QUOTED.replace("Remember", "Consider")
    );
    let plan = api::plan(&text).expect("55 words");
    assert_eq!(
        states(&plan),
        [
            "too_short",
            "too_short",
            "too_short",
            "too_short",
            "quoted",
            "quoted",
            "private_details"
        ]
    );
    assert_eq!(plan["not_searched"], 0);

    for own_key in [false, true] {
        let d = desk(Vec::new(), own_key);
        let report = d.run(&text).await;
        assert_eq!(report["summary"], MSG_NONE);
        assert_eq!(
            lines(&report),
            [
                "4 sentences too short to check (fewer than 8 words)",
                "2 sentences quoted, not checked",
                "1 sentence not checked: contains private details",
            ]
        );
        assert_eq!(report["searches"], 0);
        assert_eq!(report["stop"], Value::Null);
        assert!(d.requests().is_empty(), "{:?}", d.requests());
        assert!(d.client.db().usage_rows().expect("usage").is_empty());
        assert!(!report.to_string().contains("123456789"));
    }
}

#[tokio::test]
async fn t20_a_brave_401_stops_with_its_message_after_one_request() {
    for status in [401, 403] {
        let mut entries = brave_reply(&query(0), 5, status, json!({"type": "ErrorResponse"}));
        for i in 1..8 {
            entries.extend(brave_reply(&query(i), 5, 200, brave_nothing()));
        }
        let d = desk(entries, true);
        let report = d.run(&harbour(8)).await;
        assert_eq!(d.requests().len(), 1, "{status}");
        assert!(d.sleeper.sleeps().is_empty(), "{status}");
        assert_eq!(report["stop"]["message"], MSG_BRAVE_KEY);
        assert_eq!(report["stop"]["link"], Value::Null);
        assert_eq!(report["stopped_after"], 0);
        assert!(
            text_of(&report["summary"]).starts_with("Stopped after 0 of 8 searches"),
            "{}",
            report["summary"]
        );
        assert!(!report.to_string().contains(BRAVE_KEY));
    }
}

// ---------------------------------------------------------------------------------------------
// Scope 12: the other errors, each on the first search of eight.

/// The report of a check whose first search fails with this entry, and the requests it made.
async fn stopped_at_once(first: Vec<FakeEntry>, own_key: bool) -> (Value, usize, usize) {
    let mut entries = first;
    if own_key {
        for i in 1..8 {
            entries.extend(brave_reply(&query(i), 5, 200, brave_nothing()));
        }
    } else {
        entries.extend(nothing_for(1..8));
    }
    let d = desk(entries, own_key);
    let report = d.run(&harbour(8)).await;
    assert_eq!(report["stopped_after"], 0, "{report}");
    assert_eq!(report["searches"], 0);
    assert!(
        text_of(&report["summary"]).starts_with("Stopped after 0 of 8 searches"),
        "{}",
        report["summary"]
    );
    for s in sentences(&report) {
        assert_eq!(s["label"], Value::Null);
        assert!(sources(s).is_empty());
    }
    // A stopped check caches nothing and can be run again.
    assert_eq!(d.client.db().cache_len().expect("the cache"), 0);
    (report, d.requests().len(), d.sleeper.sleeps().len())
}

#[tokio::test]
async fn e_publik_401_and_a_revoked_install_stop_with_reconnect() {
    for name in ["chat-401-invalid-api-key", "chat-403-install-revoked"] {
        let (report, requests, _) =
            stopped_at_once(vec![publik_fake(&query(0), name)], false).await;
        assert_eq!(requests, 1, "{name}");
        assert_eq!(report["stop"]["message"], MSG_DISCONNECTED, "{name}");
        assert_eq!(report["stop"]["action"], "reconnect", "{name}");
        assert_eq!(report["stop"]["link"], Value::Null);
    }
}

#[tokio::test]
async fn e_publik_429_503_and_other_codes_stop_with_their_messages() {
    for (name, message) in [
        (
            "chat-429",
            "This computer is sending requests too quickly. Wait a minute, then try again.",
        ),
        ("chat-503", MSG_BUSY),
        ("chat-400", "publik API 400: messages must not be empty"),
    ] {
        let (report, requests, sleeps) =
            stopped_at_once(vec![publik_fake(&query(0), name)], false).await;
        assert_eq!(requests, 1, "{name}");
        assert_eq!(sleeps, 0, "{name}");
        assert_eq!(report["stop"]["message"], message, "{name}");
        assert_eq!(report["stop"]["link"], Value::Null);
        assert_ne!(report["stop"]["action"], "reconnect");
    }
}

#[tokio::test]
async fn e_publik_timeout_and_no_connection_stop_with_their_messages() {
    for (error, message) in [
        (TransportError::Timeout, MSG_TIMEOUT),
        (TransportError::Offline, MSG_OFFLINE),
    ] {
        let first = FakeEntry::failing(&search_request(&query(0)), error);
        let (report, requests, sleeps) = stopped_at_once(vec![first], false).await;
        assert_eq!(requests, 1, "{message}");
        assert_eq!(sleeps, 0);
        assert_eq!(report["stop"]["message"], message);
        assert_eq!(report["stop"]["link"], Value::Null);
    }
}

#[tokio::test]
async fn e_brave_errors_stop_after_their_retries() {
    // 429 and 5xx: three attempts, then "answered <code>".
    for status in [429, 500, 503] {
        let first = brave_reply(&query(0), 5, status, json!({}));
        let (report, requests, sleeps) = stopped_at_once(first, true).await;
        assert_eq!(requests, 3, "{status}");
        assert_eq!(sleeps, 2, "{status}");
        assert_eq!(
            report["stop"]["message"],
            format!("Brave Search answered {status}. Try again later.")
        );
    }
    // Another 4xx is not retried.
    for status in [400, 404, 422] {
        let first = brave_reply(&query(0), 5, status, json!({}));
        let (report, requests, sleeps) = stopped_at_once(first, true).await;
        assert_eq!(requests, 1, "{status}");
        assert_eq!(sleeps, 0, "{status}");
        assert_eq!(
            report["stop"]["message"],
            format!("Brave Search answered {status}. Try again later.")
        );
    }
    // A timeout is retried twice and then named as Brave's.
    let first = brave_failing(&query(0), TransportError::Timeout);
    let (report, requests, sleeps) = stopped_at_once(first, true).await;
    assert_eq!(requests, 3);
    assert_eq!(sleeps, 2);
    assert_eq!(report["stop"]["message"], MSG_BRAVE_TIMEOUT);
    // No connection.
    let first = brave_failing(&query(0), TransportError::Offline);
    let (report, _, _) = stopped_at_once(first, true).await;
    assert_eq!(report["stop"]["message"], MSG_OFFLINE);
}

// The Design notes' two new variants and the message a timeout takes on each provider.
#[test]
fn e_the_search_errors_have_their_messages() {
    assert_eq!(SearchError::KeyRefused.to_string(), MSG_BRAVE_KEY);
    assert_eq!(
        SearchError::Brave { code: 503 }.to_string(),
        "Brave Search answered 503. Try again later."
    );
    assert_eq!(
        api::message_for(&SearchError::Timeout, true),
        MSG_BRAVE_TIMEOUT
    );
    assert_eq!(api::message_for(&SearchError::Timeout, false), MSG_TIMEOUT);
    assert_eq!(api::message_for(&SearchError::Offline, true), MSG_OFFLINE);
    assert_eq!(api::message_for(&SearchError::Offline, false), MSG_OFFLINE);
    assert_eq!(
        api::message_for(&SearchError::KeyRefused, true),
        MSG_BRAVE_KEY
    );
    // The existing variants keep their messages.
    assert_eq!(SearchError::ProviderFailed.to_string(), MSG_PROVIDER_FAILED);
    assert_eq!(SearchError::Disconnected.to_string(), MSG_DISCONNECTED);
    assert_eq!(SearchError::Busy.to_string(), MSG_BUSY);
    assert_eq!(SearchError::Timeout.to_string(), MSG_TIMEOUT);
}

// Invariant 11: a search the transport has no entry for fails; it is never answered from
// anywhere else.
#[tokio::test]
async fn e_an_unrecorded_search_fails() {
    let q = query(0);
    let net = Arc::new(FakeTransport::scripted(Vec::new()));
    let provider = api::publik(net.clone(), BASE, KEY);
    let e = api::search(provider.as_ref(), &q, 5)
        .await
        .expect_err("no entry");
    assert!(matches!(e, SearchError::Other { code: 0, .. }), "{e:?}");
    assert!(e.to_string().contains("Unrecorded request"), "{e}");
    assert_eq!(net.requests_seen().len(), 1);
    // The body written for the missing entry is removed again.
    let hash = redpen_core::net::request_hash(&search_request(&q));
    let _ = fs::remove_file(redpen_core::net::fake::unrecorded_path(&hash));
}
