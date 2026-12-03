//! Module 10 tests in the app crate (docs/modules/10-packaging-and-release.md, Acceptance
//! tests): the update check, starting with the system, and the About list. A test named `tNN_…`
//! covers acceptance test NN, and `e_…` an error path or a Design note the list leaves
//! implicit. The release check, the versions, the listing, the hosts and the workflows are in
//! crates/redpen-cli/tests/10_release_checks.rs.
//!
//! Expected values come from the spec (the tray label, the two headers, the 24 hours, the rules
//! for `tag_name` and `html_url`, the row rule of `parse_third_party`), Semantic Versioning 2.0.0
//! for which version is greater, and the hand-written fixtures in
//! tests/cases/10-packaging-and-release/ (REFERENCE.md there). Nothing is taken from Redpen's
//! own output.
//!
//! Transport: `Script` answers from its queue, in order, and keeps every request; a request with
//! no answer left fails as unrecorded, so a second request or a retry shows. No test reaches
//! the network.
//!
//! The spec names `updates.rs`'s functions, the `Autostart` trait with `apply`, and
//! `parse_third_party`. It names the command `about_info` without saying where it lives; that
//! one call is in `mod api`, so a different path changes one line there and no expected value.

use std::collections::VecDeque;
use std::fs;
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use redpen_app::autostart::{Autostart, apply};
use redpen_app::updates::{
    UPDATE_INTERVAL, UpdateInfo, check_for_update, latest_release_url, tray_label,
};
use redpen_core::about::parse_third_party;
use redpen_core::net::{Body, HttpRequest, HttpResponse, HttpTransport, Method, TransportError};
use semver::Version;
use serde_json::{Value, json};

mod api {
    use serde_json::Value;

    /// What the command `about_info` answers, as the interface receives it.
    pub fn about_info() -> Value {
        serde_json::to_value(redpen_app::commands::about::about_info())
            .expect("about_info serialises")
    }
}

// ---------------------------------------------------------------------------------------------
// Helpers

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

fn fixture(name: &str) -> String {
    let path = repo_root()
        .join("tests")
        .join("cases")
        .join("10-packaging-and-release")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime starts")
        .block_on(future)
}

/// A transport that answers from a queue and keeps every request it saw.
#[derive(Default)]
struct Script {
    answers: Mutex<VecDeque<Result<HttpResponse, TransportError>>>,
    seen: Mutex<Vec<HttpRequest>>,
}

impl Script {
    fn answering(answer: Result<HttpResponse, TransportError>) -> Self {
        let script = Script::default();
        script.answers.lock().unwrap().push_back(answer);
        script
    }

    /// One answer with this status and body.
    fn with(status: u16, body: &str) -> Self {
        Script::answering(Ok(HttpResponse {
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            body: body.as_bytes().to_vec(),
        }))
    }

    fn requests(&self) -> Vec<HttpRequest> {
        self.seen.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl HttpTransport for Script {
    async fn send(&self, req: HttpRequest) -> Result<HttpResponse, TransportError> {
        let path = req.url.clone();
        self.seen.lock().unwrap().push(req);
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(TransportError::Unrecorded {
                hash: "no-answer-left".into(),
                path,
            }))
    }
}

/// GitHub's answer for a release with this tag and page address.
fn release(tag: &str, html_url: &str) -> String {
    json!({"tag_name": tag, "html_url": html_url, "draft": false, "prerelease": false}).to_string()
}

/// The release page of the invented repository `example/redpen` for this tag.
fn page(tag: &str) -> String {
    format!("https://github.com/example/redpen/releases/tag/{tag}")
}

fn v(text: &str) -> Version {
    Version::parse(text).expect("a version")
}

/// The update check as the app runs it in a release build with the setting on.
fn check(script: &Script, current: &str) -> Option<UpdateInfo> {
    block_on(check_for_update(script, &v(current), true, false))
}

/// Log lines written while `f` runs, at every level.
fn logged<T>(f: impl FnOnce() -> T) -> (T, String) {
    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);
    impl io::Write for Sink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let sink = Sink::default();
    let writer = sink.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    // While only one subscriber exists, `tracing` decides whether a log line is of interest from
    // the thread that meets it first, so a test running beside this one, with no subscriber,
    // could switch a line off. A second subscriber kept alive makes it ask every one.
    let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    let result = tracing::subscriber::with_default(subscriber, || {
        tracing::callsite::rebuild_interest_cache();
        f()
    });
    let text = String::from_utf8_lossy(&sink.0.lock().unwrap()).into_owned();
    (result, text)
}

/// A failed check says so in one log line that holds the kind only: none of `secrets` (parts of
/// the answer or the address) is in it.
fn assert_one_quiet_line(log: &str, secrets: &[&str], what: &str) {
    let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1, "{what}: one log line, got:\n{log}");
    for secret in secrets {
        assert!(
            !log.contains(secret),
            "{what}: the log line holds {secret:?}:\n{log}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Acceptance 1: which answers offer an update

#[test]
fn t01_a_newer_release_is_offered_with_its_page() {
    // The hand-written answer in GitHub's shape: tag v0.5.0 of the invented example/redpen.
    let script = Script::with(200, &fixture("releases-latest.fake.json"));
    let info = check(&script, "0.4.0").expect("0.5.0 is newer than 0.4.0");
    assert_eq!(info.version, Version::new(0, 5, 0));
    assert_eq!(
        info.url,
        "https://github.com/example/redpen/releases/tag/v0.5.0"
    );
    assert_eq!(script.requests().len(), 1, "one request, nothing else");
}

#[test]
fn t01_the_spec_answer_gives_0_5_0() {
    let body = r#"{"tag_name": "v0.5.0", "html_url": "https://github.com/example/redpen/releases/tag/v0.5.0"}"#;
    let info = check(&Script::with(200, body), "0.4.0").expect("an update");
    assert_eq!(info.version.to_string(), "0.5.0");
}

#[test]
fn t01_only_a_greater_version_without_a_pre_release_part_is_offered() {
    // (current, tag_name, the version offered). Semantic Versioning 2.0.0 §11: major, minor and
    // patch compare as numbers; §9: a hyphen part makes a pre-release, which is never offered.
    let cases: [(&str, &str, Option<&str>); 10] = [
        ("0.4.0", "v0.5.0", Some("0.5.0")),
        ("0.4.0", "0.5.0", Some("0.5.0")), // with or without a leading v
        ("0.4.0", "v0.4.1", Some("0.4.1")),
        ("0.4.0", "v1.0.0", Some("1.0.0")),
        ("0.9.0", "v0.10.0", Some("0.10.0")), // numbers, not text
        ("0.4.0", "v0.4.0", None),            // the same version
        ("0.4.0", "v0.3.9", None),            // an older one
        ("0.10.0", "v0.9.0", None),
        ("0.4.0", "v0.4.0-beta.1", None),
        ("0.4.0", "v0.5.0-beta.1", None), // newer, but a pre-release
    ];
    for (current, tag, expected) in cases {
        let script = Script::with(200, &release(tag, &page(tag)));
        let got = check(&script, current);
        assert_eq!(
            got.as_ref().map(|i| i.version.to_string()),
            expected.map(str::to_string),
            "current {current}, tag_name {tag}"
        );
        if let Some(info) = got {
            assert_eq!(info.url, page(tag), "current {current}, tag_name {tag}");
        }
        assert_eq!(script.requests().len(), 1, "tag_name {tag}: one request");
    }
}

#[test]
fn t01_a_malformed_body_is_none_and_nothing_is_shown() {
    let good_url = page("v0.5.0");
    let bodies: Vec<String> = vec![
        String::new(),
        "not json at all MARKER-7Q".into(),
        "<html><body>MARKER-7Q</body></html>".into(),
        "[]".into(),
        "{}".into(),
        "null".into(),
        json!({"html_url": good_url}).to_string(), // no tag_name
        json!({"tag_name": "v0.5.0"}).to_string(), // no html_url
        json!({"tag_name": 5, "html_url": good_url}).to_string(),
        json!({"tag_name": "latest", "html_url": good_url}).to_string(),
        json!({"tag_name": "v0.5", "html_url": good_url}).to_string(),
        json!({"tag_name": "", "html_url": good_url}).to_string(),
        json!({"tag_name": "v0.5.0", "html_url": 7}).to_string(),
        r#"{"tag_name": "v0.5.0", "html_url": "https://github.com/example/redpen/rel"#.into(),
    ];
    for body in &bodies {
        let script = Script::with(200, body);
        let (got, log) = logged(|| check(&script, "0.4.0"));
        assert!(got.is_none(), "body {body:?} offered {got:?}");
        assert_eq!(script.requests().len(), 1, "body {body:?}: no second try");
        assert_one_quiet_line(&log, &["MARKER-7Q", "://", "releases"], body);
    }
}

#[test]
fn e_another_status_is_none_and_silent() {
    // A complete answer for a newer version, so only the status can be the reason.
    let body = release("v0.5.0", &page("v0.5.0"));
    for status in [204, 301, 304, 403, 404, 429, 500, 503] {
        let script = Script::with(status, &body);
        let (got, log) = logged(|| check(&script, "0.4.0"));
        assert!(got.is_none(), "status {status} offered {got:?}");
        assert_eq!(script.requests().len(), 1, "status {status}: no retry");
        assert_one_quiet_line(
            &log,
            &["://", "example/redpen"],
            &format!("status {status}"),
        );
    }
}

#[test]
fn e_no_connection_is_none_and_silent() {
    let failures = [
        TransportError::Offline,
        TransportError::Timeout,
        TransportError::Tls("handshake MARKER-7Q".into()),
    ];
    for failure in failures {
        let script = Script::answering(Err(failure.clone()));
        let (got, log) = logged(|| check(&script, "0.4.0"));
        assert!(got.is_none(), "{failure:?} offered {got:?}");
        assert_eq!(script.requests().len(), 1, "{failure:?}: no retry");
        assert_one_quiet_line(&log, &["MARKER-7Q", "://"], &format!("{failure:?}"));
    }
}

#[test]
fn e_a_page_that_is_not_https_on_github_is_refused() {
    // `url` is opened in the browser, so it is accepted only as an https address on github.com.
    let refused = [
        "http://github.com/example/redpen/releases/tag/v0.5.0",
        "https://github.com.evil.example/example/redpen/releases/tag/v0.5.0",
        "https://evil.example/github.com/example/redpen/releases/tag/v0.5.0",
        "https://github.com@evil.example/example/redpen/releases/tag/v0.5.0",
        "https://api.github.com/repos/example/redpen/releases/1",
        "https://notgithub.com/example/redpen/releases/tag/v0.5.0",
        "ftp://github.com/example/redpen/releases/tag/v0.5.0",
        "file:///github.com/redpen",
        "javascript:alert(1)",
        "github.com/example/redpen/releases/tag/v0.5.0",
        "",
    ];
    for url in refused {
        let script = Script::with(200, &release("v0.5.0", url));
        let got = check(&script, "0.4.0");
        assert!(got.is_none(), "html_url {url:?} was offered: {got:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Acceptance 2: no request when switched off or in a development build

#[test]
fn t02_no_request_when_disabled_or_in_a_development_build() {
    // (enabled, dev_build): only (true, false) may send. The transport holds a newer release, so
    // a `None` here is not the answer's doing.
    for (enabled, dev_build) in [(false, false), (true, true), (false, true)] {
        let script = Script::with(200, &release("v0.5.0", &page("v0.5.0")));
        let got = block_on(check_for_update(&script, &v("0.4.0"), enabled, dev_build));
        assert!(
            got.is_none(),
            "enabled {enabled}, dev_build {dev_build}: offered {got:?}"
        );
        assert!(
            script.requests().is_empty(),
            "enabled {enabled}, dev_build {dev_build}: a request was made"
        );
    }
    // The same transport with both in favour does send, so the three cases above mean something.
    let script = Script::with(200, &release("v0.5.0", &page("v0.5.0")));
    assert!(block_on(check_for_update(&script, &v("0.4.0"), true, false)).is_some());
    assert_eq!(script.requests().len(), 1);
}

// ---------------------------------------------------------------------------------------------
// Acceptance 3: what the request carries

#[test]
fn t03_the_request_is_a_get_with_exactly_two_headers() {
    let script = Script::with(200, &release("v0.5.0", &page("v0.5.0")));
    check(&script, "0.4.0");
    let requests = script.requests();
    assert_eq!(requests.len(), 1);
    let req = &requests[0];

    assert_eq!(req.method, Method::Get);
    assert_eq!(req.body, Body::Empty, "no body");

    let mut headers: Vec<(String, String)> = req
        .headers
        .iter()
        .map(|(name, value)| (name.to_ascii_lowercase(), value.expose().to_string()))
        .collect();
    headers.sort();
    assert_eq!(
        headers,
        vec![
            (
                "accept".to_string(),
                "application/vnd.github+json".to_string()
            ),
            ("user-agent".to_string(), "Redpen/0.4.0".to_string()),
        ],
        "exactly User-Agent and Accept: no cookie, no authorisation, nothing else"
    );

    assert!(!req.url.contains('?'), "no query string: {}", req.url);
    assert!(!req.url.contains('#'), "no fragment: {}", req.url);
    assert!(!req.url.contains('@'), "no user information: {}", req.url);
}

#[test]
fn t03_the_user_agent_carries_the_running_version_and_nothing_else() {
    let script = Script::with(200, &release("v9.9.9", &page("v9.9.9")));
    check(&script, "1.2.3");
    let requests = script.requests();
    let agent: Vec<&str> = requests[0]
        .headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
        .map(|(_, value)| value.expose())
        .collect();
    assert_eq!(agent, ["Redpen/1.2.3"]);
}

#[test]
fn t03_the_request_goes_to_the_latest_release_of_this_repository() {
    // The crate's `repository` field is "https://github.com/<owner>/<name>"; the address asked
    // is "https://api.github.com/repos/<owner>/<name>/releases/latest".
    let repository = env!("CARGO_PKG_REPOSITORY");
    let owner_and_name = repository
        .strip_prefix("https://github.com/")
        .expect("the repository is on github.com")
        .trim_end_matches('/');
    let expected = format!("https://api.github.com/repos/{owner_and_name}/releases/latest");

    let script = Script::with(200, &release("v0.5.0", &page("v0.5.0")));
    check(&script, "0.4.0");
    assert_eq!(script.requests()[0].url, expected);
}

#[test]
fn e_latest_release_url_is_built_from_the_repository_address() {
    assert_eq!(
        latest_release_url("https://github.com/example/redpen").as_deref(),
        Some("https://api.github.com/repos/example/redpen/releases/latest")
    );
    // An address that is not a GitHub repository gives no address to ask, so no request.
    for other in [
        "",
        "redpen",
        "https://gitlab.example/example/redpen",
        "https://github.com.evil.example/example/redpen",
        "https://github.com/",
    ] {
        assert_eq!(latest_release_url(other), None, "{other:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// The tray item and the interval (Scope and Interfaces)

#[test]
fn e_the_tray_label_names_the_version() {
    assert_eq!(tray_label(&v("0.5.0")), "Redpen 0.5.0 is available");
    assert_eq!(tray_label(&v("1.12.3")), "Redpen 1.12.3 is available");
}

#[test]
fn e_the_check_repeats_every_24_hours() {
    assert_eq!(UPDATE_INTERVAL, Duration::from_secs(86_400));
}

// ---------------------------------------------------------------------------------------------
// Acceptance 4: starting with the system

/// The plugin's stand-in: it remembers its state and counts each call.
#[derive(Default)]
struct FakeAutostart {
    enabled: Mutex<bool>,
    enables: Mutex<u32>,
    disables: Mutex<u32>,
    /// What `enable` and `disable` answer when the system refuses.
    refusal: Option<String>,
}

impl FakeAutostart {
    fn starting(enabled: bool) -> Self {
        FakeAutostart {
            enabled: Mutex::new(enabled),
            ..FakeAutostart::default()
        }
    }

    fn refusing(enabled: bool, message: &str) -> Self {
        FakeAutostart {
            enabled: Mutex::new(enabled),
            refusal: Some(message.to_string()),
            ..FakeAutostart::default()
        }
    }

    /// (calls of `enable`, calls of `disable`).
    fn calls(&self) -> (u32, u32) {
        (
            *self.enables.lock().unwrap(),
            *self.disables.lock().unwrap(),
        )
    }
}

impl Autostart for FakeAutostart {
    fn enable(&self) -> Result<(), String> {
        *self.enables.lock().unwrap() += 1;
        if let Some(message) = &self.refusal {
            return Err(message.clone());
        }
        *self.enabled.lock().unwrap() = true;
        Ok(())
    }

    fn disable(&self) -> Result<(), String> {
        *self.disables.lock().unwrap() += 1;
        if let Some(message) = &self.refusal {
            return Err(message.clone());
        }
        *self.enabled.lock().unwrap() = false;
        Ok(())
    }

    fn is_enabled(&self) -> bool {
        *self.enabled.lock().unwrap()
    }
}

#[test]
fn t04_the_toggle_calls_enable_and_disable_once_each() {
    let plugin = FakeAutostart::starting(false);

    assert_eq!(apply(&plugin, true), Ok(()));
    assert_eq!(plugin.calls(), (1, 0), "switched on: enable once");
    assert!(plugin.is_enabled());

    assert_eq!(apply(&plugin, false), Ok(()));
    assert_eq!(plugin.calls(), (1, 1), "switched off: disable once");
    assert!(!plugin.is_enabled());
}

#[test]
fn t04_nothing_is_called_when_the_state_is_already_as_asked() {
    let off = FakeAutostart::starting(false);
    assert_eq!(apply(&off, false), Ok(()));
    assert_eq!(off.calls(), (0, 0), "already off");

    let on = FakeAutostart::starting(true);
    assert_eq!(apply(&on, true), Ok(()));
    assert_eq!(on.calls(), (0, 0), "already on");

    // Asked twice, done once.
    let plugin = FakeAutostart::starting(false);
    assert_eq!(apply(&plugin, true), Ok(()));
    assert_eq!(apply(&plugin, true), Ok(()));
    assert_eq!(plugin.calls(), (1, 0));
}

#[test]
fn e_a_refusal_by_the_system_comes_back_as_its_message() {
    let plugin = FakeAutostart::refusing(false, "the system refused");
    assert_eq!(apply(&plugin, true), Err("the system refused".to_string()));
    assert_eq!(plugin.calls(), (1, 0), "tried once, not again");

    let plugin = FakeAutostart::refusing(true, "the system refused");
    assert_eq!(apply(&plugin, false), Err("the system refused".to_string()));
    assert_eq!(plugin.calls(), (0, 1), "tried once, not again");
}

// ---------------------------------------------------------------------------------------------
// Acceptance 10: the About list

/// The rows `parse_third_party` reads, as the About list carries them.
fn rows_of(markdown: &str) -> Vec<Value> {
    parse_third_party(markdown)
        .into_iter()
        .map(|row| {
            json!({
                "name": row.name,
                "licence": row.licence,
                "used_for": row.used_for,
                "section": row.section,
            })
        })
        .collect()
}

#[test]
fn t10_the_parser_reads_the_rows_of_the_fixture() {
    // third-party.md has three tables and a heading without one; the four rows were written by
    // hand from the spec's rule (tests/cases/10-packaging-and-release/REFERENCE.md).
    let expected: Vec<Value> =
        serde_json::from_str(&fixture("third-party.expected.json")).expect("the fixture is JSON");
    assert_eq!(rows_of(&fixture("third-party.md")), expected);
}

#[test]
fn t10_the_parser_reads_windows_line_endings_alike() {
    let unix = fixture("third-party.md").replace("\r\n", "\n");
    let windows = unix.replace('\n', "\r\n");
    assert_eq!(rows_of(&windows), rows_of(&unix));
}

#[test]
fn t10_a_file_without_tables_has_no_rows() {
    assert!(rows_of("").is_empty());
    assert!(rows_of("# Title\n\n## Datasets\n\nNone yet.\n").is_empty());
}

#[test]
fn t10_the_about_list_equals_the_rows_of_third_party_md() {
    let markdown =
        fs::read_to_string(repo_root().join("THIRD_PARTY.md")).expect("THIRD_PARTY.md is read");
    let rows = rows_of(&markdown);

    // Counted without the parser: every table line, less a header and a rule line for each table
    // (a table starts at a `|` line that does not follow another).
    let mut table_lines = 0;
    let mut tables = 0;
    let mut in_table = false;
    for line in markdown.lines() {
        let is_table = line.trim_start().starts_with('|');
        if is_table {
            table_lines += 1;
            if !in_table {
                tables += 1;
            }
        }
        in_table = is_table;
    }
    assert!(tables >= 3, "THIRD_PARTY.md has its tables");
    assert_eq!(rows.len(), table_lines - 2 * tables, "one entry a row");

    // Two rows read by eye from the file: its first, and one of a four-column table.
    assert_eq!(
        rows[0],
        json!({
            "name": "tauri",
            "licence": "Apache-2.0 OR MIT",
            "used_for": "The desktop shell: tray, windows, commands",
            "section": "Rust crates (crates.io)",
        })
    );
    assert!(
        rows.contains(&json!({
            "name": "Harper's curated English dictionary",
            "licence": "Apache-2.0",
            "used_for": "Spelling",
            "section": "Models",
        })),
        "the Models table's rows are read with its Licence column and its last cell"
    );

    let about = api::about_info();
    assert_eq!(about["third_party"], Value::Array(rows));
}

#[test]
fn t10_about_carries_the_version_and_the_licence() {
    let about = api::about_info();
    assert_eq!(about["version"], json!(env!("CARGO_PKG_VERSION")));
    assert_eq!(about["licence"], json!("MIT OR Apache-2.0"));
    let mut keys: Vec<&str> = about
        .as_object()
        .expect("about_info is an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["licence", "third_party", "version"]);
}
