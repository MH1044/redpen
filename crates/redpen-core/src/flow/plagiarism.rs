//! The plagiarism check (docs/modules/09-plagiarism-check.md, Scope 5, 6, 11 and 12; the
//! Plagiarism flow of docs/ARCHITECTURE.md §3): the plan, one search per chosen phrase in text
//! order, the snippets matched on this computer, the report.
//!
//! - **Cache first.** A phrase searched before (same provider, same query, same count) is
//!   answered from the cache without a request, and costs nothing.
//! - **Only the phrases leave.** Each request is the provider's one search request for one
//!   query of the plan; nothing else is sent, and no result page is ever requested
//!   (invariant 13). A search runs only inside [`run`] or [`retry_failed`], which only a press
//!   of Plagiarism check or of its Try again reaches (invariant 1).
//! - **No automatic retry.** A failed search is never sent again here (invariant 9). The
//!   search provider failing for one sentence (publik API's 502 or 504) marks that sentence and
//!   the check goes on; every other error stops the check, keeps what finished, and is reported
//!   as the report's `stop`.
//! - **Cancel** is looked at before each search is sent; finished searches are kept.
//!
//! Each sent search is counted in `usage_daily` under `plagiarism` with what it charged, and
//! written to the sent log when that is on. Log lines carry counts and kinds only: never a
//! query, a result's address or a key.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::plagiarism::matching::{self, Label};
use crate::plagiarism::report::{PlagiarismReport, ReportSentence, SearchStop, Source};
use crate::plagiarism::{PlagiarismError, RESULTS_PER_SEARCH, SentenceState, plan};
use crate::provider::AiClient;
use crate::provider::search::{
    SearchError, SearchOutcome, SearchProvider, SearchResult, search_cache_key,
};

/// Called after each search with how many are done and how many the check will make.
pub type Progress<'a> = &'a (dyn Fn(u32, u32) + Send + Sync);

/// What a check runs with.
pub struct Check<'a> {
    /// Where the searches go.
    pub provider: &'a dyn SearchProvider,
    /// The search cache, the usage counts and the sent log (and the clock they use).
    pub store: &'a AiClient,
    /// Told `(done, total)` at the start and after each search.
    pub progress: Progress<'a>,
    /// Set by Cancel; looked at before each search is sent.
    pub cancel: &'a AtomicBool,
}

/// Progress nobody listens to.
pub fn no_progress(_done: u32, _total: u32) {}

/// Checks `text`: `TooFew` or `TooMany` before anything is sent; otherwise the report. A
/// selection with nothing to search gives the report "No sentence could be checked." and sends
/// nothing.
pub async fn run(text: &str, check: &Check<'_>) -> Result<PlagiarismReport, PlagiarismError> {
    let plan = plan(text)?;
    let mut report = PlagiarismReport::new(&plan, check.provider.kind());
    let targets: Vec<usize> = (0..report.sentences.len())
        .filter(|&i| matches!(report.sentences[i].state, SentenceState::Search { .. }))
        .collect();
    search_sentences(&mut report, &targets, check).await;
    Ok(report)
}

/// Try again for the sentences the search provider failed on: only those are searched again,
/// and the report comes back with their results merged in.
pub async fn retry_failed(previous: &PlagiarismReport, check: &Check<'_>) -> PlagiarismReport {
    let mut report = previous.clone();
    report.provider = check.provider.kind();
    let targets: Vec<usize> = (0..report.sentences.len())
        .filter(|&i| report.sentences[i].failed.is_some())
        .collect();
    // A stop of the earlier run is over; a new one may come.
    let was_stopped = report.stopped_after.is_some();
    report.stop = None;
    report.stopped_after = None;
    search_sentences(&mut report, &targets, check).await;
    if was_stopped && report.stopped_after.is_none() && report.searches < report.planned() {
        // Searches the earlier stop never reached are still not made.
        report.stopped_after = Some(report.searches);
        report.refresh();
    }
    report
}

/// Searches the sentences at `targets` (indices into the report), in order, and brings the
/// report's lines up to date.
async fn search_sentences(report: &mut PlagiarismReport, targets: &[usize], check: &Check<'_>) {
    let kind = check.provider.kind();
    let total = u32::try_from(targets.len()).unwrap_or(u32::MAX);
    let mut done = 0;
    let mut sent = 0u32;
    let mut cached = 0u32;
    (check.progress)(done, total);
    for &i in targets {
        if check.cancel.load(Ordering::SeqCst) {
            report.stopped_after = Some(finished(report));
            tracing::info!(done, total, "plagiarism_cancelled");
            break;
        }
        let SentenceState::Search { query } = report.sentences[i].state.clone() else {
            continue;
        };
        let key = search_cache_key(kind, &query, RESULTS_PER_SEARCH);
        let outcome = match check.store.search_cached(&key) {
            Some(results) => {
                cached += 1;
                Ok(SearchOutcome {
                    results,
                    charge_micros: None,
                    from_cache: true,
                })
            }
            None => {
                sent += 1;
                check.store.search_sent(kind, &query, RESULTS_PER_SEARCH);
                let outcome = check.provider.search(&query, RESULTS_PER_SEARCH).await;
                if let Ok(answer) = &outcome {
                    let charge = answer.charge_micros.unwrap_or(0);
                    check.store.search_charged(kind, charge);
                    check
                        .store
                        .search_remember(key, kind, &answer.results, answer.charge_micros);
                    if let Some(sum) = report.charge_micros.as_mut() {
                        *sum = sum.saturating_add(charge);
                    }
                }
                outcome
            }
        };
        match outcome {
            Ok(answer) => {
                let sentence = &mut report.sentences[i];
                sentence.sources = sources(&query, &answer.results);
                sentence.label = sentence.sources.first().map(|s| s.label);
                sentence.searched = true;
                sentence.failed = None;
                done += 1;
                (check.progress)(done, total);
            }
            Err(SearchError::ProviderFailed) => {
                report.sentences[i].failed = Some(SearchError::ProviderFailed.to_string());
                tracing::info!(error = "ProviderFailed", "plagiarism_sentence_failed");
                done += 1;
                (check.progress)(done, total);
            }
            Err(e) => {
                tracing::info!(error = e.kind(), "plagiarism_stopped");
                report.stop = Some(SearchStop::for_error(&e, kind));
                report.stopped_after = Some(finished(report));
                break;
            }
        }
    }
    report.refresh();
    tracing::info!(
        provider = kind.as_str(),
        sent,
        cached,
        searches = report.searches,
        stopped = report.stopped_after.is_some(),
        "plagiarism_checked"
    );
}

/// How many searches have finished.
fn finished(report: &PlagiarismReport) -> u32 {
    let n = report.sentences.iter().filter(|s| s.searched).count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The results whose snippet matches the query, by strength, then by search order. A result
/// below "Similar text" is not shown.
fn sources(query: &str, results: &[SearchResult]) -> Vec<Source> {
    let mut found: Vec<Source> = results
        .iter()
        .filter_map(|r| {
            let strength_permille = matching::permille(query, &r.snippet);
            Label::for_permille(strength_permille).map(|label| Source {
                result_id: String::new(),
                url: r.url.clone(),
                title: r.title.clone(),
                site: r.site.clone(),
                age: r.age.clone(),
                label,
                strength_permille,
            })
        })
        .collect();
    // A stable sort keeps the search order among equals.
    found.sort_by_key(|s| std::cmp::Reverse(s.strength_permille));
    found
}

/// Whether the report has a sentence the search provider failed on, so Try again is offered.
pub fn has_failed(report: &PlagiarismReport) -> bool {
    report
        .sentences
        .iter()
        .any(|s: &ReportSentence| s.failed.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{FakeClock, FakeSleeper};
    use crate::net::{FakeEntry, FakeTransport, HttpRequest};
    use crate::provider::search::{
        BraveSearch, PublikSearch, SearchKind, brave_search_request, publik_search_request,
    };
    use crate::provider::{NoopStatusSink, SecretString};
    use crate::store::Db;
    use serde_json::{Value, json};
    use std::sync::Arc;
    use std::sync::Mutex;

    /// 2026-10-26T12:00:00Z.
    const NOW: i64 = 1_793_016_000_000;
    const BASE: &str = "https://publikhq.com/api/v1";

    fn key() -> SecretString {
        SecretString::from("test-search-key-a")
    }

    /// Sentence `i` of the test text: eight words no other sentence has.
    fn sentence(i: usize) -> String {
        let words: Vec<String> = (0..8).map(|w| format!("s{i}w{w}")).collect();
        format!("S{}.", &words.join(" ")[1..])
    }

    /// The query the plan gives for sentence `i`.
    fn query(i: usize) -> String {
        format!("\"{}\"", sentence(i).trim_end_matches('.'))
    }

    fn text(n: usize) -> String {
        (0..n).map(sentence).collect::<Vec<_>>().join(" ")
    }

    fn request(i: usize) -> HttpRequest {
        publik_search_request(BASE, &key(), &query(i), 5)
    }

    /// An answer whose first snippet is the sentence itself (Found), half of it (Similar) or
    /// something else (nothing shown).
    fn answer(i: usize, strength: &str) -> Value {
        let s = sentence(i);
        let words: Vec<&str> = s.trim_end_matches('.').split(' ').collect();
        let snippet = match strength {
            "found" => s.clone(),
            // Five words in a row: three of the query's six 3-grams.
            "similar" => words[..5].join(" "),
            _ => "nothing alike here".to_string(),
        };
        json!({"results": [
            {"url": format!("https://www.example.org/page{i}"), "title": format!("Page {i}"),
             "snippet": snippet, "site": "www.example.org", "age": "2026-09-30"},
            {"url": format!("https://example.com/other{i}"), "title": "Other",
             "snippet": "nothing alike here", "site": "example.com"}
        ], "charge_micros": 10000})
    }

    struct Fixture {
        fake: Arc<FakeTransport>,
        store: AiClient,
        provider: PublikSearch,
        cancel: AtomicBool,
        progress: Mutex<Vec<(u32, u32)>>,
    }

    fn fixture(entries: Vec<FakeEntry>) -> Fixture {
        let fake = Arc::new(FakeTransport::scripted(entries));
        let store = AiClient::new(
            fake.clone(),
            Db::open_in_memory().unwrap(),
            Arc::new(FakeClock::at(NOW)),
            Arc::new(FakeSleeper::new()),
            Arc::new(NoopStatusSink),
        );
        Fixture {
            provider: PublikSearch::new(fake.clone(), BASE, key()),
            fake,
            store,
            cancel: AtomicBool::new(false),
            progress: Mutex::new(Vec::new()),
        }
    }

    impl Fixture {
        async fn run(&self, text: &str) -> Result<PlagiarismReport, PlagiarismError> {
            let progress = |done, total| self.progress.lock().unwrap().push((done, total));
            let check = Check {
                provider: &self.provider,
                store: &self.store,
                progress: &progress,
                cancel: &self.cancel,
            };
            run(text, &check).await
        }

        async fn retry(&self, previous: &PlagiarismReport) -> PlagiarismReport {
            let check = Check {
                provider: &self.provider,
                store: &self.store,
                progress: &no_progress,
                cancel: &self.cancel,
            };
            retry_failed(previous, &check).await
        }

        fn sent(&self) -> usize {
            self.fake.requests_seen().len()
        }
    }

    fn eight(strengths: [&str; 8]) -> Vec<FakeEntry> {
        strengths
            .iter()
            .enumerate()
            .map(|(i, s)| FakeEntry::reply(&request(i), 200, answer(i, s)))
            .collect()
    }

    #[tokio::test]
    async fn a_check_searches_each_phrase_once_and_reports_what_matched() {
        let f = fixture(eight([
            "found", "none", "none", "found", "none", "similar", "none", "none",
        ]));
        let report = f.run(&text(8)).await.unwrap();
        assert_eq!(
            report.summary,
            "Found on the web: 2 of 8 checked sentences · Similar text: 1"
        );
        assert_eq!(report.searches, 8);
        assert_eq!(report.charge_micros, Some(80_000));
        assert_eq!(
            report.provider_line,
            "Searched with publik API · 8 searches · $0.08"
        );
        assert_eq!((report.stopped_after, &report.stop), (None, &None));
        assert!(report.not_checked.is_empty());
        let labels: Vec<Option<Label>> = report.sentences.iter().map(|s| s.label).collect();
        assert_eq!(
            labels,
            [
                Some(Label::Found),
                None,
                None,
                Some(Label::Found),
                None,
                Some(Label::Similar),
                None,
                None
            ]
        );
        // Only the matching result is a source, and the sources are numbered in order.
        assert_eq!(report.sentences[0].sources.len(), 1);
        assert_eq!(report.sentences[0].sources[0].result_id, "p1");
        assert_eq!(report.sentences[0].sources[0].strength_permille, 1000);
        assert_eq!(report.sentences[5].sources[0].result_id, "p3");
        assert_eq!(report.sentences[5].sources[0].strength_permille, 500);
        assert_eq!(
            report.source("p2").unwrap().url,
            "https://www.example.org/page3"
        );

        // Exactly the eight searches, in text order, and nothing else.
        let seen = f.fake.requests_seen();
        assert_eq!(seen.len(), 8);
        for (i, req) in seen.iter().enumerate() {
            assert_eq!(req.url, format!("{BASE}/search"));
            assert_eq!(
                req.body,
                crate::net::Body::Json(json!({"q": query(i), "count": 5}))
            );
        }
        assert_eq!(
            *f.progress.lock().unwrap(),
            (0..=8).map(|done| (done, 8)).collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn a_second_identical_check_sends_nothing_and_costs_nothing() {
        let f = fixture(eight(["found"; 8]));
        let first = f.run(&text(8)).await.unwrap();
        assert_eq!(f.sent(), 8);
        let second = f.run(&text(8)).await.unwrap();
        assert_eq!(f.sent(), 8);
        assert_eq!(second.charge_micros, Some(0));
        assert_eq!(
            second.provider_line,
            "Searched with publik API · 8 searches · $0.00"
        );
        assert_eq!(second.summary, first.summary);
        assert_eq!(second.sentences, first.sentences);
    }

    #[tokio::test]
    async fn usage_counts_each_search_and_the_sent_log_holds_each_query() {
        let f = fixture(eight(["none"; 8]));
        f.store.set_sent_log(true);
        f.run(&text(8)).await.unwrap();
        let usage = f
            .store
            .db()
            .usage("2026-10-26", "publik", "plagiarism")
            .unwrap()
            .unwrap();
        assert_eq!((usage.calls, usage.charge_micros), (8, 80_000));
        let mut log = f.store.db().sent_log_list().unwrap();
        log.reverse();
        assert_eq!(log.len(), 8);
        for (i, entry) in log.iter().enumerate() {
            assert_eq!(entry.endpoint, "/search");
            assert_eq!(entry.feature, "plagiarism");
            assert_eq!(entry.provider, "publik");
            assert_eq!(entry.sent_text, query(i));
        }
        // A cached check sends nothing, so it counts and logs nothing more.
        f.run(&text(8)).await.unwrap();
        assert_eq!(f.store.db().sent_log_list().unwrap().len(), 8);
        let usage = f
            .store
            .db()
            .usage("2026-10-26", "publik", "plagiarism")
            .unwrap()
            .unwrap();
        assert_eq!(usage.calls, 8);
    }

    #[tokio::test]
    async fn a_402_stops_the_check_with_one_link_and_caches_nothing_for_it() {
        let mut entries = eight(["found"; 8]);
        entries[2] = FakeEntry::reply(
            &request(2),
            402,
            json!({"error": {"message": "Your publik balance is $0.00.",
                             "top_up_url": "https://publikhq.com/claim/abc"}}),
        );
        let f = fixture(entries);
        let report = f.run(&text(8)).await.unwrap();
        assert_eq!(f.sent(), 3);
        assert_eq!(report.stopped_after, Some(2));
        assert!(
            report
                .summary
                .starts_with("Stopped after 2 of 8 searches · "),
            "{}",
            report.summary
        );
        let stop = report.stop.clone().unwrap();
        assert_eq!(
            stop.message,
            "Your publik balance is $0.00. Or use your own search key in Settings."
        );
        assert_eq!(stop.link.as_deref(), Some("https://publikhq.com/claim/abc"));
        assert_eq!(stop.action, None);
        assert!(report.sentences[0].searched && report.sentences[1].searched);
        assert!(report.sentences[2..].iter().all(|s| !s.searched));
        let third = search_cache_key(SearchKind::Publik, &query(2), 5);
        assert!(f.store.search_cached(&third).is_none());
        assert_eq!(f.store.db().cache_len().unwrap(), 2);
    }

    #[tokio::test]
    async fn a_502_marks_one_sentence_and_try_again_sends_only_that_search() {
        let mut entries = eight(["found"; 8]);
        entries[3] = FakeEntry::reply(&request(3), 502, json!({}));
        entries.push(FakeEntry::reply(&request(3), 200, answer(3, "found")));
        let f = fixture(entries);
        let report = f.run(&text(8)).await.unwrap();
        // One attempt for the failed search, and the other seven ran.
        assert_eq!(f.sent(), 8);
        assert_eq!(report.searches, 7);
        assert_eq!(report.charge_micros, Some(70_000));
        assert_eq!((report.stopped_after, &report.stop), (None, &None));
        assert_eq!(
            report.sentences[3].failed.as_deref(),
            Some("The search provider failed for this sentence; nothing was charged.")
        );
        assert!(!report.sentences[3].searched);
        assert!(has_failed(&report));
        assert_eq!(
            report.summary,
            "Found on the web: 7 of 7 checked sentences · Similar text: 0"
        );

        let again = f.retry(&report).await;
        assert_eq!(f.sent(), 9);
        let last = f.fake.requests_seen().pop().unwrap();
        assert_eq!(
            last.body,
            crate::net::Body::Json(json!({"q": query(3), "count": 5}))
        );
        assert!(!has_failed(&again));
        assert_eq!(again.searches, 8);
        assert_eq!(again.charge_micros, Some(80_000));
        assert_eq!(
            again.summary,
            "Found on the web: 8 of 8 checked sentences · Similar text: 0"
        );
        // The sources are numbered afresh, in order.
        assert_eq!(again.sentences[3].sources[0].result_id, "p4");
        assert_eq!(again.sentences[7].sources[0].result_id, "p8");
    }

    #[tokio::test]
    async fn the_other_publik_errors_stop_with_their_messages() {
        for (status, body, message, action) in [
            (
                401,
                json!({}),
                "publik API disconnected this computer.",
                Some(crate::plagiarism::StopAction::Reconnect),
            ),
            (
                429,
                json!({"error": {"message": "Slow down."}}),
                "Slow down.",
                None,
            ),
            (
                503,
                json!({}),
                "publik API is busy; try again in a moment",
                Some(crate::plagiarism::StopAction::TryAgain),
            ),
            (
                400,
                json!({"error": {"message": "q is too long."}}),
                "publik API 400: q is too long.",
                None,
            ),
        ] {
            let f = fixture(vec![FakeEntry::reply(&request(0), status, body)]);
            let report = f.run(&text(8)).await.unwrap();
            assert_eq!(f.sent(), 1, "{status}");
            let stop = report.stop.unwrap();
            assert_eq!(stop.message, message);
            assert_eq!(stop.action, action);
            assert_eq!(stop.link, None);
            assert_eq!(report.stopped_after, Some(0));
        }
        let f = fixture(vec![FakeEntry::failing(
            &request(0),
            crate::net::TransportError::Timeout,
        )]);
        let report = f.run(&text(8)).await.unwrap();
        assert_eq!(f.sent(), 1);
        assert_eq!(
            report.stop.unwrap().message,
            "publik API did not answer within 30 seconds. Try again."
        );
        let f = fixture(vec![FakeEntry::failing(
            &request(0),
            crate::net::TransportError::Offline,
        )]);
        let report = f.run(&text(8)).await.unwrap();
        assert_eq!(
            report.stop.unwrap().message,
            "No connection. A plagiarism check needs a connection; checking still works."
        );
    }

    #[tokio::test]
    async fn cancel_keeps_what_finished_and_sends_no_more() {
        let fake = Arc::new(FakeTransport::scripted(eight(["found"; 8])));
        let store = AiClient::new(
            fake.clone(),
            Db::open_in_memory().unwrap(),
            Arc::new(FakeClock::at(NOW)),
            Arc::new(FakeSleeper::new()),
            Arc::new(NoopStatusSink),
        );
        let provider = PublikSearch::new(fake.clone(), BASE, key());
        let cancel = AtomicBool::new(false);
        // Cancel is pressed when the third search is done.
        let progress = |done: u32, _total: u32| {
            if done == 3 {
                cancel.store(true, Ordering::SeqCst);
            }
        };
        let check = Check {
            provider: &provider,
            store: &store,
            progress: &progress,
            cancel: &cancel,
        };
        let report = run(&text(8), &check).await.unwrap();
        assert_eq!(fake.requests_seen().len(), 3);
        assert_eq!(report.searches, 3);
        assert_eq!(report.stopped_after, Some(3));
        assert_eq!(report.stop, None);
        assert_eq!(
            report.summary,
            "Stopped after 3 of 8 searches · Found on the web: 3 of 3 checked sentences · Similar text: 0"
        );
    }

    #[tokio::test]
    async fn limits_and_nothing_to_search_send_nothing() {
        let f = fixture(Vec::new());
        assert_eq!(
            f.run(&text(2)).await.unwrap_err(),
            PlagiarismError::TooFew { words: 16 }
        );
        // Ten sentences of five words: 50 words, every sentence too short.
        let short: Vec<String> = (0..10)
            .map(|i| format!("Tiny{i} a{i} b{i} c{i} d{i}."))
            .collect();
        let report = f.run(&short.join(" ")).await.unwrap();
        assert_eq!(report.summary, "No sentence could be checked.");
        assert_eq!(
            report.not_checked,
            ["10 sentences too short to check (fewer than 8 words)"]
        );
        assert_eq!(report.searches, 0);
        assert_eq!(f.sent(), 0);
        assert!(f.progress.lock().unwrap().iter().all(|p| *p == (0, 0)));
    }

    #[tokio::test]
    async fn the_own_key_searches_brave_and_a_refused_key_stops_after_one_request() {
        let brave_key = SecretString::from("test-search-key-b");
        let entries: Vec<FakeEntry> = (0..8)
            .map(|i| {
                FakeEntry::reply(
                    &brave_search_request(&brave_key, &query(i), 5),
                    200,
                    json!({"web": {"results": [{"url": format!("https://example.org/{i}"),
                        "title": "T", "description": sentence(i),
                        "meta_url": {"hostname": "example.org"}}]}}),
                )
            })
            .collect();
        let fake = Arc::new(FakeTransport::scripted(entries));
        let store = AiClient::new(
            fake.clone(),
            Db::open_in_memory().unwrap(),
            Arc::new(FakeClock::at(NOW)),
            Arc::new(FakeSleeper::new()),
            Arc::new(NoopStatusSink),
        );
        let provider = BraveSearch::new(
            fake.clone(),
            brave_key.clone(),
            Arc::new(FakeSleeper::new()),
        );
        let cancel = AtomicBool::new(false);
        let check = Check {
            provider: &provider,
            store: &store,
            progress: &no_progress,
            cancel: &cancel,
        };
        let report = run(&text(8), &check).await.unwrap();
        assert_eq!(report.provider, SearchKind::OwnKey);
        assert_eq!(report.charge_micros, None);
        assert_eq!(
            report.provider_line,
            "Searched with your Brave Search API key · 8 searches"
        );
        assert_eq!(
            report.summary,
            "Found on the web: 8 of 8 checked sentences · Similar text: 0"
        );
        let seen = fake.requests_seen();
        assert_eq!(seen.len(), 8);
        assert!(seen.iter().all(|r| {
            r.url
                .starts_with("https://api.search.brave.com/res/v1/web/search?q=%22")
        }));
        let usage = store
            .db()
            .usage("2026-10-26", "own_key", "plagiarism")
            .unwrap()
            .unwrap();
        assert_eq!((usage.calls, usage.charge_micros), (8, 0));

        let refused = Arc::new(FakeTransport::scripted(vec![FakeEntry::reply(
            &brave_search_request(&brave_key, &query(0), 5),
            401,
            json!({}),
        )]));
        let provider = BraveSearch::new(refused.clone(), brave_key, Arc::new(FakeSleeper::new()));
        let store = AiClient::new(
            refused.clone(),
            Db::open_in_memory().unwrap(),
            Arc::new(FakeClock::at(NOW)),
            Arc::new(FakeSleeper::new()),
            Arc::new(NoopStatusSink),
        );
        let check = Check {
            provider: &provider,
            store: &store,
            progress: &no_progress,
            cancel: &cancel,
        };
        let report = run(&text(8), &check).await.unwrap();
        assert_eq!(refused.requests_seen().len(), 1);
        assert_eq!(
            report.stop.unwrap().message,
            "Brave Search did not accept the key. Check it in Settings → Providers."
        );
        assert_eq!(report.stopped_after, Some(0));
    }
}
