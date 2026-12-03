//! `redpen plagiarism (--plan-only | --provider fake|publik-env|own-key-env [--recording R])
//! [--style S] [--accessed YYYY-MM-DD] FILE` (docs/modules/09-plagiarism-check.md, Scope 15): the
//! plagiarism check of the file's text, exactly as the popup runs it.
//!
//! - `--plan-only` prints `{"plan": …}`: the sentences, the phrase of each one that would be
//!   searched and why the others would not. Nothing is sent.
//! - With a provider it prints `{"plan": …, "report": …}` on one line. `fake` answers as publik
//!   API from the recording (and fails on any request the recording does not hold, exit 3);
//!   `publik-env` reads `PUBLIK_API_KEY` and `PUBLIK_API_BASE_URL`; `own-key-env` reads the Brave
//!   Search API key from `REDPEN_SEARCH_KEY`. With `--recording R` every provider answers from
//!   that file and nothing reaches the network.
//! - With `--style S` (`apa7`, `mla9` or `chicago18`) every source also carries its `citation`,
//!   accessed on `--accessed` (today when it is left out).
//!
//! A selection under 40 or over 1,500 words prints `{"error": {"kind", "message"}}` and exits 1.
//! A search error is part of the report (`stop`), as in the popup. The cache and the usage
//! counts are an in-memory database; the command line never provisions publik API.

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use redpen_core::clock::{SystemClock, TokioSleeper};
use redpen_core::flow::plagiarism::{Check, no_progress, run as run_check};
use redpen_core::net::{FakeTransport, HttpTransport, ReqwestTransport};
use redpen_core::plagiarism::{
    CitationStyle, Date, PlagiarismError, PlagiarismPlan, PlagiarismReport, cite, plan,
};
use redpen_core::provider::search::SearchResult;
use redpen_core::provider::{
    AiClient, BraveSearch, NoopStatusSink, PublikSearch, ResolvedProvider, SearchProvider,
    SecretString,
};
use redpen_core::store::Db;
use serde::Serialize;
use serde_json::{Value, json};

use super::{AI_ERROR, Failure, GATE_FAILED, fail, print, read_text};
use crate::providers::{PUBLIK_BASE_URL, PUBLIK_BASE_URL_VAR, PUBLIK_KEY_VAR};

/// The environment variable of `--provider own-key-env`: the Brave Search API key.
pub const SEARCH_KEY_VAR: &str = "REDPEN_SEARCH_KEY";

/// A `--provider` value of `plagiarism` and `eval-plagiarism`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchArg {
    Fake,
    PublikEnv,
    OwnKeyEnv,
}

impl SearchArg {
    pub fn parse(value: &str) -> Result<Self, Failure> {
        match value {
            "fake" => Ok(SearchArg::Fake),
            "publik-env" => Ok(SearchArg::PublikEnv),
            "own-key-env" => Ok(SearchArg::OwnKeyEnv),
            other => Err(Failure::usage(format!(
                "Unknown search provider \"{other}\". Use fake, publik-env or own-key-env."
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SearchArg::Fake => "fake",
            SearchArg::PublikEnv => "publik-env",
            SearchArg::OwnKeyEnv => "own-key-env",
        }
    }
}

/// A `--style` value: the names `settings.json` holds.
pub fn parse_style(value: &str) -> Result<CitationStyle, Failure> {
    serde_json::from_value(Value::from(value)).map_err(|_| {
        Failure::usage(format!(
            "Unknown citation style \"{value}\". Use apa7, mla9 or chicago18."
        ))
    })
}

/// The search provider for `arg`, over the recording when one is given, and the transport it
/// sends through.
pub fn search_setup(
    arg: SearchArg,
    recording: Option<&str>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Box<dyn SearchProvider>, Failure> {
    let var = |name: &str| env(name).filter(|v| !v.trim().is_empty());
    // The keys are read before the transport is made, so a missing one sends nothing.
    let publik_key = match arg {
        SearchArg::PublikEnv => Some(var(PUBLIK_KEY_VAR).ok_or_else(|| {
            Failure::usage(format!("--provider publik-env needs {PUBLIK_KEY_VAR}."))
        })?),
        _ => None,
    };
    let search_key = match arg {
        SearchArg::OwnKeyEnv => Some(var(SEARCH_KEY_VAR).ok_or_else(|| {
            Failure::usage(format!("--provider own-key-env needs {SEARCH_KEY_VAR}."))
        })?),
        _ => None,
    };
    let transport: Arc<dyn HttpTransport> = match recording {
        Some(path) => Arc::new(
            FakeTransport::from_file(std::path::Path::new(path))
                .map_err(|e| Failure::usage(e.to_string()))?,
        ),
        None if arg == SearchArg::Fake => Arc::new(FakeTransport::scripted(Vec::new())),
        None => Arc::new(ReqwestTransport::new().map_err(|e| Failure::usage(e.to_string()))?),
    };
    Ok(match arg {
        // The fake provider stands in for publik API: a recording holds `POST /search` bodies.
        SearchArg::Fake => Box::new(PublikSearch::new(
            transport,
            ResolvedProvider::FAKE_BASE_URL,
            SecretString::from("fake"),
        )),
        SearchArg::PublikEnv => {
            let base_url = var(PUBLIK_BASE_URL_VAR).unwrap_or_else(|| PUBLIK_BASE_URL.to_string());
            Box::new(PublikSearch::new(
                transport,
                base_url.trim().to_string(),
                SecretString::from(publik_key.unwrap_or_default().trim()),
            ))
        }
        SearchArg::OwnKeyEnv => Box::new(BraveSearch::new(
            transport,
            SecretString::from(search_key.unwrap_or_default().trim()),
            Arc::new(TokioSleeper),
        )),
    })
}

/// A client that keeps the search cache and the usage counts in memory.
pub fn memory_client() -> Result<AiClient, Failure> {
    let db = Db::open_in_memory().map_err(|e| Failure::usage(e.to_string()))?;
    // The client's own transport is never used: searches go through the search provider.
    Ok(AiClient::new(
        Arc::new(FakeTransport::scripted(Vec::new())),
        db,
        Arc::new(SystemClock),
        Arc::new(TokioSleeper),
        Arc::new(NoopStatusSink),
    ))
}

#[derive(Debug, PartialEq, Eq)]
struct Opts {
    plan_only: bool,
    provider: Option<SearchArg>,
    recording: Option<String>,
    style: Option<CitationStyle>,
    accessed: Option<Date>,
    file: String,
}

fn parse(args: &[String]) -> Result<Opts, Failure> {
    let mut plan_only = false;
    let mut provider = None;
    let mut recording = None;
    let mut style = None;
    let mut accessed = None;
    let mut file = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .ok_or_else(|| Failure::usage(format!("{flag} needs a value. Run redpen --help.")))
        };
        match arg.as_str() {
            "--plan-only" => plan_only = true,
            "--provider" => provider = Some(SearchArg::parse(value("--provider")?)?),
            "--recording" => recording = Some(value("--recording")?.clone()),
            "--style" => style = Some(parse_style(value("--style")?)?),
            "--accessed" => {
                let day = value("--accessed")?;
                accessed = Some(Date::parse(day).ok_or_else(|| {
                    Failure::usage(format!("--accessed takes a date as YYYY-MM-DD, not {day}."))
                })?);
            }
            other if other.starts_with('-') && other != "-" => {
                return Err(Failure::usage(format!(
                    "unknown argument {other}. Run redpen --help."
                )));
            }
            path if file.is_none() => file = Some(path.to_string()),
            extra => {
                return Err(Failure::usage(format!(
                    "unknown argument {extra}. Run redpen --help."
                )));
            }
        }
    }
    if plan_only == provider.is_some() {
        return Err(Failure::usage(
            "plagiarism needs --plan-only or --provider, not both. Run redpen --help.",
        ));
    }
    let file = file.ok_or_else(|| Failure::usage("plagiarism needs a FILE. Run redpen --help."))?;
    Ok(Opts {
        plan_only,
        provider,
        recording,
        style,
        accessed,
        file,
    })
}

/// `TooFew` or `TooMany`: `{"error": {"kind", "message"}}` on standard output, the message on
/// standard error, exit 1.
fn refused(e: &PlagiarismError, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    print(
        &json!({"error": {"kind": e.kind(), "message": e.to_string()}}),
        out,
    );
    let _ = writeln!(err, "error: {e}");
    GATE_FAILED
}

/// The report as JSON, each source with its `citation` in `style` when one is asked for.
fn report_json(report: &PlagiarismReport, style: Option<CitationStyle>, accessed: Date) -> Value {
    let mut value = serde_json::to_value(report).expect("a report serialises");
    let Some(style) = style else {
        return value;
    };
    for (sentence, shown) in report
        .sentences
        .iter()
        .zip(value["sentences"].as_array_mut().into_iter().flatten())
    {
        for (source, shown) in sentence
            .sources
            .iter()
            .zip(shown["sources"].as_array_mut().into_iter().flatten())
        {
            let result = SearchResult {
                url: source.url.clone(),
                title: source.title.clone(),
                snippet: String::new(),
                site: source.site.clone(),
                age: source.age.clone(),
            };
            shown["citation"] = Value::from(cite(&result, style, accessed));
        }
    }
    value
}

#[derive(Serialize)]
struct PlanOnly<'a> {
    plan: &'a PlagiarismPlan,
}

pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    run_with_env(args, out, err, |name| std::env::var(name).ok())
}

fn run_with_env(
    args: &[String],
    out: &mut dyn Write,
    err: &mut dyn Write,
    env: impl Fn(&str) -> Option<String>,
) -> i32 {
    let opts = match parse(args) {
        Ok(opts) => opts,
        Err(failure) => return fail(failure, err),
    };
    let text = match read_text(&opts.file) {
        Ok(text) => text,
        Err(failure) => return fail(failure, err),
    };
    let planned = match plan(&text) {
        Ok(planned) => planned,
        Err(e) => return refused(&e, out, err),
    };
    let Some(arg) = opts.provider else {
        return print(&PlanOnly { plan: &planned }, out);
    };
    let provider = match search_setup(arg, opts.recording.as_deref(), env) {
        Ok(provider) => provider,
        Err(failure) => return fail(failure, err),
    };
    let client = match memory_client() {
        Ok(client) => client,
        Err(failure) => return fail(failure, err),
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => return fail(Failure::usage(format!("could not start: {e}")), err),
    };
    let cancel = AtomicBool::new(false);
    let check = Check {
        provider: provider.as_ref(),
        store: &client,
        progress: &no_progress,
        cancel: &cancel,
    };
    let report = match runtime.block_on(run_check(&text, &check)) {
        Ok(report) => report,
        Err(e) => return refused(&e, out, err),
    };
    let accessed = opts
        .accessed
        .or_else(|| Date::parse(&client.today()))
        .unwrap_or(Date {
            year: 1970,
            month: 1,
            day: 1,
        });
    print(
        &json!({"plan": planned, "report": report_json(&report, opts.style, accessed)}),
        out,
    );
    // A request the recording does not hold is a failure of the run, not a finding.
    match report.stop.as_ref().map(|s| s.message.as_str()) {
        Some(message) if message.contains("Unrecorded request") => {
            let _ = writeln!(err, "error: {message}");
            AI_ERROR
        }
        _ => super::OK,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redpen_core::net::{FakeEntry, HttpRequest, Recording};

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|a| a.to_string()).collect()
    }

    fn run_capturing(list: &[&str]) -> (i32, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_with_env(&args(list), &mut out, &mut err, |_| None);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    /// Sentence `i`: eight words no other sentence has.
    fn sentence(i: usize) -> String {
        format!("Reef{i} a{i} b{i} c{i} d{i} e{i} f{i} g{i}.")
    }

    fn query(i: usize) -> String {
        format!("\"{}\"", sentence(i).trim_end_matches('.'))
    }

    fn text(n: usize) -> String {
        (0..n).map(sentence).collect::<Vec<_>>().join(" ")
    }

    fn write(dir: &tempfile::TempDir, name: &str, content: &str) -> String {
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        path.to_str().unwrap().to_string()
    }

    /// A recording answering sentence `i` of `0..n` with a copy of it on an invented page.
    fn recording(dir: &tempfile::TempDir, n: usize) -> String {
        let entries: Vec<FakeEntry> = (0..n)
            .map(|i| {
                let req = HttpRequest::post_json(
                    "http://fake.invalid/v1/search",
                    json!({"q": query(i), "count": 5}),
                );
                FakeEntry::reply(
                    &req,
                    200,
                    json!({"results": [{"url": format!("https://www.example.org/reefs/{i}"),
                        "title": "Are reefs dying?", "snippet": sentence(i),
                        "site": "www.example.org", "age": "2026-09-30"}],
                        "charge_micros": 10000}),
                )
            })
            .collect();
        let text = serde_json::to_string(&Recording::new(entries)).unwrap();
        write(dir, "recording.json", &text)
    }

    #[test]
    fn plan_only_prints_the_plan_and_sends_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(&dir, "in.txt", &text(6));
        let (code, out, err) = run_capturing(&["--plan-only", &file]);
        assert_eq!((code, err.as_str()), (0, ""));
        let value: Value = serde_json::from_str(&out).unwrap();
        assert!(value.get("report").is_none());
        let sentences = value["plan"]["sentences"].as_array().unwrap();
        assert_eq!(sentences.len(), 6);
        assert_eq!(sentences[0]["state"]["state"], "search");
        assert_eq!(sentences[0]["state"]["query"], query(0));
        assert_eq!(sentences[0]["words"], 8);
        assert_eq!(value["plan"]["not_searched"], 0);
        assert!(out.ends_with("}\n") && out.lines().count() == 1);
    }

    #[test]
    fn too_few_words_exit_1_with_the_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(&dir, "in.txt", &text(2));
        let (code, out, err) = run_capturing(&["--plan-only", &file]);
        assert_eq!(code, 1);
        let message = "Select at least 40 words for a plagiarism check (this selection has 16).";
        assert_eq!(
            serde_json::from_str::<Value>(&out).unwrap(),
            json!({"error": {"kind": "TooFew", "message": message}})
        );
        assert_eq!(err, format!("error: {message}\n"));
    }

    #[test]
    fn a_recorded_check_prints_the_plan_and_the_report_with_citations() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(&dir, "in.txt", &text(6));
        let rec = recording(&dir, 6);
        let (code, out, err) = run_capturing(&[
            "--provider",
            "fake",
            "--recording",
            &rec,
            "--style",
            "mla9",
            "--accessed",
            "2026-10-26",
            &file,
        ]);
        assert_eq!(code, 0, "{err}");
        let value: Value = serde_json::from_str(&out).unwrap();
        let report = &value["report"];
        assert_eq!(
            report["summary"],
            "Found on the web: 6 of 6 checked sentences · Similar text: 0"
        );
        assert_eq!(
            report["provider_line"],
            "Searched with publik API · 6 searches · $0.06"
        );
        assert_eq!(report["provider"], "publik");
        assert_eq!(report["charge_micros"], 60_000);
        assert_eq!(report["stop"], Value::Null);
        let source = &report["sentences"][1]["sources"][0];
        assert_eq!(source["result_id"], "p2");
        assert_eq!(source["strength_permille"], 1000);
        assert_eq!(
            source["citation"],
            "\"Are reefs dying?\" example.org, 30 Sept. 2026, www.example.org/reefs/1. Accessed 26 Oct. 2026."
        );
        assert_eq!(value["plan"]["sentences"].as_array().unwrap().len(), 6);

        // Without --style there is no citation.
        let (_, out, _) = run_capturing(&["--provider", "fake", "--recording", &rec, &file]);
        let value: Value = serde_json::from_str(&out).unwrap();
        assert!(
            value["report"]["sentences"][0]["sources"][0]
                .get("citation")
                .is_none()
        );
    }

    #[test]
    fn a_request_the_recording_does_not_hold_fails_the_run() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(&dir, "in.txt", &text(6));
        let rec = recording(&dir, 2);
        let (code, out, err) = run_capturing(&["--provider", "fake", "--recording", &rec, &file]);
        assert_eq!(code, 3);
        let value: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(value["report"]["stopped_after"], 2);
        assert!(err.contains("Unrecorded request"), "{err}");
    }

    #[test]
    fn usage_errors_say_what_to_do() {
        let fails = |list: &[&str]| {
            let (code, out, err) = run_capturing(list);
            assert_eq!(code, 2, "{list:?}");
            assert!(out.is_empty());
            err
        };
        assert_eq!(
            fails(&["in.txt"]),
            "error: plagiarism needs --plan-only or --provider, not both. Run redpen --help.\n"
        );
        assert_eq!(
            fails(&["--plan-only", "--provider", "fake", "in.txt"]),
            "error: plagiarism needs --plan-only or --provider, not both. Run redpen --help.\n"
        );
        assert_eq!(
            fails(&["--plan-only"]),
            "error: plagiarism needs a FILE. Run redpen --help.\n"
        );
        assert_eq!(
            fails(&["--provider", "local", "in.txt"]),
            "error: Unknown search provider \"local\". Use fake, publik-env or own-key-env.\n"
        );
        assert_eq!(
            fails(&["--plan-only", "--style", "harvard", "in.txt"]),
            "error: Unknown citation style \"harvard\". Use apa7, mla9 or chicago18.\n"
        );
        assert_eq!(
            fails(&["--plan-only", "--accessed", "today", "in.txt"]),
            "error: --accessed takes a date as YYYY-MM-DD, not today.\n"
        );
    }

    #[test]
    fn the_environment_providers_need_their_keys_and_never_print_them() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(&dir, "in.txt", &text(6));
        for (provider, message) in [
            (
                "publik-env",
                "error: --provider publik-env needs PUBLIK_API_KEY.\n",
            ),
            (
                "own-key-env",
                "error: --provider own-key-env needs REDPEN_SEARCH_KEY.\n",
            ),
        ] {
            let (code, _, err) = run_capturing(&["--provider", provider, &file]);
            assert_eq!((code, err.as_str()), (2, message));
        }
        // With its key and a recording, the own key answers from the recording.
        let rec = write(
            &dir,
            "empty.json",
            &serde_json::to_string(&Recording::new(Vec::new())).unwrap(),
        );
        let list = args(&["--provider", "own-key-env", "--recording", &rec, &file]);
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_with_env(&list, &mut out, &mut err, |name| {
            (name == SEARCH_KEY_VAR).then(|| "test-search-key-b".to_string())
        });
        let said = format!(
            "{}{}",
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap()
        );
        assert_eq!(code, 3, "{said}");
        assert!(said.contains("\"provider\":\"own_key\""), "{said}");
        assert!(!said.contains("test-search-key-b"), "{said}");
    }
}
