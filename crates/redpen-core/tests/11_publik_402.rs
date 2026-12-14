//! Module 11 tests in the core (docs/modules/11-publik-sign-in-and-usage.md, Acceptance tests,
//! bullet 14): Publik's 402 flow in the errors of the one chat client and of the web search. A
//! 402 carries, besides `error.message` and `error.top_up_url`, the optional
//! `error.plan_embed_url`, `error.embed_url`, `error.why` and `error.features` (Scope 9), and
//! `AiError::NeedsCredit` and `SearchError::NeedsCredit` keep them (Interfaces), with only
//! `https` addresses kept. A test named `t14_…` covers bullet 14, `e_…` an error path of the
//! Scope the bullet leaves implicit.
//!
//! Expected values come from the spec (Scope 9, Interfaces), docs/PUBLIK-CONTRACT.md §8 and the
//! hand-written answers in tests/cases/11-publik-sign-in-and-usage/ (chat-402-plan,
//! search-402-plan) and tests/cases/03-publik/ (chat-402-claimed, search-402), whose invented
//! values are true by construction (tests/cases/11-publik-sign-in-and-usage/REFERENCE.md).
//! Nothing here is taken from Redpen's own output.
//!
//! Transport: `Script` answers each `METHOD path` from its own queue, in order, and keeps every
//! request; a request with no answer left fails as unrecorded, so a retry shows.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use redpen_core::clock::{FakeClock, FakeSleeper};
use redpen_core::net::{
    HttpRequest, HttpResponse, HttpTransport, TransportError, request_hash, request_path,
};
use redpen_core::provider::search::{SearchError, search_error};
use redpen_core::provider::{
    AiClient, AiError, CachePolicy, ChatCall, Feature, Message, NoopStatusSink, ProviderKind,
    ResolvedProvider, SecretString, map_publik_error,
};
use redpen_core::store::Db;
use serde_json::{Value, json};

/// The fake publik API key of contract test 16.
const KEY: &str = "pk_live_a";
const PUBLIK_BASE: &str = "https://publikhq.com/api/v1";
const CHAT: &str = "POST /chat/completions";
/// 2026-09-21T14:13:20Z (tests/cases/02-provider-layer/REFERENCE.md).
const T0: i64 = 1_790_000_000_000;

// ---------------------------------------------------------------------------------------------
// Fake responses.

fn cases_dir(module: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/cases")
        .join(module)
}

/// A `*.fake.json` file of `module`: `{"about", "status", "headers", "body"}`.
fn fake_file(module: &str, name: &str) -> Value {
    let path = cases_dir(module).join(format!("{name}.fake.json"));
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} could not be read: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}.fake.json is not JSON: {e}"))
}

/// This module's fake answers.
fn ours(name: &str) -> Value {
    fake_file("11-publik-sign-in-and-usage", name)
}

/// Module 03's fake answers.
fn module_03(name: &str) -> Value {
    fake_file("03-publik", name)
}

/// The body of a fake file as the transport would hand it over.
fn body_bytes(file: &Value) -> Vec<u8> {
    serde_json::to_vec(&file["body"]).expect("a JSON value serialises")
}

/// A fake file's body with `error.<field>` replaced by `value` (or removed, for `null`).
fn with_error_field(file: &Value, field: &str, value: Value) -> Vec<u8> {
    let mut body = file["body"].clone();
    let error = body["error"].as_object_mut().expect("an error object");
    if value.is_null() {
        error.remove(field);
    } else {
        error.insert(field.to_string(), value);
    }
    serde_json::to_vec(&body).expect("a JSON value serialises")
}

fn error_text(file: &Value, field: &str) -> String {
    file["body"]["error"][field]
        .as_str()
        .unwrap_or_else(|| panic!("the fake has no error.{field}"))
        .to_string()
}

fn error_list(file: &Value, field: &str) -> Vec<String> {
    file["body"]["error"][field]
        .as_array()
        .unwrap_or_else(|| panic!("the fake has no error.{field} list"))
        .iter()
        .map(|v| v.as_str().expect("a feature is a string").to_string())
        .collect()
}

/// The response a fake file describes, header names lower-cased.
fn response(file: &Value) -> Result<HttpResponse, TransportError> {
    let status = file["status"]
        .as_u64()
        .and_then(|s| u16::try_from(s).ok())
        .expect("the fake has a status");
    let headers = file["headers"]
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(k, v)| {
                    let value = v.as_str().expect("a header value is a string");
                    (k.to_ascii_lowercase(), value.to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(HttpResponse {
        status,
        headers,
        body: body_bytes(file),
    })
}

/// The `NeedsCredit` a 402 fake file stands for, read field by field from the file: every
/// field of the spec's Scope 9 that the file carries.
fn expected_needs_credit(file: &Value) -> AiError {
    AiError::NeedsCredit {
        message: error_text(file, "message"),
        top_up_url: Some(error_text(file, "top_up_url")),
        plan_embed_url: Some(error_text(file, "plan_embed_url")),
        embed_url: Some(error_text(file, "embed_url")),
        why: Some(error_text(file, "why")),
        features: error_list(file, "features"),
    }
}

/// Every distinct `http://` or `https://` address among the string values of a JSON value.
fn urls(value: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut stack = vec![value];
    while let Some(v) = stack.pop() {
        match v {
            Value::String(s) if s.starts_with("http://") || s.starts_with("https://") => {
                out.insert(s.clone());
            }
            Value::Array(items) => stack.extend(items),
            Value::Object(map) => stack.extend(map.values()),
            _ => {}
        }
    }
    out
}

/// Every string value of a JSON value.
fn strings(value: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut stack = vec![value];
    while let Some(v) = stack.pop() {
        match v {
            Value::String(s) => {
                out.insert(s.clone());
            }
            Value::Array(items) => stack.extend(items),
            Value::Object(map) => stack.extend(map.values()),
            _ => {}
        }
    }
    out
}

/// The keys of a serialised error, sorted.
fn keys(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .expect("an error serialises as an object")
        .keys()
        .cloned()
        .collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------------------------------------
// A scripted transport and the one client.

type Reply = Result<HttpResponse, TransportError>;

#[derive(Default)]
struct Script {
    answers: Mutex<HashMap<String, VecDeque<Reply>>>,
    seen: Mutex<Vec<HttpRequest>>,
}

impl Script {
    fn on(self, route: &str, replies: impl IntoIterator<Item = Reply>) -> Self {
        self.answers
            .lock()
            .expect("answers are not poisoned")
            .entry(route.to_string())
            .or_default()
            .extend(replies);
        self
    }

    fn requests(&self) -> Vec<HttpRequest> {
        self.seen.lock().expect("log is not poisoned").clone()
    }
}

#[async_trait::async_trait]
impl HttpTransport for Script {
    async fn send(&self, req: HttpRequest) -> Reply {
        self.seen
            .lock()
            .expect("log is not poisoned")
            .push(req.clone());
        let path = request_path(&req.url);
        let route = format!("{} {path}", req.method);
        let next = self
            .answers
            .lock()
            .expect("answers are not poisoned")
            .get_mut(&route)
            .and_then(VecDeque::pop_front);
        next.unwrap_or_else(|| {
            Err(TransportError::Unrecorded {
                hash: request_hash(&req),
                path,
            })
        })
    }
}

fn client(t: Arc<Script>) -> (AiClient, Db) {
    let db = Db::open_in_memory().expect("an in-memory redpen.db");
    let client = AiClient::new(
        t,
        db.clone(),
        Arc::new(FakeClock::at(T0)),
        Arc::new(FakeSleeper::new()),
        Arc::new(NoopStatusSink),
    );
    (client, db)
}

fn publik() -> ResolvedProvider {
    ResolvedProvider {
        kind: ProviderKind::Publik,
        base_url: PUBLIK_BASE.to_string(),
        key: Some(SecretString::from(KEY.to_string())),
        chat_model: "publik-fast".to_string(),
    }
}

/// A Fix grammar call, as module 03's tests make it.
fn call() -> ChatCall {
    let text = "Their going to the libary.";
    ChatCall {
        feature: Feature::FixGrammar,
        prompt_id: "fix-grammar",
        prompt_version: 1,
        messages: vec![
            Message::system("You correct grammar and spelling."),
            Message::user(text),
        ],
        max_tokens: 256,
        temperature: 0.0,
        timeout: Duration::from_secs(30),
        cache_input: json!({"text": text, "dialect": "british"}),
        cache: CachePolicy::Disk,
        validation_retry: 0,
    }
}

// ---------------------------------------------------------------------------------------------
// Bullet 14: chat.

// Bullet 14: a 402 whose body carries plan_embed_url, embed_url, why and features maps to
// NeedsCredit with each of them, its message and its top_up_url.
#[test]
fn t14_a_402_with_the_plan_fields_maps_to_needs_credit_with_them() {
    let file = ours("chat-402-plan");
    assert_eq!(file["status"], 402);
    let err = map_publik_error(402, &body_bytes(&file));
    assert_eq!(err, expected_needs_credit(&file));
    assert_eq!(err.kind(), "NeedsCredit");
    // The message the interface shows is still publik's own.
    assert_eq!(err.to_string(), error_text(&file, "message"));
}

// Bullet 14: through the one chat client, the same 402 gives the same error, after one request
// (invariant 9), and nothing is cached, so the same input is sent again.
#[tokio::test]
async fn t14_the_chat_client_hands_the_plan_fields_on_after_one_request() {
    let file = ours("chat-402-plan");
    let t = Arc::new(Script::default().on(CHAT, [response(&file), response(&file)]));
    let (client, db) = client(t.clone());
    let err = client
        .chat(&publik(), call())
        .await
        .expect_err("a 402 is an error");
    assert_eq!(err, expected_needs_credit(&file));
    assert_eq!(t.requests().len(), 1, "one request, never retried");
    assert_eq!(
        db.cache_len().expect("ai_cache"),
        0,
        "a 402 is never cached"
    );
    let again = client
        .chat(&publik(), call())
        .await
        .expect_err("still a 402");
    assert_eq!(again, expected_needs_credit(&file));
    assert_eq!(t.requests().len(), 2, "nothing was cached");
}

// Bullet 14 (Interfaces): the error's JSON adds plan_embed_url, embed_url, why and features to
// {kind, message, top_up_url} when they are present, each with its value.
#[test]
fn t14_the_json_carries_the_plan_fields_when_present() {
    let file = ours("chat-402-plan");
    let json = map_publik_error(402, &body_bytes(&file)).to_json();
    assert_eq!(json["kind"], "NeedsCredit");
    assert_eq!(json["message"], error_text(&file, "message"));
    assert_eq!(json["top_up_url"], error_text(&file, "top_up_url"));
    assert_eq!(json["plan_embed_url"], error_text(&file, "plan_embed_url"));
    assert_eq!(json["embed_url"], error_text(&file, "embed_url"));
    assert_eq!(json["why"], error_text(&file, "why"));
    assert_eq!(json["features"], json!(error_list(&file, "features")));
    // The wallet's links in the same body never reach the error.
    assert_eq!(
        urls(&json),
        set(&[
            "https://publikhq.com/account/add-credit?app=redpen",
            "https://publikhq.com/embed/plan/fake-plan-ticket",
            "https://publikhq.com/embed/sign-in/fake-402-ticket",
        ])
    );
}

// Bullet 14: a plan address that is not https (plain http, a script, a file, a custom scheme, no
// host) is dropped; the rest of the error stays.
#[test]
fn t14_a_plan_address_that_is_not_https_is_dropped() {
    let file = ours("chat-402-plan");
    for bad in [
        "http://publikhq.com/embed/plan/fake-plan-ticket",
        "javascript:alert(1)",
        "file:///c/embed/plan",
        "redpen://embed/plan",
        "https://",
        "https://publikhq.com/embed/plan/a b",
    ] {
        let err = map_publik_error(402, &with_error_field(&file, "plan_embed_url", json!(bad)));
        let AiError::NeedsCredit {
            plan_embed_url,
            embed_url,
            top_up_url,
            message,
            ..
        } = &err
        else {
            panic!("{bad}: expected NeedsCredit, got {err:?}");
        };
        assert_eq!(plan_embed_url, &None, "{bad}");
        assert_eq!(
            embed_url.as_deref(),
            Some("https://publikhq.com/embed/sign-in/fake-402-ticket"),
            "{bad}"
        );
        assert_eq!(
            top_up_url.as_deref(),
            Some(error_text(&file, "top_up_url").as_str())
        );
        assert_eq!(message, &error_text(&file, "message"));
        assert!(
            err.to_json()
                .get("plan_embed_url")
                .is_none_or(Value::is_null),
            "{bad}: {}",
            err.to_json()
        );
        assert!(
            !strings(&err.to_json()).contains(bad),
            "{bad} reached the JSON"
        );

        // The same for the sign-in address.
        let err = map_publik_error(402, &with_error_field(&file, "embed_url", json!(bad)));
        let AiError::NeedsCredit {
            plan_embed_url,
            embed_url,
            ..
        } = &err
        else {
            panic!("{bad}: expected NeedsCredit, got {err:?}");
        };
        assert_eq!(embed_url, &None, "{bad}");
        assert_eq!(
            plan_embed_url.as_deref(),
            Some("https://publikhq.com/embed/plan/fake-plan-ticket"),
            "{bad}"
        );
    }
}

// Bullet 14: a 402 with neither address (module 03's answer) keeps the single top_up_url link:
// no plan address, no sign-in address, no why, no features, and no new key in its JSON.
#[test]
fn t14_a_402_with_neither_address_keeps_the_single_top_up_link() {
    for name in ["chat-402-claimed", "chat-402-anonymous"] {
        let file = module_03(name);
        let err = map_publik_error(402, &body_bytes(&file));
        assert_eq!(
            err,
            AiError::NeedsCredit {
                message: error_text(&file, "message"),
                top_up_url: Some(error_text(&file, "top_up_url")),
                plan_embed_url: None,
                embed_url: None,
                why: None,
                features: Vec::new(),
            },
            "{name}"
        );
        let json = err.to_json();
        assert_eq!(
            keys(&json),
            set(&["kind", "message", "top_up_url"]),
            "{name}: {json}"
        );
        assert_eq!(
            urls(&json),
            set(&[&error_text(&file, "top_up_url")]),
            "{name}"
        );
    }
}

// Error path (Scope 9): why and features are kept each when present; without features the why
// is still kept, and an empty list adds no key.
#[test]
fn e_why_and_features_are_kept_each_when_present() {
    let file = ours("chat-402-plan");
    let err = map_publik_error(402, &with_error_field(&file, "features", Value::Null));
    let AiError::NeedsCredit { why, features, .. } = &err else {
        panic!("expected NeedsCredit, got {err:?}");
    };
    assert_eq!(why.as_deref(), Some(error_text(&file, "why").as_str()));
    assert!(features.is_empty());
    let json = err.to_json();
    assert!(json.get("features").is_none(), "{json}");
    assert_eq!(json["why"], error_text(&file, "why"));

    let err = map_publik_error(402, &with_error_field(&file, "why", Value::Null));
    let AiError::NeedsCredit { why, features, .. } = &err else {
        panic!("expected NeedsCredit, got {err:?}");
    };
    assert_eq!(why, &None);
    assert_eq!(features, &error_list(&file, "features"));
    assert!(err.to_json().get("why").is_none(), "{}", err.to_json());
}

// ---------------------------------------------------------------------------------------------
// Bullet 14: web search.

/// The search `NeedsCredit` a 402 fake file stands for.
fn expected_search_needs_credit(file: &Value) -> SearchError {
    SearchError::NeedsCredit {
        message: error_text(file, "message"),
        top_up_url: Some(error_text(file, "top_up_url")),
        plan_embed_url: Some(error_text(file, "plan_embed_url")),
        embed_url: Some(error_text(file, "embed_url")),
        why: Some(error_text(file, "why")),
        features: error_list(file, "features"),
    }
}

// Bullet 14: a search 402 maps the same: NeedsCredit with the plan fields, its JSON carrying
// them.
#[test]
fn t14_a_search_402_with_the_plan_fields_maps_the_same() {
    let file = ours("search-402-plan");
    let err = search_error(402, &body_bytes(&file));
    assert_eq!(err, expected_search_needs_credit(&file));
    assert_eq!(err.kind(), "NeedsCredit");
    let json = err.to_json();
    assert_eq!(json["kind"], "NeedsCredit");
    assert_eq!(json["message"], error_text(&file, "message"));
    assert_eq!(json["top_up_url"], error_text(&file, "top_up_url"));
    assert_eq!(json["plan_embed_url"], error_text(&file, "plan_embed_url"));
    assert_eq!(json["embed_url"], error_text(&file, "embed_url"));
    assert_eq!(json["why"], error_text(&file, "why"));
    assert_eq!(json["features"], json!(error_list(&file, "features")));
}

// Bullet 14: a search 402's plan address that is not https is dropped, as for chat.
#[test]
fn t14_a_search_plan_address_that_is_not_https_is_dropped() {
    let file = ours("search-402-plan");
    let bad = "http://publikhq.com/embed/plan/fake-search-plan-ticket";
    let err = search_error(402, &with_error_field(&file, "plan_embed_url", json!(bad)));
    let SearchError::NeedsCredit {
        plan_embed_url,
        embed_url,
        ..
    } = &err
    else {
        panic!("expected NeedsCredit, got {err:?}");
    };
    assert_eq!(plan_embed_url, &None);
    assert_eq!(
        embed_url.as_deref(),
        Some("https://publikhq.com/embed/sign-in/fake-search-ticket")
    );
    assert!(!strings(&err.to_json()).contains(bad));
}

// Bullet 14: a search 402 with neither address keeps the single top_up_url link, and its JSON
// adds no new key.
#[test]
fn t14_a_search_402_with_neither_address_keeps_the_single_link() {
    let file = module_03("search-402");
    let err = search_error(402, &body_bytes(&file));
    assert_eq!(
        err,
        SearchError::NeedsCredit {
            message: error_text(&file, "message"),
            top_up_url: Some(error_text(&file, "top_up_url")),
            plan_embed_url: None,
            embed_url: None,
            why: None,
            features: Vec::new(),
        }
    );
    let json = err.to_json();
    assert_eq!(
        keys(&json),
        set(&["kind", "message", "top_up_url"]),
        "{json}"
    );
    assert_eq!(urls(&json), set(&[&error_text(&file, "top_up_url")]));
}
