//! Module 08 tests in the core (docs/modules/08-dictionary-styles-and-languages.md, Acceptance
//! tests): the personal dictionary and Harper, the dictionary file, import and export, the style
//! presets, and the language of the captured text. A test named `tNN_…` covers bullet NN (bullet
//! 8 is the reducer's, in app/src/08-dictionary.test.ts; its core half, the session's rewrite with
//! a style, is here as `s_…`), `e_…` an error path the Scope introduces, and `s_…` a Scope rule
//! the numbered list leaves implicit.
//!
//! Expected values come from the spec and its Design notes, docs/ARCHITECTURE.md §4 (the file),
//! docs/PUBLIK-INTEGRATION.md §6 (the `{style}` and `{dialect_name}` values), and the reference
//! runs recorded in tests/cases/08-dictionary-styles-and-languages/REFERENCE.md: Harper's own
//! command-line linter with a user dictionary, and `whatlang` on the texts below. Every golden
//! case of that folder is also checked here, against the core. Nothing here is taken from
//! Redpen's own output.
//!
//! The spec names the types and functions; where it leaves a module path or a signature open,
//! the call goes through `mod api`, so a different one changes a line there and no expected
//! value. No test reaches the network: a request that is not scripted fails as unrecorded.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use redpen_core::check::{CheckOptions, Checker, Dialect};
use redpen_core::clock::{FakeClock, FakeSleeper};
use redpen_core::net::{
    Body, FakeEntry, FakeTransport, HttpRequest, HttpResponse, HttpTransport, TransportError,
    canonical_json, request_hash, request_path,
};
use redpen_core::platform::{FakeCapture, Foreground, Point, Rect, WindowRef};
use redpen_core::provider::tier::TierContext;
use redpen_core::provider::{
    AiClient, ChatCall, FixedResolver, NoopStatusSink, ProviderKind, ResolvedProvider, SecretString,
};
use redpen_core::rewrite::{Action, RewriteRequest, Style, Warning};
use redpen_core::store::settings::ChatChoice;
use redpen_core::store::{Db, Settings, local_day};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use api::{DictError, Dictionary};

// ---------------------------------------------------------------------------------------------
// The names of this module's interfaces, by the paths the spec's Files section gives them.

mod api {
    use std::sync::Arc;

    use redpen_core::check::Dialect;
    use redpen_core::clock::{Clock, Sleeper};
    use redpen_core::platform::Capture;
    use redpen_core::provider::{AiClient, ProviderResolver};
    use redpen_core::rewrite::{Action, Style};
    use redpen_core::store::Settings;
    use serde::Serialize;
    use serde_json::Value;

    pub use redpen_core::flow::session::Sessions;
    pub use redpen_core::lang::{ENGLISH_ONLY, detect};
    pub use redpen_core::rewrite::{build_request, request_body, rewrite, style_line};
    pub use redpen_core::store::dictionary::{DictError, Dictionary};

    fn json<T: Serialize>(value: &T) -> Value {
        serde_json::to_value(value).expect("a result serialises")
    }

    /// `dialect_name_for` of the spec's Interfaces: the `{dialect_name}` value.
    pub fn dialect_name_for(d: Dialect, language: Option<&str>) -> String {
        redpen_core::rewrite::actions::dialect_name_for(d, language)
    }

    /// A dictionary error as the interface receives it: `{kind, message}`.
    pub fn error_json(e: &DictError) -> Value {
        json(e)
    }

    pub fn sessions(
        capture: Arc<dyn Capture>,
        client: Arc<AiClient>,
        resolver: Arc<dyn ProviderResolver>,
        clock: Arc<dyn Clock>,
        sleeper: Arc<dyn Sleeper>,
    ) -> Sessions {
        Sessions::new(capture, client, resolver, clock, sleeper)
    }

    /// The hotkey's path: capture and check. The session as the popup receives it.
    pub async fn open(s: &Sessions, settings: &Settings) -> Result<Value, Value> {
        s.open(settings)
            .await
            .map(|x| json(&x))
            .map_err(|e| json(&e))
    }

    /// `add_to_dictionary`: the session after the word was added and the text checked again.
    pub fn add_to_dictionary(
        s: &Sessions,
        settings: &Settings,
        session_id: &str,
        finding_id: &str,
        dictionary: &mut Dictionary,
        added: &str,
    ) -> Result<Value, Value> {
        s.add_to_dictionary(session_id, finding_id, dictionary, added, settings)
            .map(|x| json(&x))
            .map_err(|e| json(&e))
    }

    /// `rewrite` without a style: the default of Settings → General.
    pub async fn rewrite_default(
        s: &Sessions,
        settings: &Settings,
        session_id: &str,
        action: Action,
    ) -> Result<Value, Value> {
        s.rewrite(session_id, action, None, 0, settings)
            .await
            .map(|x| json(&x))
            .map_err(|e| json(&e))
    }

    /// `rewrite` with the style the popup's selector chose.
    pub async fn rewrite_with_style(
        s: &Sessions,
        settings: &Settings,
        session_id: &str,
        action: Action,
        variant: u32,
        style: Style,
    ) -> Result<Value, Value> {
        s.rewrite_with_style(session_id, action, None, variant, style, settings)
            .await
            .map(|x| json(&x))
            .map_err(|e| json(&e))
    }
}

// ---------------------------------------------------------------------------------------------
// Fixtures.

/// 2026-09-21T14:13:20Z, as in modules 02 to 06.
const T0: i64 = 1_790_000_000_000;
/// The local day of `T0` at UTC, which the caller passes as `added`.
const DAY: &str = "2026-09-21";
/// A fake publik API key, short enough for the hygiene test's secret shapes.
const KEY: &str = "pk_live_d8fake";
const PUBLIK_BASE: &str = "https://publikhq.com/api/v1";

/// Bullet 1's sentence and Harper's reference finding for it (REFERENCE.md): the id is
/// `{start}-{end}-{category}-{first 8 hex of SHA-256 of the span text}`.
const Z: &str = "Zorbleflax is here.";
const Z_WORD: &str = "Zorbleflax";
const Z_FINDING: &str = "0-10-spelling-c84c1a8f";
const Z_MESSAGE: &str = "Did you mean to spell `Zorbleflax` this way?";

/// Module 01's corpus sentence c01 and its reference finding.
const C01: &str = "I went to teh store yesterday.";
const C01_FINDING: &str = "10-13-spelling-57a49948";
/// Module 01's case b06-m01-enabled: a Spelling finding and a Grammar finding.
const TWO_KINDS: &str = "She will recieve an book tomorrow.";
const GRAMMAR_FINDING: &str = "17-19-grammar-ea325d76";

/// Bullet 3's import, line by line: three words, a duplicate, a line of two words, a blank line
/// and a comment.
const IMPORT: &str = "Redpen\nSiobhán\nKubernetes\nRedpen\nred pen\n\n# note\n";
/// Bullet 4's export of that dictionary.
const EXPORT: &str = "Kubernetes\nRedpen\nSiobhán\n";

/// Bullet 7's paragraph: 200 characters, written for this repository (CC0). `whatlang` 0.18.0
/// detects it as French, reliably (REFERENCE.md).
const FRENCH: &str = "Le marché du village se tient chaque samedi matin sur la place de l'église. Les habitants y achètent des légumes, du fromage et du pain frais, puis prennent un café ensemble avant de rentrer chez eux.";
/// The same in English, 180 characters: detected as English, reliably.
const ENGLISH_ANSWER: &str = "The village market is held every Saturday morning in the church square. People buy vegetables, cheese and fresh bread there, and then they have a coffee together before going home.";
/// 44 characters of French: `whatlang` guesses French, but not reliably, so nothing changes.
const SHORT_FRENCH: &str = "Le marché du village se tient chaque samedi.";

/// docs/PUBLIK-INTEGRATION.md §6.2: the example text, and a hand-written Clearer answer.
const T62: &str = "With regard to the matter of the invoice, which we discussed at some length on the phone last week, it would be appreciated if it could be paid at the earliest opportunity that is convenient.";
const A62: &str = "With regard to the matter of the invoice, which we discussed at some length on the phone last week, it would be appreciated if it could be settled at the earliest opportunity.";
/// Fix grammar's cache key for this text in British English (tests/cases/03-publik/REFERENCE.md).
const LIBARY: &str = "Their going to the libary.";
const K_LIBARY: &str = "748f0ab593f7379e156586aeba37f558d87039ad6da30400ee0c179dba3135b4";

// The `{style}` values (docs/PUBLIK-INTEGRATION.md §6).
const OWN: &str = "Keep the author's own style.";
const PLAIN_ENGLISH: &str =
    "Plain English: short sentences, everyday words, active voice, no jargon.";
const ACADEMIC: &str =
    "Academic: precise and formal, no contractions, hedged only where the text hedges.";
const BUSINESS: &str = "Business: concise and courteous, the request or decision first, no filler.";

// Messages (the spec's Interfaces and Design notes).
const MSG_ENGLISH_ONLY: &str =
    "Checks are available for English only. Rewrites work in your text's language.";
const MSG_DUPLICATE: &str = "That word is already in your dictionary.";
const MSG_EMPTY: &str = "A dictionary entry needs a word.";
const MSG_NOT_ONE_WORD: &str = "A dictionary entry is one word.";
const MSG_NEWER: &str = "The dictionary was written by a newer Redpen.";
const MSG_IO: &str = "The dictionary could not be saved.";
const MSG_STALE: &str = "That suggestion no longer fits the text. Check again.";
const MSG_SESSION_GONE: &str =
    "This text is no longer open in Redpen. Select it and press the shortcut again.";
const MSG_LANGUAGE: &str = "The answer is in English, but your text is in French.";

/// The four presets with their cache names, their command-line names and their `{style}` values.
const STYLES: [(Style, &str, &str, &str); 4] = [
    (Style::Own, "own", "own", OWN),
    (
        Style::PlainEnglish,
        "plain_english",
        "plain-english",
        PLAIN_ENGLISH,
    ),
    (Style::Academic, "academic", "academic", ACADEMIC),
    (Style::Business, "business", "business", BUSINESS),
];

/// The actions that take `{style}`.
const STYLED: [Action; 5] = [
    Action::Clearer,
    Action::Shorter,
    Action::MoreFormal,
    Action::Friendlier,
    Action::Custom,
];

// ---------------------------------------------------------------------------------------------
// Files.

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

fn cases_dir() -> PathBuf {
    repo_root()
        .join("tests")
        .join("cases")
        .join("08-dictionary-styles-and-languages")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{} could not be read: {e}", path.display()))
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&read(path))
        .unwrap_or_else(|e| panic!("{} is not JSON: {e}", path.display()))
}

/// The golden cases whose folder name starts with `prefix`, sorted: `(name, folder)`.
fn cases(prefix: &str) -> Vec<(String, PathBuf)> {
    let dir = cases_dir();
    let mut found: Vec<(String, PathBuf)> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{} could not be listed: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join("cmd.json").is_file())
        .map(|path| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            (name, path)
        })
        .filter(|(name, _)| name.starts_with(prefix))
        .collect();
    found.sort();
    found
}

/// A golden case's `expected.json`.
fn expected(case: &str) -> Value {
    read_json(&cases_dir().join(case).join("expected.json"))
}

/// The arguments of a golden case's command, after the command's name.
fn case_args(dir: &Path) -> (String, Vec<String>) {
    let cmd = read_json(&dir.join("cmd.json"));
    let mut args: Vec<String> = cmd["args"]
        .as_array()
        .expect("cmd.json has args")
        .iter()
        .map(|a| a.as_str().expect("an argument is text").to_string())
        .collect();
    let name = args.remove(0);
    (name, args)
}

/// The words of a dictionary file in the import format, as `redpen check --dictionary` reads it.
fn words_of(file_text: &str) -> Vec<String> {
    let mut d = Dictionary::new();
    d.import(file_text, DAY);
    d.words()
}

/// What `redpen check [--dialect D] [--dictionary FILE] FILE` checks: the options, the
/// dictionary's words and the text.
fn check_case(dir: &Path) -> (CheckOptions, Vec<String>, String) {
    let (name, args) = case_args(dir);
    assert_eq!(name, "check", "{}", dir.display());
    let mut dialect = Dialect::default();
    let mut words = Vec::new();
    let mut text = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--dialect" => {
                dialect = it
                    .next()
                    .expect("--dialect has a value")
                    .parse()
                    .expect("a dialect");
            }
            "--dictionary" => {
                let file = it.next().expect("--dictionary has a value");
                words = words_of(&read(&dir.join(file)));
            }
            file => text = Some(read(&dir.join(file))),
        }
    }
    let opts = CheckOptions {
        dialect,
        disabled: Vec::new(),
    };
    (opts, words, text.expect("the case names its input"))
}

/// The request `redpen prompt --action A [--dialect D] [--style S] [--instruction S] [--redact]
/// FILE` prints the body of.
fn prompt_case(dir: &Path) -> RewriteRequest {
    let (name, args) = case_args(dir);
    assert_eq!(name, "prompt", "{}", dir.display());
    let mut r = RewriteRequest {
        action: Action::Clearer,
        text: String::new(),
        instruction: None,
        dialect: Dialect::default(),
        style: Style::Own,
        redact: false,
        variant: 0,
        validation_retry: 0,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().expect("the option has a value").as_str();
        match arg.as_str() {
            "--action" => r.action = Action::parse(value()).expect("one of the six actions"),
            "--dialect" => r.dialect = value().parse().expect("a dialect"),
            "--style" => r.style = Style::parse(value()).expect("one of the four styles"),
            "--instruction" => r.instruction = Some(value().to_string()),
            "--redact" => r.redact = true,
            file => r.text = read(&dir.join(file)),
        }
    }
    r
}

// ---------------------------------------------------------------------------------------------
// Checking.

fn american() -> CheckOptions {
    CheckOptions {
        dialect: Dialect::American,
        disabled: Vec::new(),
    }
}

/// The findings of `text` with `words` in the dictionary, as the command line prints them.
fn findings(opts: &CheckOptions, words: &[&str], text: &str) -> Value {
    let words: Vec<String> = words.iter().map(|w| (*w).to_string()).collect();
    let checker = Checker::with_words(opts.clone(), &words);
    let found = checker
        .check(text)
        .unwrap_or_else(|e| panic!("the check of {text:?} was refused: {e}"));
    serde_json::to_value(found).expect("findings serialise")
}

fn ids(findings: &Value) -> Vec<String> {
    findings
        .as_array()
        .unwrap_or_else(|| panic!("a findings list: {findings}"))
        .iter()
        .map(|f| f["id"].as_str().expect("a finding has an id").to_string())
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The rewrite engine: providers, requests, a scripted transport.

/// publik API as the app resolves it: the gateway, the install's key, the default tier.
fn publik() -> ResolvedProvider {
    ResolvedProvider {
        kind: ProviderKind::Publik,
        base_url: PUBLIK_BASE.to_string(),
        key: Some(SecretString::from(KEY.to_string())),
        chat_model: "publik-balanced".to_string(),
    }
}

/// A first press: British English, no redaction, no variant.
fn req(action: Action, text: &str, style: Style) -> RewriteRequest {
    RewriteRequest {
        action,
        text: text.to_string(),
        instruction: (action == Action::Custom).then(|| "make it more formal".to_string()),
        dialect: Dialect::British,
        style,
        redact: false,
        variant: 0,
        validation_retry: 0,
    }
}

fn call(r: &RewriteRequest) -> ChatCall {
    api::build_request(&publik(), &TierContext::default(), r)
        .unwrap_or_else(|e| panic!("expected a request, got the error \"{e}\""))
}

/// The body a press sends to publik API.
fn body_of(r: &RewriteRequest) -> Value {
    let body = api::request_body(&publik(), &TierContext::default(), r)
        .unwrap_or_else(|e| panic!("expected a request body, got the error \"{e}\""));
    serde_json::to_value(body).expect("a request body serialises")
}

fn system_of(body: &Value) -> String {
    let message = &body["messages"][0];
    assert_eq!(message["role"], "system", "{body}");
    message["content"]
        .as_str()
        .expect("the system content is text")
        .to_string()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// K as docs/ARCHITECTURE.md §4 defines it: SHA-256 of the canonical
/// `{"provider", "model", "prompt", "prompt_version", "input"}`.
fn cache_key(model: &str, call: &ChatCall) -> String {
    let input = json!({
        "provider": "publik",
        "model": model,
        "prompt": call.prompt_id,
        "prompt_version": call.prompt_version,
        "input": call.cache_input,
    });
    hex(&Sha256::digest(canonical_json(&input).as_bytes()))
}

type Reply = Result<HttpResponse, TransportError>;

/// Answers each request with the next reply in its queue and keeps every request. A request
/// with no reply left fails as unrecorded.
struct Script {
    replies: Mutex<VecDeque<Reply>>,
    seen: Mutex<Vec<HttpRequest>>,
}

#[async_trait::async_trait]
impl HttpTransport for Script {
    async fn send(&self, req: HttpRequest) -> Reply {
        self.seen
            .lock()
            .expect("the log is not poisoned")
            .push(req.clone());
        let next = self
            .replies
            .lock()
            .expect("the replies are not poisoned")
            .pop_front();
        next.unwrap_or_else(|| {
            Err(TransportError::Unrecorded {
                hash: request_hash(&req),
                path: request_path(&req.url),
            })
        })
    }
}

/// A chat answer whose content is `{"text": text}`.
fn answer_body(text: &str) -> Value {
    json!({"choices": [{"message": {"role": "assistant", "content": json!({"text": text}).to_string()}}]})
}

/// One rewrite on the fake provider, answered with `{"text": answer}`: its warnings and whether
/// the result is still the default action.
async fn warnings_of(r: RewriteRequest, answer: &str) -> (Vec<Warning>, bool) {
    let script = Arc::new(Script {
        replies: Mutex::new(VecDeque::from([Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: serde_json::to_vec(&answer_body(answer)).expect("a JSON value serialises"),
        })])),
        seen: Mutex::new(Vec::new()),
    });
    let client = AiClient::new(
        script.clone(),
        Db::open_in_memory().expect("an in-memory redpen.db"),
        Arc::new(FakeClock::at(T0)),
        Arc::new(FakeSleeper::new()),
        Arc::new(NoopStatusSink),
    );
    let outcome = api::rewrite(
        &client,
        &ResolvedProvider::fake(),
        &TierContext::default(),
        r,
    )
    .await
    .unwrap_or_else(|e| panic!("expected a result, got the error \"{e}\""));
    assert_eq!(outcome.text, answer, "the result is still shown");
    let seen = script.seen.lock().expect("the log is not poisoned").len();
    assert_eq!(seen, 1, "one press, one request");
    (outcome.warnings, outcome.accept_default)
}

// ---------------------------------------------------------------------------------------------
// Sessions, with the fakes kept for the assertions.

const WINDOW: WindowRef = WindowRef {
    id: 0x5108,
    pid: 6108,
};

fn desk(selection: &str) -> FakeCapture {
    FakeCapture::with_foreground(Foreground {
        window: WINDOW,
        process: "quillnote-fake.exe".to_string(),
        caret: Some(Rect {
            x: 640,
            y: 480,
            width: 2,
            height: 18,
        }),
        cursor: Point { x: 700, y: 500 },
        ..Foreground::default()
    })
    .with_selection(selection)
    .with_clipboard("clipboard text from before the capture")
}

struct Env {
    sessions: api::Sessions,
    settings: Settings,
    desk: Arc<FakeCapture>,
    net: Arc<FakeTransport>,
}

/// A session environment on publik API with `selection` selected, checking in `dialect`.
fn env(selection: &str, net: FakeTransport, dialect: Dialect) -> Env {
    let desk = Arc::new(desk(selection));
    let net = Arc::new(net);
    let clock = Arc::new(FakeClock::at(T0));
    let sleeper = Arc::new(FakeSleeper::new());
    let client = Arc::new(AiClient::new(
        net.clone(),
        Db::open_in_memory().expect("an in-memory redpen.db"),
        clock.clone(),
        sleeper.clone(),
        Arc::new(NoopStatusSink),
    ));
    let resolver = Arc::new(FixedResolver::new(publik()));
    let mut settings = Settings::default();
    settings.check.dialect = dialect;
    settings.providers.chat = Some(ChatChoice::Publik);
    let sessions = api::sessions(desk.clone(), client, resolver, clock, sleeper);
    Env {
        sessions,
        settings,
        desk,
        net,
    }
}

/// No entries: any request fails the test as unrecorded (invariant 11).
fn nothing_recorded() -> FakeTransport {
    FakeTransport::scripted(Vec::new())
}

/// A transport that answers the chat request with body `request` by `{"text": answer}`.
fn answering(request: &Value, answer: &str) -> FakeTransport {
    let req = HttpRequest::post_json(format!("{PUBLIK_BASE}/chat/completions"), request.clone());
    FakeTransport::scripted(vec![FakeEntry::reply(&req, 200, answer_body(answer))])
}

impl Env {
    /// Selects `text` and presses the hotkey: the session as the popup receives it.
    async fn open(&self, text: &str) -> Value {
        self.desk.set_selection(Some(text.to_string()));
        api::open(&self.sessions, &self.settings)
            .await
            .unwrap_or_else(|e| panic!("the capture was refused: {e}"))
    }

    fn sent(&self) -> Vec<HttpRequest> {
        self.net.requests_seen()
    }

    /// The bodies of every request that left.
    fn sent_bodies(&self) -> Vec<Value> {
        self.sent()
            .iter()
            .map(|req| match &req.body {
                Body::Json(v) => v.clone(),
                Body::Empty => panic!("the request to {} has no body", req.url),
            })
            .collect()
    }
}

fn id_of(session: &Value) -> String {
    session["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a session has a string id: {session}"))
        .to_string()
}

fn has_no_notice(session: &Value) -> bool {
    session.get("check_notice").is_none_or(Value::is_null)
}

fn kind_and_message(e: &Value) -> (String, String) {
    (
        e["kind"].as_str().unwrap_or_default().to_string(),
        e["message"].as_str().unwrap_or_default().to_string(),
    )
}

fn is(kind: &str, message: &str) -> (String, String) {
    (kind.to_string(), message.to_string())
}

/// `settings` with `rewrite.default_style` set, through the JSON `settings.json` holds.
fn with_default_style(settings: &Settings, style: &str) -> Settings {
    let mut value = serde_json::to_value(settings).expect("settings serialise");
    value["rewrite"]["default_style"] = Value::from(style);
    serde_json::from_value(value).expect("settings with a default style")
}

// ---------------------------------------------------------------------------------------------
// The dictionary store.

fn terms(d: &Dictionary) -> Vec<String> {
    d.list().iter().map(|e| e.term.clone()).collect()
}

/// `(term, added)` of every entry, in the dictionary's order.
fn entries(d: &Dictionary) -> Vec<(String, String)> {
    d.list()
        .iter()
        .map(|e| (e.term.clone(), e.added.clone()))
        .collect()
}

fn entry(term: &str, added: &str) -> (String, String) {
    (term.to_string(), added.to_string())
}

/// The error of a refused `add`, as the interface receives it.
fn refused(result: Result<(), DictError>, what: &str) -> (String, String) {
    match result {
        Ok(()) => panic!("{what}: expected an error, and the word was added"),
        Err(e) => {
            let value = api::error_json(&e);
            assert_eq!(
                value["message"],
                e.to_string(),
                "{what}: the message is the error's Display"
            );
            assert_eq!(value["kind"], e.kind(), "{what}: the kind is kind()");
            kind_and_message(&value)
        }
    }
}

fn load(dir: &Path) -> Dictionary {
    Dictionary::load(dir).unwrap_or_else(|e| panic!("dictionary.json could not be loaded: {e}"))
}

fn save(d: &Dictionary, dir: &Path) {
    d.save(dir)
        .unwrap_or_else(|e| panic!("dictionary.json could not be saved: {e}"));
}

fn file_json(dir: &Path) -> Value {
    read_json(&dir.join("dictionary.json"))
}

/// The dictionary of bullets 3 and 4.
fn imported() -> Dictionary {
    let mut d = Dictionary::new();
    d.import(IMPORT, DAY);
    d
}

// ---------------------------------------------------------------------------------------------
// Bullet 1: a word Harper does not know, and the same word in the dictionary.

// Bullet 1: `Zorbleflax is here.` has a Spelling finding on `Zorbleflax`; with `Zorbleflax` in
// the dictionary it has none.
#[test]
fn t01_a_word_in_the_dictionary_is_not_a_spelling_finding() {
    let without = findings(&american(), &[], Z);
    assert_eq!(ids(&without), [Z_FINDING]);
    let finding = &without[0];
    assert_eq!(finding["category"], "spelling");
    assert_eq!(finding["harper_kind"], "Spelling");
    assert_eq!(finding["message"], Z_MESSAGE);
    assert_eq!(finding["span"]["chars"], json!([0, 10]));
    let span: String = Z.chars().take(10).collect();
    assert_eq!(span, Z_WORD);

    let with = findings(&american(), &[Z_WORD], Z);
    assert_eq!(with, json!([]), "Zorbleflax is in the dictionary");
}

// Bullet 1, the other dialects: the dictionary is merged whatever the dialect.
#[test]
fn t01_the_dictionary_holds_in_every_dialect() {
    for dialect in Dialect::ALL {
        let opts = CheckOptions {
            dialect,
            disabled: Vec::new(),
        };
        let without = findings(&opts, &[], Z);
        assert!(
            ids(&without).contains(&Z_FINDING.to_string()),
            "{dialect:?}: {without}"
        );
        assert_eq!(findings(&opts, &[Z_WORD], Z), json!([]), "{dialect:?}");
    }
}

// Scope (`Checker` takes the dictionary terms): `Checker::new(opts)` is `with_words(opts, &[])`,
// and a dictionary hides its own words only: module 01's reference finding for c01 stays.
#[test]
fn s_a_dictionary_changes_nothing_else() {
    let plain = Checker::new(american());
    let empty = Checker::with_words(american(), &[]);
    for text in [Z, C01, TWO_KINDS] {
        assert_eq!(
            plain.check(text).expect("checked"),
            empty.check(text).expect("checked"),
            "{text}"
        );
    }
    assert_eq!(ids(&findings(&american(), &[Z_WORD], C01)), [C01_FINDING]);
    assert_eq!(
        findings(&american(), &[Z_WORD], TWO_KINDS),
        findings(&american(), &[], TWO_KINDS)
    );
}

// Bullet 1, the golden cases: every `redpen check` case of this module's folder holds in the
// core, with the dictionary file read in the import format.
#[test]
fn t01_every_check_case_holds_in_the_core() {
    let found = cases("t01-");
    assert_eq!(found.len(), 6, "the six check cases of REFERENCE.md");
    for (name, dir) in found {
        let (opts, words, text) = check_case(&dir);
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        assert_eq!(
            json!({ "findings": findings(&opts, &words, &text) }),
            expected(&name),
            "{name}"
        );
    }
}

// Bullet 1, the cases themselves: the dictionary file of `t01-names-in-dictionary` is in the
// import format, with a comment, a blank line, a padded line, a duplicate and a line of two
// words, and gives exactly the three names.
#[test]
fn t01_a_dictionary_file_is_read_in_the_import_format() {
    let text = read(
        &cases_dir()
            .join("t01-names-in-dictionary")
            .join("dictionary.txt"),
    );
    assert_eq!(words_of(&text), ["Redpen", "Siobhán", "Kubernetes"]);
}

// ---------------------------------------------------------------------------------------------
// Bullet 2: Add to dictionary.

// Bullet 2: Add to dictionary on that finding → the dictionary holds `Zorbleflax` and the
// re-check has no finding at that span. Nothing leaves the computer (invariant 1).
#[tokio::test]
async fn t02_add_to_dictionary_adds_the_word_and_checks_again() {
    let e = env(Z, nothing_recorded(), Dialect::American);
    let session = e.open(Z).await;
    assert_eq!(
        session["findings"][0]["id"], Z_FINDING,
        "the session opens with the finding: {session}"
    );
    let id = id_of(&session);

    let mut dictionary = Dictionary::new();
    let after = api::add_to_dictionary(
        &e.sessions,
        &e.settings,
        &id,
        Z_FINDING,
        &mut dictionary,
        DAY,
    )
    .unwrap_or_else(|err| panic!("Add to dictionary was refused: {err}"));

    assert_eq!(entries(&dictionary), [entry(Z_WORD, DAY)]);
    assert_eq!(after["id"], session["id"], "the same session");
    assert_eq!(after["text"], Z, "the text is unchanged");
    assert_eq!(after["findings"], json!([]), "{after}");

    // The word stays known: the next capture of the same text has no finding either.
    let again = e.open(Z).await;
    assert_eq!(again["findings"], json!([]), "{again}");
    assert!(e.sent().is_empty(), "adding a word sent a request");
}

// Bullet 2: the other findings of the text stay, and only the word's own span is cleared.
#[tokio::test]
async fn t02_the_other_findings_stay() {
    let text = "Zorbleflax met Quibblenork at the zorbleflax stall.";
    let e = env(text, nothing_recorded(), Dialect::American);
    let session = e.open(text).await;
    assert_eq!(
        session["findings"],
        expected("t01-two-unknown-words")["findings"]
    );
    let mut dictionary = Dictionary::new();
    let after = api::add_to_dictionary(
        &e.sessions,
        &e.settings,
        &id_of(&session),
        Z_FINDING,
        &mut dictionary,
        DAY,
    )
    .unwrap_or_else(|err| panic!("Add to dictionary was refused: {err}"));
    assert_eq!(terms(&dictionary), [Z_WORD]);
    // Harper's reference run with `Zorbleflax` in the user dictionary (REFERENCE.md).
    assert_eq!(
        after["findings"],
        expected("t01-one-of-two-in-dictionary")["findings"]
    );
}

// Design notes: a word already in the dictionary is not an error. Here the file holds the word
// but the checker was built before it did.
#[tokio::test]
async fn t02_a_word_already_in_the_dictionary_is_not_an_error() {
    let e = env(Z, nothing_recorded(), Dialect::American);
    let id = id_of(&e.open(Z).await);
    let mut dictionary = Dictionary::new();
    dictionary
        .add(Z_WORD, "2026-09-20")
        .unwrap_or_else(|err| panic!("the first add was refused: {err}"));

    let after = api::add_to_dictionary(
        &e.sessions,
        &e.settings,
        &id,
        Z_FINDING,
        &mut dictionary,
        DAY,
    )
    .unwrap_or_else(|err| panic!("Add to dictionary was refused: {err}"));
    assert_eq!(after["findings"], json!([]));
    assert_eq!(
        entries(&dictionary),
        [entry(Z_WORD, "2026-09-20")],
        "the entry is kept as it was"
    );
}

// Design notes: a finding id the session does not have, or one that is not Spelling, answers as
// `apply_fix` does for an unknown finding; a closed session is gone. Nothing is added.
#[tokio::test]
async fn e_add_to_dictionary_refuses_an_unknown_finding_a_grammar_finding_and_a_closed_session() {
    let e = env(TWO_KINDS, nothing_recorded(), Dialect::American);
    let session = e.open(TWO_KINDS).await;
    let id = id_of(&session);
    let before = session["findings"].clone();
    let mut dictionary = Dictionary::new();

    for (finding, what) in [
        (Z_FINDING, "a finding the session does not have"),
        (GRAMMAR_FINDING, "a Grammar finding"),
    ] {
        let err =
            api::add_to_dictionary(&e.sessions, &e.settings, &id, finding, &mut dictionary, DAY)
                .expect_err(what);
        assert_eq!(
            kind_and_message(&err),
            is("StaleFinding", MSG_STALE),
            "{what}"
        );
        assert!(dictionary.list().is_empty(), "{what}: a word was added");
    }
    let kept = e.sessions.get(&id).expect("the session is still open");
    assert_eq!(
        serde_json::to_value(&kept.findings).expect("findings serialise"),
        before
    );

    e.sessions.close(&id);
    let err = api::add_to_dictionary(
        &e.sessions,
        &e.settings,
        &id,
        "9-16-spelling-02f6c95a",
        &mut dictionary,
        DAY,
    )
    .expect_err("the session was closed");
    assert_eq!(kind_and_message(&err), is("SessionGone", MSG_SESSION_GONE));
    assert!(dictionary.list().is_empty());
    assert!(e.sent().is_empty());
}

// Design notes: `SessionError` gains `Dictionary(DictError)`, serialised as the wrapped error.
// A dictionary written by a newer Redpen is read-only, so Add to dictionary answers `Newer`.
#[tokio::test]
async fn e_add_to_dictionary_into_a_newer_dictionary_is_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    fs::write(
        dir.path().join("dictionary.json"),
        r#"{"version": 2, "entries": []}"#,
    )
    .expect("the file is written");
    let mut dictionary = load(dir.path());

    let e = env(Z, nothing_recorded(), Dialect::American);
    let id = id_of(&e.open(Z).await);
    let err = api::add_to_dictionary(
        &e.sessions,
        &e.settings,
        &id,
        Z_FINDING,
        &mut dictionary,
        DAY,
    )
    .expect_err("the dictionary is read-only");
    assert_eq!(kind_and_message(&err), is("Newer", MSG_NEWER));
    assert!(dictionary.list().is_empty());
    let kept = e.sessions.get(&id).expect("the session is still open");
    assert_eq!(kept.findings.len(), 1, "the finding stays");
}

// ---------------------------------------------------------------------------------------------
// Bullets 3 and 4: import and export.

// Bullet 3: importing `Redpen`, `Siobhán`, `Kubernetes`, `Redpen` (duplicate), `red pen` (two
// words, invalid), a blank line and `# note` → added 3, skipped 2, "Added 3 words, skipped 2."
#[test]
fn t03_import_adds_three_words_and_skips_two() {
    let mut d = Dictionary::new();
    let report = d.import(IMPORT, DAY);
    assert_eq!(report.added, 3);
    assert_eq!(report.skipped, 2);
    assert_eq!(report.message(), "Added 3 words, skipped 2.");
    let value = serde_json::to_value(report).expect("the report serialises");
    assert_eq!(value["added"], 3);
    assert_eq!(value["skipped"], 2);

    // The entries keep the order they were added in, each with the day it was added.
    assert_eq!(
        entries(&d),
        [
            entry("Redpen", DAY),
            entry("Siobhán", DAY),
            entry("Kubernetes", DAY)
        ]
    );
    assert_eq!(d.words(), ["Redpen", "Siobhán", "Kubernetes"]);
}

// Bullet 3's rules, one at a time (Design notes, Import): `\r\n` line ends, padded lines,
// comments and blank lines counted nowhere, duplicates of the list and of an earlier line,
// invalid lines, and the message's `word` for exactly one.
#[test]
fn t03_import_rules() {
    let mut d = Dictionary::new();
    d.add("Redpen", "2026-09-20").expect("a first word");

    // Windows line ends and padding; the comment may be indented, since lines are trimmed first.
    let report = d.import(
        "Kubernetes\r\n  Siobhán  \r\n\r\n   # a comment\r\n#\r\n",
        DAY,
    );
    assert_eq!((report.added, report.skipped), (2, 0));
    assert_eq!(report.message(), "Added 2 words, skipped 0.");

    // A duplicate of the list, then exactly one new word.
    let report = d.import("Redpen\nZorbleflax", DAY);
    assert_eq!((report.added, report.skipped), (1, 1));
    assert_eq!(report.message(), "Added 1 word, skipped 1.");

    // Nothing new: a duplicate of an earlier import and three lines that are not one word.
    let report = d.import("Siobhán\nred pen\nfoo_bar\nhalf/half\n", DAY);
    assert_eq!((report.added, report.skipped), (0, 4));
    assert_eq!(report.message(), "Added 0 words, skipped 4.");

    // Nothing at all.
    let report = d.import("\n\n# only a note\n", DAY);
    assert_eq!((report.added, report.skipped), (0, 0));
    assert_eq!(report.message(), "Added 0 words, skipped 0.");
    let report = d.import("", DAY);
    assert_eq!((report.added, report.skipped), (0, 0));

    assert_eq!(
        entries(&d),
        [
            entry("Redpen", "2026-09-20"),
            entry("Kubernetes", DAY),
            entry("Siobhán", DAY),
            entry("Zorbleflax", DAY)
        ]
    );
}

// Bullet 4: `export` of that dictionary is exactly `Kubernetes\nRedpen\nSiobhán\n`; importing it
// into an empty dictionary gives the same entries.
#[test]
fn t04_export_is_sorted_and_imports_back() {
    let d = imported();
    assert_eq!(d.export(), EXPORT);

    let mut back = Dictionary::new();
    let report = back.import(&d.export(), DAY);
    assert_eq!((report.added, report.skipped), (3, 0));
    assert_eq!(report.message(), "Added 3 words, skipped 0.");
    let mut original = entries(&d);
    let mut round_trip = entries(&back);
    original.sort();
    round_trip.sort();
    assert_eq!(round_trip, original);
    assert_eq!(back.export(), EXPORT);
}

// Bullet 4's order (Design notes, Export): by the lower-cased term, ties by the term itself; an
// empty dictionary exports as the empty string.
#[test]
fn t04_export_sorts_without_regard_to_case() {
    assert_eq!(Dictionary::new().export(), "");

    let mut d = Dictionary::new();
    for term in ["banana", "apple", "Banana", "cherry", "Apple", "R2D2"] {
        d.add(term, DAY)
            .unwrap_or_else(|e| panic!("{term} was refused: {e}"));
    }
    // `Apple` before `apple` and `Banana` before `banana`: the same lower-cased term, then the
    // term itself, and an upper-case letter sorts before its lower-case one.
    assert_eq!(d.export(), "Apple\napple\nBanana\nbanana\ncherry\nR2D2\n");
    // Exporting sorts the text, never the dictionary.
    assert_eq!(
        terms(&d),
        ["banana", "apple", "Banana", "cherry", "Apple", "R2D2"]
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 5: the style presets in the request.

// Bullet 5: `style_line` gives the `{style}` values of docs/PUBLIK-INTEGRATION.md §6, and the
// names parse as the cache writes them and as the command line takes them.
#[test]
fn t05_the_style_lines_are_the_section_6_values() {
    for (style, cache_name, cli_name, line) in STYLES {
        assert_eq!(api::style_line(style), line);
        assert_eq!(style.sentence(), line, "the same text as Style::sentence");
        assert_eq!(style.as_str(), cache_name);
        assert_eq!(Style::parse(cache_name), Some(style));
        assert_eq!(Style::parse(cli_name), Some(style));
        assert_eq!(serde_json::to_value(style).expect("a style"), cache_name);
    }
    assert_eq!(Style::default(), Style::Own);
}

// The CLI's `--style` error path starts here: a name that is not one of the four is no style.
#[test]
fn e_an_unknown_style_name_is_no_style() {
    for name in [
        "formal",
        "Plain English",
        "plain english",
        "PLAIN-ENGLISH",
        "",
        "owns",
    ] {
        assert_eq!(Style::parse(name), None, "{name:?}");
    }
}

// Bullet 5: with a preset, the system message of Clearer, Shorter, More formal, Friendlier and
// Custom contains `Style: <its line>`, and only that part of the request changes.
#[test]
fn t05_each_styled_action_carries_the_preset_and_nothing_else_changes() {
    for action in STYLED {
        let own = body_of(&req(action, T62, Style::Own));
        let own_system = system_of(&own);
        assert!(own_system.contains(&format!("Style: {OWN}")), "{action}");
        for (style, _, _, line) in STYLES {
            let body = body_of(&req(action, T62, style));
            let system = system_of(&body);
            assert!(
                system.contains(&format!("Style: {line}")),
                "{action} with {style:?}: {system}"
            );
            assert_eq!(system.matches("Style: ").count(), 1, "{action}: {system}");

            // The §6 body with the one placeholder value changed.
            let mut wanted = own.clone();
            wanted["messages"][0]["content"] = Value::from(
                own_system.replace(&format!("Style: {OWN}"), &format!("Style: {line}")),
            );
            assert_eq!(body, wanted, "{action} with {style:?}");
        }
    }
}

// Bullet 5: Fix grammar's request is identical whatever the style.
#[test]
fn t05_fix_grammar_ignores_the_style() {
    let own = req(Action::FixGrammar, LIBARY, Style::Own);
    let own_body = body_of(&own);
    assert!(!system_of(&own_body).contains("Style:"));
    for (style, _, _, line) in STYLES {
        let styled = req(Action::FixGrammar, LIBARY, style);
        let body = body_of(&styled);
        assert_eq!(body, own_body, "{style:?}");
        assert!(!system_of(&body).contains(line), "{style:?}");
        assert_eq!(
            call(&styled).cache_input,
            json!({"text": LIBARY, "dialect": "british"}),
            "{style:?}: Fix grammar's cache input holds no style"
        );
    }
}

// Bullet 5, the golden cases: every `redpen prompt` case of this module's folder (the presets
// of bullet 5 and the languages of bullet 7) is the body the core builds.
#[test]
fn t05_every_prompt_case_holds_in_the_core() {
    let mut found = cases("t05-");
    assert_eq!(found.len(), 21, "the 21 style cases of REFERENCE.md");
    let languages = cases("t07-");
    assert_eq!(languages.len(), 5, "the 5 language cases of REFERENCE.md");
    found.extend(languages);
    for (name, dir) in found {
        assert_eq!(body_of(&prompt_case(&dir)), expected(&name), "{name}");
    }
}

// Bullet 5 as written: `redpen prompt --action clearer --style plain-english` → the system
// message contains the Plain English line; the same for Academic and Business; and the Fix
// grammar cases are one body. This reads the golden files alone, so it holds whatever the code.
#[test]
fn t05_the_golden_bodies_carry_their_lines() {
    for (_, _, cli_name, line) in &STYLES[1..] {
        for action in ["clearer", "shorter", "more-formal", "friendlier", "custom"] {
            let body = expected(&format!("t05-prompt-{action}-{cli_name}"));
            let system = system_of(&body);
            assert!(
                system.contains(&format!("Style: {line}")),
                "{action} {cli_name}"
            );
            assert!(!system.contains(OWN), "{action} {cli_name}");
        }
    }
    assert_eq!(
        expected("t05-prompt-clearer-plain-underscore"),
        expected("t05-prompt-clearer-plain-english")
    );
    let fix = expected("t05-prompt-fix-grammar-own");
    for (_, _, cli_name, _) in STYLES {
        assert_eq!(expected(&format!("t05-prompt-fix-grammar-{cli_name}")), fix);
    }
    // Module 04's cases, unchanged: the presets moved no earlier body.
    let m04 = |case: &str| {
        read_json(
            &repo_root()
                .join("tests/cases/04-rewrite-engine")
                .join(case)
                .join("expected.json"),
        )
    };
    assert_eq!(fix, m04("t01-prompt-fix-grammar"));
    assert_eq!(
        expected("t05-prompt-clearer-own"),
        m04("t01-prompt-clearer")
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 6: the style is part of the cache key.

// Bullet 6: the cache key of Clearer differs between Own and Business for the same text; so do
// all four presets, for every styled action.
#[test]
fn t06_the_cache_key_differs_by_style() {
    let own = call(&req(Action::Clearer, T62, Style::Own));
    let business = call(&req(Action::Clearer, T62, Style::Business));
    assert_eq!(own.cache_input["style"], "own");
    assert_eq!(business.cache_input["style"], "business");
    assert_eq!(own.cache_input["text"], business.cache_input["text"]);
    assert_ne!(
        cache_key("publik-balanced", &own),
        cache_key("publik-balanced", &business)
    );

    for action in STYLED {
        let mut keys = Vec::new();
        for (style, cache_name, _, _) in STYLES {
            let c = call(&req(action, T62, style));
            assert_eq!(c.cache_input["style"], cache_name, "{action}");
            // A preset is a placeholder value, never a new prompt version.
            assert_eq!(c.prompt_version, 1, "{action} with {style:?}");
            assert_eq!(c.prompt_id, action.as_str());
            keys.push(cache_key("publik-balanced", &c));
        }
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 4, "{action}: four presets, four keys");
    }
}

// Design notes: no earlier English cache key moves. Fix grammar's key for module 03's text is
// the one recorded there, and an English text's `dialect` is the dialect's name as before.
#[test]
fn t06_no_english_cache_key_moves() {
    let fix = call(&req(Action::FixGrammar, LIBARY, Style::Own));
    assert_eq!(cache_key("publik-fast", &fix), K_LIBARY);
    let clearer = call(&req(Action::Clearer, T62, Style::Own));
    assert_eq!(
        clearer.cache_input,
        json!({"text": T62, "dialect": "british", "style": "own", "variant": 0})
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 7: text in another language.

// The fixtures are what the bullet and REFERENCE.md say they are.
#[test]
fn t07_the_fixtures_are_detected_as_the_reference_run_says() {
    assert_eq!(FRENCH.chars().count(), 200);
    assert_eq!(api::detect(FRENCH), Some("French"));
    assert_eq!(ENGLISH_ANSWER.chars().count(), 180);
    assert_eq!(api::detect(ENGLISH_ANSWER), Some("English"));
    assert_eq!(SHORT_FRENCH.chars().count(), 44);
    assert_eq!(api::detect(SHORT_FRENCH), None, "not reliable");
    assert_eq!(local_day(T0, 0), DAY);
}

// Bullet 7: `{dialect_name}` is the dialect's name for English and for a text whose language
// is not known, and `standard <Language>` otherwise (the spec's Interfaces).
#[test]
fn t07_dialect_name_for_names_the_language() {
    assert_eq!(
        api::dialect_name_for(Dialect::British, None),
        "British English"
    );
    assert_eq!(
        api::dialect_name_for(Dialect::British, Some("English")),
        "British English"
    );
    assert_eq!(
        api::dialect_name_for(Dialect::British, Some("French")),
        "standard French"
    );
    let names = [
        "American English",
        "British English",
        "Australian English",
        "Canadian English",
        "Indian English",
    ];
    for (dialect, name) in Dialect::ALL.into_iter().zip(names) {
        assert_eq!(api::dialect_name_for(dialect, None), name);
        assert_eq!(api::dialect_name_for(dialect, Some("English")), name);
        for language in [
            "French",
            "German",
            "Spanish",
            "Portuguese",
            "Italian",
            "Dutch",
            "Polish",
        ] {
            assert_eq!(
                api::dialect_name_for(dialect, Some(language)),
                format!("standard {language}")
            );
        }
    }
}

// Bullet 7: a 200-character French paragraph → the English-only message instead of findings.
#[tokio::test]
async fn t07_a_french_text_gets_the_english_only_notice_instead_of_findings() {
    assert_eq!(api::ENGLISH_ONLY, MSG_ENGLISH_ONLY);

    let e = env(FRENCH, nothing_recorded(), Dialect::British);
    let session = e.open(FRENCH).await;
    assert_eq!(session["text"], FRENCH);
    assert_eq!(session["english"], false, "{session}");
    assert_eq!(session["findings"], json!([]), "{session}");
    assert_eq!(session["check_notice"], MSG_ENGLISH_ONLY, "{session}");
    assert!(e.sent().is_empty(), "opening a session sent a request");
}

// Bullet 7's other side: English text, and text whose language is not reliably known (too
// short, or a guess `whatlang` does not call reliable), is checked as before, with no notice.
#[tokio::test]
async fn t07_english_and_undetected_text_is_checked_as_before() {
    let e = env(Z, nothing_recorded(), Dialect::American);

    let session = e.open(Z).await;
    assert_eq!(session["english"], true);
    assert_eq!(session["findings"][0]["id"], Z_FINDING);
    assert!(has_no_notice(&session), "{session}");

    // 232 characters of English (module 04's corpus, en-1), reliably detected.
    let english = "The library on the corner opens at nine in the morning and closes at six in the evening. On Saturdays it stays open until noon, and on Sundays it is closed. Members can borrow up to ten books at a time and keep them for three weeks.";
    assert_eq!(api::detect(english), Some("English"));
    let session = e.open(english).await;
    assert_eq!(session["english"], true);
    assert!(has_no_notice(&session), "{session}");

    for text in ["Merci beaucoup, ami.", SHORT_FRENCH] {
        let session = e.open(text).await;
        assert_eq!(session["english"], true, "{text}");
        assert!(has_no_notice(&session), "{text}: {session}");
        // Harper checks it as English, so the French words are findings as before.
        let direct = findings(&american(), &[], text);
        assert_eq!(session["findings"], direct, "{text}");
        assert_ne!(direct, json!([]), "{text}");
    }
}

// Bullet 7: the Clearer request for it contains `Use standard French spelling.`, whatever the
// dialect of Settings; Fix grammar's has `Use standard French spelling and punctuation.`
#[test]
fn t07_the_request_names_the_language() {
    for dialect in Dialect::ALL {
        let clearer = RewriteRequest {
            dialect,
            ..req(Action::Clearer, FRENCH, Style::Own)
        };
        let system = system_of(&body_of(&clearer));
        assert!(system.contains("Use standard French spelling."), "{system}");
        assert!(
            !system.contains("English spelling"),
            "{dialect:?}: {system}"
        );

        let fix = RewriteRequest {
            dialect,
            ..req(Action::FixGrammar, FRENCH, Style::Own)
        };
        let system = system_of(&body_of(&fix));
        assert!(
            system.contains("Use standard French spelling and punctuation."),
            "{system}"
        );
        assert!(
            !system.contains("English spelling"),
            "{dialect:?}: {system}"
        );
    }

    // English, a short text and an unreliable guess keep the dialect's name.
    for text in [T62, "Merci beaucoup, ami.", SHORT_FRENCH] {
        let system = system_of(&body_of(&req(Action::Clearer, text, Style::Own)));
        assert!(system.contains("Use British English spelling."), "{text}");
        assert!(!system.contains("standard"), "{text}: {system}");
    }
}

// Bullet 7 over module 04's corpus, whose 40 paragraphs `whatlang` 0.18.0 detects reliably
// (tests/cases/04-rewrite-engine/REFERENCE.md): each request names its paragraph's language.
#[test]
fn t07_every_corpus_paragraph_is_named_by_its_language() {
    let corpus = read(
        &repo_root()
            .join("tests/cases/04-rewrite-engine")
            .join("languages.jsonl"),
    );
    let mut seen = 0;
    for line in corpus.lines().filter(|line| !line.trim().is_empty()) {
        let p: Value = serde_json::from_str(line).expect("a JSON line");
        let (id, lang, text) = (
            p["id"].as_str().expect("id"),
            p["lang"].as_str().expect("lang"),
            p["text"].as_str().expect("text"),
        );
        let wanted = if lang == "English" {
            "Use British English spelling.".to_string()
        } else {
            format!("Use standard {lang} spelling.")
        };
        let r = req(Action::Clearer, text, Style::Own);
        let system = system_of(&body_of(&r));
        assert!(system.contains(&wanted), "{id}: {system}");

        let dialect = &call(&r).cache_input["dialect"];
        if lang == "English" {
            assert_eq!(dialect, "british", "{id}");
        } else {
            assert_eq!(dialect, &Value::from(format!("standard {lang}")), "{id}");
        }
        seen += 1;
    }
    assert_eq!(seen, 40, "5 paragraphs in each of 8 languages");
}

// Design notes: the cache input's `dialect` holds the same choice, so a French text's answer
// is one cache entry whatever the dialect of Settings.
#[test]
fn t07_the_cache_input_names_the_language() {
    let mut keys = Vec::new();
    for dialect in Dialect::ALL {
        let c = call(&RewriteRequest {
            dialect,
            ..req(Action::Clearer, FRENCH, Style::Own)
        });
        assert_eq!(
            c.cache_input,
            json!({"text": FRENCH, "dialect": "standard French", "style": "own", "variant": 0}),
            "{dialect:?}"
        );
        keys.push(cache_key("publik-balanced", &c));
    }
    keys.dedup();
    assert_eq!(keys.len(), 1);
}

// Bullet 7: an English answer to it → the language warning, and the result is no longer the
// default action; a French answer gives none.
#[tokio::test]
async fn t07_an_english_answer_to_french_text_warns() {
    let (warnings, accept_default) =
        warnings_of(req(Action::Clearer, FRENCH, Style::Own), ENGLISH_ANSWER).await;
    assert_eq!(
        warnings,
        [Warning::Language {
            expected: "French".to_string(),
            got: "English".to_string()
        }]
    );
    assert_eq!(warnings[0].to_string(), MSG_LANGUAGE);
    assert!(!accept_default);

    // 195 characters of French (module 04's corpus, fr-4), reliably detected.
    let french_answer = "Le train pour la côte part du deuxième quai. Les voyageurs doivent acheter leur billet avant de monter, car le contrôleur ne peut pas en vendre à bord. Le trajet dure un peu moins de deux heures.";
    let (warnings, accept_default) =
        warnings_of(req(Action::Clearer, FRENCH, Style::Own), french_answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(accept_default);
}

// Bullet 7 end to end, as the popup runs it: the French session's Clearer sends exactly the
// body of the golden case `t07-prompt-clearer-french` and nothing else, and the English answer
// comes back with the warning.
#[tokio::test]
async fn t07_a_french_session_rewrites_in_french_and_warns_about_an_english_answer() {
    let wanted = expected("t07-prompt-clearer-french");
    let e = env(FRENCH, answering(&wanted, ENGLISH_ANSWER), Dialect::British);
    let id = id_of(&e.open(FRENCH).await);
    assert!(e.sent().is_empty(), "the check sent a request");

    let outcome = api::rewrite_default(&e.sessions, &e.settings, &id, Action::Clearer)
        .await
        .unwrap_or_else(|err| panic!("Clearer failed: {err}"));
    assert_eq!(e.sent_bodies(), [wanted]);
    assert_eq!(outcome["text"], ENGLISH_ANSWER);
    assert_eq!(
        outcome["warnings"],
        json!([{"kind": "language", "message": MSG_LANGUAGE, "expected": "French", "got": "English"}])
    );
    assert_eq!(outcome["accept_default"], false);
}

// ---------------------------------------------------------------------------------------------
// Bullet 8, the core half: the session's rewrite with a style, and the default of Settings.

// Design notes: `rewrite_with_style` sends the preset it was given and the result names it; the
// body is the golden case `t05-prompt-clearer-business`.
#[tokio::test]
async fn s_a_session_rewrite_with_a_style_sends_that_preset() {
    let wanted = expected("t05-prompt-clearer-business");
    let e = env(T62, answering(&wanted, A62), Dialect::British);
    let id = id_of(&e.open(T62).await);

    let outcome = api::rewrite_with_style(
        &e.sessions,
        &e.settings,
        &id,
        Action::Clearer,
        0,
        Style::Business,
    )
    .await
    .unwrap_or_else(|err| panic!("Clearer in Business failed: {err}"));
    assert_eq!(e.sent_bodies(), [wanted]);
    assert_eq!(outcome["text"], A62);
    assert_eq!(outcome["style"], "business", "{outcome}");
}

// Design notes: the default style is the setting `rewrite.default_style`, `"own"` by default;
// `Sessions::rewrite` uses it.
#[tokio::test]
async fn s_a_session_rewrite_uses_the_default_style_of_settings() {
    let defaults = serde_json::to_value(Settings::default()).expect("settings serialise");
    assert_eq!(defaults["rewrite"]["default_style"], "own");

    // With the default, the body is module 04's §6.2 body.
    let own = expected("t05-prompt-clearer-own");
    let e = env(T62, answering(&own, A62), Dialect::British);
    let id = id_of(&e.open(T62).await);
    let outcome = api::rewrite_default(&e.sessions, &e.settings, &id, Action::Clearer)
        .await
        .unwrap_or_else(|err| panic!("Clearer failed: {err}"));
    assert_eq!(e.sent_bodies(), [own]);
    assert_eq!(outcome["style"], "own", "{outcome}");

    // With Plain English as the default, the body is the Plain English case's.
    let plain = expected("t05-prompt-clearer-plain-english");
    let e = env(T62, answering(&plain, A62), Dialect::British);
    let settings = with_default_style(&e.settings, "plain_english");
    let id = id_of(&e.open(T62).await);
    let outcome = api::rewrite_default(&e.sessions, &settings, &id, Action::Clearer)
        .await
        .unwrap_or_else(|err| panic!("Clearer in Plain English failed: {err}"));
    assert_eq!(e.sent_bodies(), [plain]);
    assert_eq!(outcome["style"], "plain_english", "{outcome}");
}

// Design notes: the setting is kept in `settings.json`, and a file written before this module,
// without it, reads as `own`.
#[test]
fn s_the_default_style_round_trips_through_settings_json() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let settings = with_default_style(&Settings::default(), "academic");
    settings.save(dir.path()).expect("settings.json is saved");
    let file = read_json(&dir.path().join("settings.json"));
    assert_eq!(file["rewrite"]["default_style"], "academic");
    let loaded = Settings::load(dir.path()).expect("settings.json loads");
    assert_eq!(
        serde_json::to_value(&loaded).expect("settings serialise")["rewrite"]["default_style"],
        "academic"
    );

    let mut older = file;
    older
        .as_object_mut()
        .expect("settings.json is an object")
        .remove("rewrite");
    fs::write(
        dir.path().join("settings.json"),
        serde_json::to_vec(&older).expect("JSON serialises"),
    )
    .expect("the file is written");
    let loaded = Settings::load(dir.path()).expect("the older settings.json loads");
    assert_eq!(
        serde_json::to_value(&loaded).expect("settings serialise")["rewrite"]["default_style"],
        "own"
    );
}

// ---------------------------------------------------------------------------------------------
// Bullet 9: the dictionary's errors, removing a word, and the file.

// Bullet 9: adding `Redpen` twice → "That word is already in your dictionary."; an empty term →
// "A dictionary entry needs a word."; `red pen` → "A dictionary entry is one word."
#[test]
fn t09_add_refuses_a_duplicate_an_empty_term_and_two_words() {
    let mut d = Dictionary::new();
    d.add("Redpen", DAY)
        .unwrap_or_else(|e| panic!("the first add was refused: {e}"));
    assert_eq!(
        refused(d.add("Redpen", DAY), "Redpen twice"),
        is("Duplicate", MSG_DUPLICATE)
    );
    assert_eq!(
        refused(d.add("", DAY), "an empty term"),
        is("Empty", MSG_EMPTY)
    );
    assert_eq!(
        refused(d.add("red pen", DAY), "two words"),
        is("NotOneWord", MSG_NOT_ONE_WORD)
    );
    assert_eq!(
        entries(&d),
        [entry("Redpen", DAY)],
        "nothing else was added"
    );

    assert!(matches!(d.add("Redpen", DAY), Err(DictError::Duplicate)));
    assert!(matches!(d.add("", DAY), Err(DictError::Empty)));
    assert!(matches!(d.add("red pen", DAY), Err(DictError::NotOneWord)));
}

// Bullet 9's rule for a term (Design notes, A valid term): trimmed; white space only is
// empty; letters of any script, digits, both apostrophes and hyphens are one word; anything
// else is not; terms compare exactly, so `redpen` and `Redpen` are two entries.
#[test]
fn t09_what_one_word_is() {
    let mut d = Dictionary::new();
    for term in [
        "Redpen",
        "redpen",
        "Siobhán",
        "O'Brien",
        "O’Brien",
        "well-known",
        "R2D2",
        "42",
        "Łódź",
        "東京",
    ] {
        d.add(term, DAY)
            .unwrap_or_else(|e| panic!("{term} was refused: {e}"));
    }
    assert_eq!(d.list().len(), 10);

    // The term is trimmed before it is kept, and before it is compared.
    d.add("  Zorbleflax\t", DAY).expect("a padded word");
    assert_eq!(d.words().last().map(String::as_str), Some(Z_WORD));
    assert_eq!(
        refused(d.add(" Zorbleflax ", DAY), "the padded word again"),
        is("Duplicate", MSG_DUPLICATE)
    );

    for blank in ["", " ", "\t", " \n "] {
        assert_eq!(
            refused(d.add(blank, DAY), "white space"),
            is("Empty", MSG_EMPTY)
        );
    }
    for term in [
        "red pen",
        "red\tpen",
        "red\npen",
        "foo_bar",
        "half/half",
        "end.",
        "a,b",
        "ana@example.com",
        "#note",
        "C++",
    ] {
        assert_eq!(
            refused(d.add(term, DAY), term),
            is("NotOneWord", MSG_NOT_ONE_WORD),
            "{term:?}"
        );
    }
    assert_eq!(d.list().len(), 11, "no refused term was added");
}

// Bullet 9: `remove` compares exactly and says whether the word was there.
#[test]
fn t09_remove_takes_exactly_that_word() {
    let mut d = imported();
    assert!(!d.remove("redpen"), "another word than Redpen");
    assert!(!d.remove("Zorbleflax"));
    assert_eq!(terms(&d), ["Redpen", "Siobhán", "Kubernetes"]);
    assert!(d.remove("Siobhán"));
    assert!(!d.remove("Siobhán"), "it is gone");
    assert_eq!(terms(&d), ["Redpen", "Kubernetes"]);
    // A removed word can be added again.
    d.add("Siobhán", "2026-09-22").expect("added again");
    assert_eq!(
        entries(&d),
        [
            entry("Redpen", DAY),
            entry("Kubernetes", DAY),
            entry("Siobhán", "2026-09-22")
        ]
    );
}

// Bullet 9: after `dictionary_remove` of `Zorbleflax`, test 1's sentence has its Spelling
// finding again. The checker is built from the dictionary's words each time it changes.
#[test]
fn t09_after_removing_the_word_the_finding_is_back() {
    let mut d = Dictionary::new();
    d.add(Z_WORD, DAY).expect("added");
    let words = d.words();
    let checker = Checker::with_words(american(), &words);
    assert!(checker.check(Z).expect("checked").is_empty());

    assert!(d.remove(Z_WORD));
    let words = d.words();
    assert!(words.is_empty());
    let checker = Checker::with_words(american(), &words);
    let found = serde_json::to_value(checker.check(Z).expect("checked")).expect("findings");
    assert_eq!(
        json!({ "findings": found }),
        expected("t01-unknown-word"),
        "the finding of bullet 1"
    );
}

// Bullet 9, as the commands do it (Design notes, Commands: each change saves the file and calls
// `set_words`): with the word in the dictionary a session has no finding; after the removal the
// next check has it again.
#[tokio::test]
async fn t09_set_words_rebuilds_the_sessions_checker() {
    let e = env(Z, nothing_recorded(), Dialect::American);
    let mut d = Dictionary::new();

    let session = e.open(Z).await;
    assert_eq!(session["findings"][0]["id"], Z_FINDING);

    d.add(Z_WORD, DAY).expect("added");
    e.sessions.set_words(&d.words());
    let session = e.open(Z).await;
    assert_eq!(session["findings"], json!([]), "{session}");

    assert!(d.remove(Z_WORD));
    e.sessions.set_words(&d.words());
    let session = e.open(Z).await;
    assert_eq!(
        session["findings"],
        expected("t01-unknown-word")["findings"],
        "the Spelling finding is back"
    );
    assert!(e.sent().is_empty());
}

// Bullet 9: `dictionary.json` round trips with an unknown field kept, in the file and in an
// entry, through an add and a remove.
#[test]
fn t09_dictionary_json_round_trips_with_unknown_fields_kept() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let original = json!({
        "version": 1,
        "entries": [
            {"term": "Redpen", "added": "2026-09-29", "note": "the app"},
            {"term": "Siobhán", "added": "2026-09-29"}
        ],
        "synced": {"with": "nothing yet"}
    });
    fs::write(
        dir.path().join("dictionary.json"),
        serde_json::to_vec_pretty(&original).expect("JSON serialises"),
    )
    .expect("the file is written");

    let mut d = load(dir.path());
    assert_eq!(
        entries(&d),
        [
            entry("Redpen", "2026-09-29"),
            entry("Siobhán", "2026-09-29")
        ]
    );
    save(&d, dir.path());
    assert_eq!(file_json(dir.path()), original, "saved as it was loaded");

    d.add(Z_WORD, "2026-09-30").expect("added");
    save(&d, dir.path());
    let mut wanted = original.clone();
    wanted["entries"]
        .as_array_mut()
        .expect("entries")
        .push(json!({"term": Z_WORD, "added": "2026-09-30"}));
    assert_eq!(file_json(dir.path()), wanted);

    assert!(d.remove("Siobhán"));
    save(&d, dir.path());
    wanted["entries"].as_array_mut().expect("entries").remove(1);
    assert_eq!(file_json(dir.path()), wanted);

    let again = load(dir.path());
    assert_eq!(
        entries(&again),
        [entry("Redpen", "2026-09-29"), entry(Z_WORD, "2026-09-30")]
    );
    assert_eq!(again.export(), "Redpen\nZorbleflax\n");
}

// Scope (the store): a missing file is an empty dictionary; the first save writes the format
// of docs/ARCHITECTURE.md §4, its example exactly; the write is atomic, so nothing but the file
// is left beside it.
#[test]
fn s_a_new_dictionary_is_saved_in_the_architecture_format() {
    assert_eq!(Dictionary::FILE, "dictionary.json");
    let dir = tempfile::tempdir().expect("a temporary folder");
    let config = dir.path().join("config");

    let mut d = load(&config);
    assert!(d.list().is_empty());
    assert!(d.words().is_empty());
    assert!(
        !config.join("dictionary.json").exists(),
        "loading writes nothing"
    );

    save(&d, &config);
    assert_eq!(file_json(&config), json!({"version": 1, "entries": []}));

    d.add("Redpen", "2026-09-29").expect("added");
    d.add("Siobhán", "2026-09-29").expect("added");
    save(&d, &config);
    assert_eq!(
        file_json(&config),
        json!({"version": 1, "entries": [
            {"term": "Redpen", "added": "2026-09-29"},
            {"term": "Siobhán", "added": "2026-09-29"}
        ]})
    );
    let names: Vec<String> = fs::read_dir(&config)
        .expect("the config folder")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["dictionary.json"], "no temporary file is left");
    assert_eq!(entries(&load(&config)), entries(&d));
}

// Design notes: a file whose `version` is above 1 loads read-only: every change answers
// `Newer`, and the file stays byte for byte what the newer Redpen wrote.
#[test]
fn e_a_newer_dictionary_is_read_only() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let path = dir.path().join("dictionary.json");
    let text = r#"{"version": 2, "entries": [{"term": "Redpen", "added": "2026-09-29", "tags": ["name"]}], "groups": []}"#;
    fs::write(&path, text).expect("the file is written");

    let mut d = load(dir.path());
    // Its words still count: the checker keeps knowing them.
    assert_eq!(d.words(), ["Redpen"]);

    assert_eq!(
        refused(d.add(Z_WORD, DAY), "an add to a newer dictionary"),
        is("Newer", MSG_NEWER)
    );
    assert!(matches!(d.add(Z_WORD, DAY), Err(DictError::Newer)));
    assert!(!d.remove("Redpen"), "a newer dictionary loses no word");
    let report = d.import("Kubernetes\nZorbleflax\n", DAY);
    assert_eq!(report.added, 0, "a newer dictionary gains no word");
    assert_eq!(terms(&d), ["Redpen"]);

    // Whatever `save` answers for it, the file is not rewritten.
    let _ = d.save(dir.path());
    assert_eq!(read(&path), text);
}

// Design notes: a dictionary that cannot be written answers `Io`, "The dictionary could not be
// saved." Here the config directory's place is taken by a file.
#[test]
fn e_a_dictionary_that_cannot_be_saved_says_so() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let blocked = dir.path().join("not-a-folder");
    fs::write(&blocked, "a file where the config folder would be").expect("the file is written");

    let mut d = Dictionary::new();
    d.add("Redpen", DAY).expect("added");
    match d.save(&blocked) {
        Ok(()) => panic!("the dictionary was saved into a file"),
        Err(e) => {
            assert!(matches!(e, DictError::Io(_)), "{e:?}");
            assert_eq!(e.kind(), "Io");
            assert_eq!(e.to_string(), MSG_IO);
            let value = api::error_json(&e);
            assert_eq!(kind_and_message(&value), is("Io", MSG_IO));
            // The interface gets the sentence, never a path of this computer.
            let dir_text = dir.path().to_string_lossy().into_owned();
            assert!(!value.to_string().contains(&dir_text), "{value}");
        }
    }
    assert_eq!(
        read(&blocked),
        "a file where the config folder would be",
        "the file in the way is untouched"
    );
}

// Design notes (Messages and kinds): every dictionary error is `{kind, message}` with exactly
// these sentences.
#[test]
fn e_dictionary_errors_have_their_kinds_and_messages() {
    let all = [
        (DictError::Duplicate, "Duplicate", MSG_DUPLICATE),
        (DictError::Empty, "Empty", MSG_EMPTY),
        (DictError::NotOneWord, "NotOneWord", MSG_NOT_ONE_WORD),
        (DictError::Newer, "Newer", MSG_NEWER),
        (DictError::Io("the disk is full".to_string()), "Io", MSG_IO),
    ];
    for (error, kind, message) in all {
        assert_eq!(error.kind(), kind);
        assert_eq!(error.to_string(), message);
        let value = api::error_json(&error);
        assert_eq!(kind_and_message(&value), is(kind, message));
    }
}
