//! The plagiarism report as the popup and the command line receive it
//! (docs/modules/09-plagiarism-check.md, Scope 7, 11 and 12), and the sentences it is made of.

use serde::{Deserialize, Serialize};

use super::matching::Label;
use super::{PlagiarismPlan, PlannedSentence, SentenceState};
use crate::provider::search::{SearchError, SearchKind};
use crate::words::group_thousands;

/// Always shown below the sources.
pub const DISCLAIMER: &str = "Redpen compares your text with search result snippets and does not open the pages. A match means the words appear on the web, not that they were copied. Check a citation against the page before you use it.";

/// The report of a selection with nothing to search.
pub const NOTHING_TO_CHECK: &str = "No sentence could be checked.";

/// What a quoted sentence is reported as.
pub const QUOTED_NOT_CHECKED: &str = "Quoted, not checked";

/// What a sentence with no phrase free of private details is reported as.
pub const PRIVATE_NOT_CHECKED: &str = "Not checked: contains private details";

/// After publik API's own message on a 402.
pub const OR_OWN_SEARCH_KEY: &str = "Or use your own search key in Settings.";

/// One source of a sentence: a search result whose snippet matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// `p1`, `p2`, … in the order the report lists its sources.
    pub result_id: String,
    pub url: String,
    pub title: String,
    pub site: String,
    /// The page's date as the search gave it, when it gave one.
    pub age: Option<String>,
    pub label: Label,
    pub strength_permille: u32,
}

/// One sentence of the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportSentence {
    /// Among all sentences, from 0.
    pub index: usize,
    /// Byte offsets in the text.
    pub start: usize,
    pub end: usize,
    pub state: SentenceState,
    /// The label of the strongest source; `None` when nothing matched or it was not searched.
    pub label: Option<Label>,
    /// Whether its search finished (from the web or from the cache).
    pub searched: bool,
    /// "The search provider failed for this sentence; nothing was charged.", for that sentence
    /// only.
    pub failed: Option<String>,
    /// By strength, then by search order.
    pub sources: Vec<Source>,
}

impl From<&PlannedSentence> for ReportSentence {
    fn from(p: &PlannedSentence) -> Self {
        Self {
            index: p.index,
            start: p.start,
            end: p.end,
            state: p.state.clone(),
            label: None,
            searched: false,
            failed: None,
            sources: Vec::new(),
        }
    }
}

/// What the report offers after a stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopAction {
    /// publik API disconnected this computer.
    Reconnect,
    /// The same check may well work in a moment.
    TryAgain,
}

/// Why a check stopped before its last search: the message, the one link where there is one
/// (publik API's top-up address on a 402), and the one button, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchStop {
    pub message: String,
    pub link: Option<String>,
    pub action: Option<StopAction>,
}

impl SearchStop {
    /// The stop for a search error on `kind`. `ProviderFailed` is not a stop: it marks one
    /// sentence and the check goes on.
    pub fn for_error(e: &SearchError, kind: SearchKind) -> Self {
        let (link, action) = match e {
            SearchError::NeedsCredit { top_up_url, .. } => (top_up_url.clone(), None),
            SearchError::Disconnected => (None, Some(StopAction::Reconnect)),
            SearchError::Busy | SearchError::Timeout => (None, Some(StopAction::TryAgain)),
            _ => (None, None),
        };
        let message = match e {
            SearchError::NeedsCredit { message, .. } => {
                format!("{} {OR_OWN_SEARCH_KEY}", message.trim())
            }
            other => other.message_for(kind),
        };
        Self {
            message,
            link,
            action,
        }
    }
}

/// The report of one check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlagiarismReport {
    pub sentences: Vec<ReportSentence>,
    /// "Found on the web: 2 of 8 checked sentences · Similar text: 1", after "Stopped after N
    /// of M searches · " when the check stopped; "No sentence could be checked." when there was
    /// nothing to search.
    pub summary: String,
    /// The lines for sentences that were not searched: too short, quoted, private details, not
    /// selected; in that order, each only when its count is above 0.
    pub not_checked: Vec<String>,
    pub provider: SearchKind,
    /// "Searched with publik API · 8 searches · $0.08" or "Searched with your Brave Search API
    /// key · 8 searches".
    pub provider_line: String,
    /// Searches that finished, cached ones included.
    pub searches: u32,
    /// On publik API, the sum of what the searches charged; `Some(0)` when every result came
    /// from the cache. `None` on the user's own key.
    pub charge_micros: Option<u64>,
    /// How many searches had finished when the check stopped (an error, or Cancel).
    pub stopped_after: Option<u32>,
    pub stop: Option<SearchStop>,
}

impl PlagiarismReport {
    /// The report of `plan` before any search, on `provider`.
    pub fn new(plan: &PlagiarismPlan, provider: SearchKind) -> Self {
        let mut report = Self {
            sentences: plan.sentences.iter().map(ReportSentence::from).collect(),
            summary: String::new(),
            not_checked: Vec::new(),
            provider,
            provider_line: String::new(),
            searches: 0,
            charge_micros: (provider == SearchKind::Publik).then_some(0),
            stopped_after: None,
            stop: None,
        };
        report.refresh();
        report
    }

    /// How many sentences the check set out to search: at most 8.
    pub fn planned(&self) -> u32 {
        count(&self.sentences, |s| {
            matches!(s.state, SentenceState::Search { .. })
        })
    }

    /// The source `result_id`, wherever it is listed.
    pub fn source(&self, result_id: &str) -> Option<&Source> {
        self.sentences
            .iter()
            .flat_map(|s| s.sources.iter())
            .find(|s| s.result_id == result_id)
    }

    /// Numbers the sources `p1`, `p2`, … in the order they are listed, and writes `searches`,
    /// the summary, the not-checked lines and the footer from the sentences as they are now.
    pub fn refresh(&mut self) {
        let mut next = 1;
        for sentence in &mut self.sentences {
            for source in &mut sentence.sources {
                source.result_id = format!("p{next}");
                next += 1;
            }
        }
        self.searches = count(&self.sentences, |s| s.searched);
        self.summary = summary(&self.sentences, self.planned(), self.stopped_after);
        self.not_checked = not_checked_lines(&self.sentences);
        self.provider_line = provider_line(self.provider, self.searches, self.charge_micros);
    }
}

fn count(sentences: &[ReportSentence], f: impl Fn(&ReportSentence) -> bool) -> u32 {
    u32::try_from(sentences.iter().filter(|s| f(s)).count()).unwrap_or(u32::MAX)
}

/// `1 sentence`, `15 sentences`, `1,812 words`.
fn counted(n: u32, noun: &str) -> String {
    let plural = if n == 1 { "" } else { "s" };
    format!("{} {noun}{plural}", group_thousands(n as usize))
}

/// The summary line.
pub fn summary(sentences: &[ReportSentence], planned: u32, stopped_after: Option<u32>) -> String {
    if planned == 0 {
        return NOTHING_TO_CHECK.to_string();
    }
    let found = count(sentences, |s| s.label == Some(Label::Found));
    let similar = count(sentences, |s| s.label == Some(Label::Similar));
    let checked = count(sentences, |s| s.searched);
    let usual = format!(
        "{}: {found} of {} · {}: {similar}",
        Label::Found.text(),
        counted(checked, "checked sentence"),
        Label::Similar.text()
    );
    match stopped_after {
        Some(n) => format!("Stopped after {n} of {} · {usual}", searches_text(planned)),
        None => usual,
    }
}

/// The lines for the sentences that were not searched.
pub fn not_checked_lines(sentences: &[ReportSentence]) -> Vec<String> {
    let of = |wanted: fn(&SentenceState) -> bool| count(sentences, |s| wanted(&s.state));
    let too_short = of(|s| matches!(s, SentenceState::TooShort));
    let quoted = of(|s| matches!(s, SentenceState::Quoted));
    let private = of(|s| matches!(s, SentenceState::PrivateDetails));
    let not_selected = of(|s| matches!(s, SentenceState::NotSelected));
    let mut lines = Vec::new();
    if too_short > 0 {
        lines.push(format!(
            "{} too short to check (fewer than {} words)",
            counted(too_short, "sentence"),
            super::MIN_SENTENCE_WORDS
        ));
    }
    if quoted > 0 {
        lines.push(format!(
            "{} quoted, not checked",
            counted(quoted, "sentence")
        ));
    }
    if private > 0 {
        lines.push(format!(
            "{} not checked: contains private details",
            counted(private, "sentence")
        ));
    }
    if not_selected > 0 {
        lines.push(format!(
            "{} not checked (a check searches {})",
            counted(not_selected, "sentence"),
            super::MAX_SEARCHES
        ));
    }
    lines
}

/// `1 search`, `8 searches`.
fn searches_text(n: u32) -> String {
    if n == 1 {
        "1 search".to_string()
    } else {
        format!("{n} searches")
    }
}

/// The footer after a check.
pub fn provider_line(kind: SearchKind, searches: u32, charge_micros: Option<u64>) -> String {
    match kind {
        SearchKind::Publik => format!(
            "Searched with publik API · {} · {}",
            searches_text(searches),
            dollars(charge_micros.unwrap_or(0))
        ),
        SearchKind::OwnKey => format!(
            "Searched with your Brave Search API key · {}",
            searches_text(searches)
        ),
    }
}

/// An amount of micro-dollars in dollars: `$0.00` for nothing, four decimals below one cent
/// (`$0.0008`), whole cents from one cent up (`$0.08`, `$1,250.00`). Integer arithmetic, rounded
/// down.
pub fn dollars(micros: u64) -> String {
    if micros == 0 {
        return "$0.00".to_string();
    }
    if micros < 10_000 {
        return format!("$0.{:04}", micros / 100);
    }
    let cents = micros / 10_000;
    format!(
        "${}.{:02}",
        group_thousands(usize::try_from(cents / 100).unwrap_or(usize::MAX)),
        cents % 100
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sentence(index: usize, state: SentenceState) -> ReportSentence {
        ReportSentence {
            index,
            start: 0,
            end: 0,
            state,
            label: None,
            searched: false,
            failed: None,
            sources: Vec::new(),
        }
    }

    fn searched(index: usize, label: Option<Label>) -> ReportSentence {
        ReportSentence {
            searched: true,
            label,
            ..sentence(
                index,
                SentenceState::Search {
                    query: "\"q\"".into(),
                },
            )
        }
    }

    #[test]
    fn the_summary_counts_found_and_similar_among_the_checked() {
        let mut sentences: Vec<ReportSentence> = (0..8).map(|i| searched(i, None)).collect();
        sentences[0].label = Some(Label::Found);
        sentences[3].label = Some(Label::Found);
        sentences[5].label = Some(Label::Similar);
        assert_eq!(
            summary(&sentences, 8, None),
            "Found on the web: 2 of 8 checked sentences · Similar text: 1"
        );
        assert_eq!(
            summary(&[searched(0, None)], 1, None),
            "Found on the web: 0 of 1 checked sentence · Similar text: 0"
        );
        assert_eq!(summary(&[], 0, None), "No sentence could be checked.");
    }

    #[test]
    fn a_stopped_check_says_after_how_many_searches() {
        let mut sentences: Vec<ReportSentence> = (0..8)
            .map(|i| {
                sentence(
                    i,
                    SentenceState::Search {
                        query: "\"q\"".into(),
                    },
                )
            })
            .collect();
        sentences[0] = searched(0, Some(Label::Found));
        sentences[1] = searched(1, None);
        assert_eq!(
            summary(&sentences, 8, Some(2)),
            "Stopped after 2 of 8 searches · Found on the web: 1 of 2 checked sentences · Similar text: 0"
        );
        assert_eq!(
            summary(&sentences[2..3], 1, Some(0)),
            "Stopped after 0 of 1 search · Found on the web: 0 of 0 checked sentences · Similar text: 0"
        );
    }

    #[test]
    fn the_not_checked_lines_come_in_order_and_only_when_there_are_any() {
        let mut sentences = vec![
            sentence(0, SentenceState::NotSelected),
            sentence(1, SentenceState::PrivateDetails),
            sentence(2, SentenceState::Quoted),
            sentence(3, SentenceState::Quoted),
            sentence(4, SentenceState::TooShort),
            sentence(5, SentenceState::TooShort),
            sentence(6, SentenceState::TooShort),
        ];
        sentences.extend((7..21).map(|i| sentence(i, SentenceState::NotSelected)));
        assert_eq!(
            not_checked_lines(&sentences),
            [
                "3 sentences too short to check (fewer than 8 words)",
                "2 sentences quoted, not checked",
                "1 sentence not checked: contains private details",
                "15 sentences not checked (a check searches 8)",
            ]
        );
        assert!(not_checked_lines(&[searched(0, None)]).is_empty());
    }

    #[test]
    fn the_footer_names_the_provider_the_searches_and_the_charge() {
        assert_eq!(
            provider_line(SearchKind::Publik, 8, Some(80_000)),
            "Searched with publik API · 8 searches · $0.08"
        );
        assert_eq!(
            provider_line(SearchKind::Publik, 8, Some(0)),
            "Searched with publik API · 8 searches · $0.00"
        );
        assert_eq!(
            provider_line(SearchKind::Publik, 1, Some(10_000)),
            "Searched with publik API · 1 search · $0.01"
        );
        assert_eq!(
            provider_line(SearchKind::OwnKey, 8, None),
            "Searched with your Brave Search API key · 8 searches"
        );
    }

    #[test]
    fn dollars_are_cents_or_four_decimals_below_one() {
        assert_eq!(dollars(0), "$0.00");
        assert_eq!(dollars(800), "$0.0008");
        assert_eq!(dollars(9_999), "$0.0099");
        assert_eq!(dollars(10_000), "$0.01");
        assert_eq!(dollars(80_000), "$0.08");
        assert_eq!(dollars(1_250_000_000), "$1,250.00");
    }

    #[test]
    fn stops_carry_their_message_link_and_button() {
        let credit = SearchError::NeedsCredit {
            message: "Your publik balance is $0.00.".into(),
            top_up_url: Some("https://publikhq.com/claim/abc".into()),
        };
        assert_eq!(
            SearchStop::for_error(&credit, SearchKind::Publik),
            SearchStop {
                message: "Your publik balance is $0.00. Or use your own search key in Settings."
                    .into(),
                link: Some("https://publikhq.com/claim/abc".into()),
                action: None,
            }
        );
        let gone = SearchStop::for_error(&SearchError::Disconnected, SearchKind::Publik);
        assert_eq!(gone.message, "publik API disconnected this computer.");
        assert_eq!(gone.action, Some(StopAction::Reconnect));
        assert_eq!(gone.link, None);
        let busy = SearchStop::for_error(&SearchError::Busy, SearchKind::Publik);
        assert_eq!(busy.message, "publik API is busy; try again in a moment");
        assert_eq!(busy.action, Some(StopAction::TryAgain));
        let slow = SearchStop::for_error(&SearchError::Timeout, SearchKind::OwnKey);
        assert_eq!(
            slow.message,
            "Brave Search did not answer within 30 seconds."
        );
        let refused = SearchStop::for_error(&SearchError::KeyRefused, SearchKind::OwnKey);
        assert_eq!(
            refused.message,
            "Brave Search did not accept the key. Check it in Settings → Providers."
        );
        assert_eq!((refused.link, refused.action), (None, None));
        assert_eq!(
            serde_json::to_value(StopAction::TryAgain).unwrap(),
            "try_again"
        );
        assert_eq!(
            serde_json::to_value(StopAction::Reconnect).unwrap(),
            "reconnect"
        );
    }

    #[test]
    fn sources_are_numbered_in_the_order_listed() {
        let source = |url: &str| Source {
            result_id: String::new(),
            url: url.into(),
            title: "t".into(),
            site: "example.org".into(),
            age: None,
            label: Label::Found,
            strength_permille: 1000,
        };
        let mut first = searched(0, Some(Label::Found));
        first.sources = vec![
            source("https://example.org/a"),
            source("https://example.org/b"),
        ];
        let mut second = searched(1, Some(Label::Found));
        second.sources = vec![source("https://example.org/c")];
        let mut report = PlagiarismReport {
            sentences: vec![first, second],
            summary: String::new(),
            not_checked: Vec::new(),
            provider: SearchKind::OwnKey,
            provider_line: String::new(),
            searches: 0,
            charge_micros: None,
            stopped_after: None,
            stop: None,
        };
        report.refresh();
        assert_eq!(report.source("p3").unwrap().url, "https://example.org/c");
        assert_eq!(report.source("p1").unwrap().url, "https://example.org/a");
        assert!(report.source("p4").is_none());
        assert_eq!(report.searches, 2);
        assert_eq!(
            report.provider_line,
            "Searched with your Brave Search API key · 2 searches"
        );
    }
}
