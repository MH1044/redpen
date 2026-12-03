//! `redpen eval-plagiarism [--provider P] [--recording R] CORPUS`: the measurement behind the
//! `eval-plagiarism` gate (docs/TESTING.md §4), which `scripts/gates.sh eval-plagiarism` runs
//! on `tests/cases/09-plagiarism-check/corpus/essays.jsonl`. It spends money on publik API (one
//! cent a search, at most eight searches an essay), so it is the maintainer's to run.
//!
//! CORPUS is a JSON-lines file with one essay per line: `{"id": "e01", "sentences": [{"text":
//! "…", "copied": true}, {"text": "…", "copied": false}]}`. A copied sentence is quoted from a
//! public-domain work; an original one was written for the repository. The essay that is
//! checked is its sentences joined by single spaces, and each sentence of the plan is matched
//! to the corpus sentence it starts in.
//!
//! - **Copied found**: of the copied sentences that were searched, the share labelled Found on
//!   the web or Similar text; at least 80%.
//! - **Original flagged**: of the original sentences that were searched, the share labelled at
//!   all; at most 10%.
//!
//! Before anything is sent it prints the number of searches and the cost at most, and asks
//! `Send them? [y/N]`; anything but `y` or `yes` sends nothing and exits 0. After the first
//! essay it prints what its first search cost. A check that stops (a 402, no connection) stops
//! the run and the gate fails. It ends with one JSON line and exits 0 when both thresholds
//! hold, 1 when one does not. The thresholds are confirmed or set by the first run (module 09).
//! `--provider` is `publik-env` (the default) or `own-key-env`; `fake` serves tests. Every
//! comparison is in whole numbers.

use std::io::{BufRead, Write};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use redpen_core::flow::plagiarism::{Check, no_progress, run as run_check};
use redpen_core::plagiarism::{MAX_SEARCHES, SentenceState};
use redpen_core::provider::{SearchError, SearchKind, SearchOutcome, SearchProvider};
use serde::Serialize;
use serde_json::Value;

use super::plagiarism::{SearchArg, memory_client, search_setup};
use super::{Failure, GATE_FAILED, OK, fail, print, read_text};

/// At least this share of the searched copied sentences must be labelled, in per cent.
pub const COPIED_LIMIT_PERCENT: usize = 80;
/// At most this share of the searched original sentences may be labelled, in per cent.
pub const ORIGINAL_LIMIT_PERCENT: usize = 10;
/// One search on publik API, in micro-dollars (docs/PUBLIK-CONTRACT.md §6a).
const SEARCH_MICROS: u64 = 10_000;

/// One corpus essay: its text, and where each of its sentences starts and whether it is copied.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Essay {
    id: String,
    text: String,
    /// `(start byte, copied)` per corpus sentence, in order.
    marks: Vec<(usize, bool)>,
}

impl Essay {
    /// Whether the corpus sentence that byte `at` falls in is copied.
    fn copied_at(&self, at: usize) -> bool {
        self.marks
            .iter()
            .rev()
            .find(|(start, _)| *start <= at)
            .is_some_and(|(_, copied)| *copied)
    }
}

fn essays(path: &str) -> Result<Vec<Essay>, Failure> {
    let mut out = Vec::new();
    for (i, line) in read_text(path)?.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let bad = |what: &str| Failure::usage(format!("{path} line {}: {what}", i + 1));
        let value: Value = serde_json::from_str(line).map_err(|e| bad(&e.to_string()))?;
        let sentences = value["sentences"]
            .as_array()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| bad("an essay needs \"sentences\"."))?;
        let mut text = String::new();
        let mut marks = Vec::new();
        for s in sentences {
            let sentence = s["text"]
                .as_str()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or_else(|| bad("a sentence needs \"text\"."))?;
            let copied = s["copied"]
                .as_bool()
                .ok_or_else(|| bad("a sentence needs \"copied\": true or false."))?;
            if !text.is_empty() {
                text.push(' ');
            }
            marks.push((text.len(), copied));
            text.push_str(sentence);
        }
        out.push(Essay {
            id: value["id"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| format!("essay {}", out.len() + 1)),
            text,
            marks,
        });
    }
    if out.is_empty() {
        return Err(Failure::usage(format!("{path} holds no essay.")));
    }
    Ok(out)
}

#[derive(Debug, PartialEq, Eq)]
struct Opts {
    provider: SearchArg,
    recording: Option<String>,
    corpus: String,
}

fn parse(args: &[String]) -> Result<Opts, Failure> {
    let mut provider = SearchArg::PublikEnv;
    let mut recording = None;
    let mut corpus = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .ok_or_else(|| Failure::usage(format!("{flag} needs a value. Run redpen --help.")))
        };
        match arg.as_str() {
            "--provider" => provider = SearchArg::parse(value("--provider")?)?,
            "--recording" => recording = Some(value("--recording")?.clone()),
            other if other.starts_with('-') || corpus.is_some() => {
                return Err(Failure::usage(format!(
                    "unknown argument {other}. Run redpen --help."
                )));
            }
            file => corpus = Some(file.to_string()),
        }
    }
    let corpus = corpus
        .ok_or_else(|| Failure::usage("eval-plagiarism needs a CORPUS. Run redpen --help."))?;
    Ok(Opts {
        provider,
        recording,
        corpus,
    })
}

/// `$0.80` from micro-dollars: whole cents.
fn dollars(micros: u64) -> String {
    let cents = micros / 10_000;
    format!("${}.{:02}", cents / 100, cents % 100)
}

/// `n × 100 / d` with one decimal, rounded down; `0.0` for nothing.
fn percent(n: usize, d: usize) -> String {
    let tenths = (n * 1000).checked_div(d).unwrap_or(0);
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// The plan printed before the question.
fn question(provider: SearchArg, essays: usize) -> String {
    let searches = essays * MAX_SEARCHES;
    let cost = match provider {
        SearchArg::PublikEnv | SearchArg::Fake => format!(
            "at most {} on publik API at one cent a search",
            dollars(searches as u64 * SEARCH_MICROS)
        ),
        SearchArg::OwnKeyEnv => "billed by Brave Search to your own key".to_string(),
    };
    let plural = if essays == 1 { "" } else { "s" };
    format!(
        "eval-plagiarism: up to {searches} searches ({essays} essay{plural} × at most {MAX_SEARCHES}), {cost}.\nSend them? [y/N] "
    )
}

/// A provider that remembers what its first answered search charged.
struct FirstCharge<'a> {
    inner: &'a dyn SearchProvider,
    first: Mutex<Option<Option<u64>>>,
}

#[async_trait::async_trait]
impl SearchProvider for FirstCharge<'_> {
    async fn search(&self, q: &str, count: u8) -> Result<SearchOutcome, SearchError> {
        let outcome = self.inner.search(q, count).await;
        if let Ok(answer) = &outcome {
            self.first
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert(answer.charge_micros);
        }
        outcome
    }

    fn kind(&self) -> SearchKind {
        self.inner.kind()
    }
}

#[derive(Serialize)]
struct Share {
    searched: usize,
    labelled: usize,
    percent: String,
    limit_percent: usize,
}

#[derive(Serialize)]
struct Report {
    gate: &'static str,
    provider: &'static str,
    essays: usize,
    searches: u32,
    charge_micros: u64,
    copied_found: Share,
    original_flagged: Share,
    pass: bool,
}

pub fn run(
    args: &[String],
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    run_with_env(args, input, out, err, |name| std::env::var(name).ok())
}

fn run_with_env(
    args: &[String],
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
    env: impl Fn(&str) -> Option<String>,
) -> i32 {
    let opts = match parse(args) {
        Ok(opts) => opts,
        Err(failure) => return fail(failure, err),
    };
    let essays = match essays(&opts.corpus) {
        Ok(essays) => essays,
        Err(failure) => return fail(failure, err),
    };
    let _ = write!(out, "{}", question(opts.provider, essays.len()));
    let _ = out.flush();
    let mut answer = String::new();
    let _ = input.read_line(&mut answer);
    // End the question's line, so the report's JSON line starts on its own line even when the
    // answer came from a pipe.
    let _ = writeln!(out);
    if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        let _ = writeln!(out, "eval-plagiarism: nothing was sent.");
        return OK;
    }

    // Only now is the provider set up, so a declined run needs no key.
    let provider = match search_setup(opts.provider, opts.recording.as_deref(), env) {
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
    let counting = FirstCharge {
        inner: provider.as_ref(),
        first: Mutex::new(None),
    };
    let cancel = AtomicBool::new(false);
    let check = Check {
        provider: &counting,
        store: &client,
        progress: &no_progress,
        cancel: &cancel,
    };

    let (mut copied, mut copied_labelled) = (0, 0);
    let (mut original, mut original_labelled) = (0, 0);
    let mut searches = 0;
    let mut charge = 0;
    let mut stopped = None;
    let mut announced = false;
    for essay in &essays {
        let report = match runtime.block_on(run_check(&essay.text, &check)) {
            Ok(report) => report,
            Err(e) => {
                stopped = Some(format!("{}: {e}", essay.id));
                break;
            }
        };
        searches += report.searches;
        charge += report.charge_micros.unwrap_or(0);
        if !announced {
            let first = *counting.first.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(first) = first {
                announced = true;
                let _ = match first {
                    Some(m) => writeln!(
                        out,
                        "eval-plagiarism: the first search cost {} ({m} micro-dollars).",
                        dollars(m)
                    ),
                    None => writeln!(out, "eval-plagiarism: the first search reported no charge."),
                };
            }
        }
        for sentence in &report.sentences {
            if !sentence.searched || !matches!(sentence.state, SentenceState::Search { .. }) {
                continue;
            }
            let labelled = usize::from(sentence.label.is_some());
            if essay.copied_at(sentence.start) {
                copied += 1;
                copied_labelled += labelled;
            } else {
                original += 1;
                original_labelled += labelled;
            }
        }
        if let Some(stop) = &report.stop {
            stopped = Some(format!("{}: {}", essay.id, stop.message));
            break;
        }
    }
    if let Some(reason) = &stopped {
        let _ = writeln!(err, "eval-plagiarism: stopped at {reason}");
    }

    let copied_ok = copied > 0 && copied_labelled * 100 >= COPIED_LIMIT_PERCENT * copied;
    let original_ok = original_labelled * 100 <= ORIGINAL_LIMIT_PERCENT * original;
    let pass = stopped.is_none() && copied_ok && original_ok;
    let report = Report {
        gate: "eval-plagiarism",
        provider: opts.provider.as_str(),
        essays: essays.len(),
        searches,
        charge_micros: charge,
        copied_found: Share {
            searched: copied,
            labelled: copied_labelled,
            percent: percent(copied_labelled, copied),
            limit_percent: COPIED_LIMIT_PERCENT,
        },
        original_flagged: Share {
            searched: original,
            labelled: original_labelled,
            percent: percent(original_labelled, original),
            limit_percent: ORIGINAL_LIMIT_PERCENT,
        },
        pass,
    };
    let _ = writeln!(
        err,
        "eval-plagiarism: copied found {}% (at least {COPIED_LIMIT_PERCENT}%), original flagged {}% (at most {ORIGINAL_LIMIT_PERCENT}%), {} spent on {searches} searches",
        report.copied_found.percent,
        report.original_flagged.percent,
        dollars(charge),
    );
    print(&report, out);
    if pass { OK } else { GATE_FAILED }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redpen_core::net::{FakeEntry, HttpRequest, Recording};
    use serde_json::json;

    /// Sentence `i`: eight words no other sentence has.
    fn sentence(i: usize) -> String {
        format!("Reef{i} a{i} b{i} c{i} d{i} e{i} f{i} g{i}.")
    }

    fn query(i: usize) -> String {
        format!("\"{}\"", sentence(i).trim_end_matches('.'))
    }

    /// One essay of six sentences, the even ones copied.
    fn corpus(dir: &tempfile::TempDir) -> String {
        let sentences: Vec<Value> = (0..6)
            .map(|i| json!({"text": sentence(i), "copied": i % 2 == 0}))
            .collect();
        let path = dir.path().join("essays.jsonl");
        std::fs::write(
            &path,
            format!("{}\n\n", json!({"id": "e01", "sentences": sentences})),
        )
        .unwrap();
        path.to_str().unwrap().to_string()
    }

    /// Answers for the six searches: sentence `i` is found when `found(i)`.
    fn recording(dir: &tempfile::TempDir, found: impl Fn(usize) -> bool) -> String {
        let entries: Vec<FakeEntry> = (0..6)
            .map(|i| {
                let req = HttpRequest::post_json(
                    "http://fake.invalid/v1/search",
                    json!({"q": query(i), "count": 5}),
                );
                let results = if found(i) {
                    json!([{"url": format!("https://www.example.org/{i}"), "title": "T",
                            "snippet": sentence(i), "site": "www.example.org"}])
                } else {
                    json!([])
                };
                FakeEntry::reply(
                    &req,
                    200,
                    json!({"results": results, "charge_micros": 10000}),
                )
            })
            .collect();
        let path = dir.path().join("recording.json");
        std::fs::write(
            &path,
            serde_json::to_string(&Recording::new(entries)).unwrap(),
        )
        .unwrap();
        path.to_str().unwrap().to_string()
    }

    fn run_capturing(list: &[&str], input: &str) -> (i32, String, String) {
        let args: Vec<String> = list.iter().map(|a| a.to_string()).collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_with_env(&args, &mut input.as_bytes(), &mut out, &mut err, |_| None);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn it_says_the_cost_and_sends_nothing_unless_the_answer_is_yes() {
        let dir = tempfile::tempdir().unwrap();
        let corpus = corpus(&dir);
        for answer in ["", "n\n", "no\n", "maybe\n"] {
            // No recording and no key: any request would fail the run.
            let (code, out, err) = run_capturing(&[&corpus], answer);
            assert_eq!((code, err.as_str()), (0, ""), "{answer:?}");
            assert_eq!(
                out,
                "eval-plagiarism: up to 8 searches (1 essay × at most 8), at most $0.08 on publik API at one cent a search.\nSend them? [y/N] \neval-plagiarism: nothing was sent.\n"
            );
        }
        assert!(
            question(SearchArg::PublikEnv, 10)
                .contains("up to 80 searches (10 essays × at most 8), at most $0.80 on publik API")
        );
        assert!(
            question(SearchArg::OwnKeyEnv, 10).contains("billed by Brave Search to your own key")
        );
    }

    #[test]
    fn copied_sentences_found_and_original_ones_not_pass() {
        let dir = tempfile::tempdir().unwrap();
        let corpus = corpus(&dir);
        let rec = recording(&dir, |i| i % 2 == 0);
        let (code, out, err) =
            run_capturing(&["--provider", "fake", "--recording", &rec, &corpus], "y\n");
        assert_eq!(code, 0, "{err}");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(
            lines[2],
            "eval-plagiarism: the first search cost $0.01 (10000 micro-dollars)."
        );
        let report: Value = serde_json::from_str(lines[3]).unwrap();
        assert_eq!(
            report,
            json!({
                "gate": "eval-plagiarism", "provider": "fake", "essays": 1, "searches": 6,
                "charge_micros": 60000,
                "copied_found": {"searched": 3, "labelled": 3, "percent": "100.0", "limit_percent": 80},
                "original_flagged": {"searched": 3, "labelled": 0, "percent": "0.0", "limit_percent": 10},
                "pass": true
            })
        );
        assert!(err.contains("copied found 100.0% (at least 80%), original flagged 0.0% (at most 10%), $0.06 spent on 6 searches"), "{err}");
    }

    #[test]
    fn a_missed_copy_or_a_flagged_original_fails_the_gate() {
        let dir = tempfile::tempdir().unwrap();
        let corpus = corpus(&dir);
        // Two of three copied sentences found: 66.6%, under 80%.
        let rec = recording(&dir, |i| i == 0 || i == 2);
        let (code, out, _) = run_capturing(
            &["--provider", "fake", "--recording", &rec, &corpus],
            "yes\n",
        );
        assert_eq!(code, 1);
        let report: Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
        assert_eq!(report["copied_found"]["percent"], "66.6");
        assert_eq!(report["pass"], false);
        // Every copy found, but one of three originals flagged: 33.3%, over 10%.
        let rec = recording(&dir, |i| i % 2 == 0 || i == 1);
        let (code, out, _) =
            run_capturing(&["--provider", "fake", "--recording", &rec, &corpus], "y\n");
        assert_eq!(code, 1);
        let report: Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
        assert_eq!(report["original_flagged"]["percent"], "33.3");
    }

    #[test]
    fn a_stopped_check_stops_the_run_and_fails() {
        let dir = tempfile::tempdir().unwrap();
        let corpus = corpus(&dir);
        // No recording: the fake provider has no answer for the first search.
        let (code, out, err) = run_capturing(&["--provider", "fake", &corpus], "y\n");
        assert_eq!(code, 1);
        assert!(
            err.starts_with("eval-plagiarism: stopped at e01: "),
            "{err}"
        );
        let report: Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
        assert_eq!(report["searches"], 0);
        assert_eq!(report["pass"], false);
    }

    #[test]
    fn the_corpus_must_hold_essays_of_marked_sentences() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("essays.jsonl");
        for (content, message) in [
            ("", "holds no essay."),
            ("{\"id\": \"e\"}", "line 1: an essay needs \"sentences\"."),
            (
                "{\"sentences\": [{\"text\": \"A b.\"}]}",
                "line 1: a sentence needs \"copied\": true or false.",
            ),
            (
                "{\"sentences\": [{\"copied\": true}]}",
                "line 1: a sentence needs \"text\".",
            ),
        ] {
            std::fs::write(&path, content).unwrap();
            let (code, _, err) = run_capturing(&[path.to_str().unwrap()], "y\n");
            assert_eq!(code, 2, "{content}");
            assert!(err.trim_end().ends_with(message), "{err}");
        }
        let (code, _, err) = run_capturing(&[], "");
        assert_eq!(code, 2);
        assert_eq!(
            err,
            "error: eval-plagiarism needs a CORPUS. Run redpen --help.\n"
        );
    }

    /// The corpus the gate scripts pass: `tests/cases/09-plagiarism-check/corpus/essays.jsonl`.
    fn committed_corpus() -> String {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/cases/09-plagiarism-check/corpus/essays.jsonl")
            .to_str()
            .unwrap()
            .to_string()
    }

    /// The committed corpus is read and planned, never searched: ten essays, each within the
    /// limits of a check (40 to 1,500 words, or `plan` refuses it) and planning at most eight
    /// searches, so the 80 searches and $0.80 the gate states before it asks are a ceiling.
    #[test]
    fn the_committed_corpus_stays_within_the_cost_the_gate_states() {
        let essays = essays(&committed_corpus()).unwrap();
        assert_eq!(essays.len(), 10);
        let mut ids: Vec<&str> = essays.iter().map(|e| e.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 10, "every essay has its own id");

        let mut searches = 0;
        for essay in &essays {
            let plan = redpen_core::plagiarism::plan(&essay.text)
                .unwrap_or_else(|e| panic!("{} is outside a check's limits: {e}", essay.id));
            // Each corpus sentence is one sentence of the plan, so `copied` is read for the
            // sentence it was written for.
            let starts: Vec<usize> = plan.sentences.iter().map(|s| s.start).collect();
            let marks: Vec<usize> = essay.marks.iter().map(|(start, _)| *start).collect();
            assert_eq!(starts, marks, "{}", essay.id);

            let searched: Vec<bool> = plan
                .sentences
                .iter()
                .filter(|s| matches!(s.state, SentenceState::Search { .. }))
                .map(|s| essay.copied_at(s.start))
                .collect();
            assert!(searched.len() <= MAX_SEARCHES, "{}", essay.id);
            assert!(
                searched.contains(&true) && searched.contains(&false),
                "{} needs a quoted and an original sentence among those searched",
                essay.id
            );
            searches += searched.len();
        }
        assert!(searches <= 80, "{searches} searches");
        assert!(
            question(SearchArg::PublikEnv, essays.len())
                .contains("up to 80 searches (10 essays × at most 8), at most $0.80 on publik API")
        );
    }

    #[test]
    fn a_sentence_is_matched_to_the_corpus_sentence_it_starts_in() {
        let essay = Essay {
            id: "e".into(),
            text: "Aa bb. Cc dd. Ee ff.".into(),
            marks: vec![(0, true), (7, false), (14, true)],
        };
        assert!(essay.copied_at(0));
        assert!(essay.copied_at(6));
        assert!(!essay.copied_at(7));
        assert!(!essay.copied_at(13));
        assert!(essay.copied_at(14));
        assert_eq!(percent(2, 3), "66.6");
        assert_eq!(percent(0, 0), "0.0");
        assert_eq!(dollars(800_000), "$0.80");
    }
}
