//! The plagiarism check's work on this computer (docs/modules/09-plagiarism-check.md): cutting
//! a selection into sentences ([`sentences`]), choosing one short phrase per sentence that
//! holds no private details ([`phrase`]), choosing at most eight of them ([`select`]), comparing
//! the search results' snippets with the phrases ([`matching`]), the report ([`report`]) and
//! citations ([`cite`]).
//!
//! [`plan`] is everything that happens before a search: it is pure, sends nothing, and says for
//! every sentence whether it will be searched and with which query. The searching itself is
//! [`crate::flow::plagiarism`]. Only the queries of the plan ever leave the computer: at most 8,
//! each a quoted window of at most 12 words that overlaps nothing the redaction detector
//! matches, and no result page is ever requested (invariant 13).

pub mod cite;
pub mod matching;
pub mod phrase;
pub mod report;
pub mod select;
pub mod sentences;

use serde::{Deserialize, Serialize};

pub use crate::store::settings::CitationStyle;
pub use cite::{Date, cite};
pub use matching::{Label, strength};
pub use report::{
    DISCLAIMER, NOTHING_TO_CHECK, PlagiarismReport, ReportSentence, SearchStop, Source, StopAction,
};

use crate::redact::find_spans;
use crate::words::{group_thousands, words};

/// The fewest words a selection needs for a check.
pub const MIN_WORDS: usize = 40;
/// The most words a check takes.
pub const MAX_WORDS: usize = 1500;
/// The most searches one check sends.
pub const MAX_SEARCHES: usize = 8;
/// The most words in a searched phrase.
pub const PHRASE_WORDS: usize = 12;
/// How many results each search asks for.
pub const RESULTS_PER_SEARCH: u8 = 5;
/// The fewest words a sentence needs to be searched.
pub const MIN_SENTENCE_WORDS: usize = 8;

/// The button's tooltip. It names no amount of money (docs/modules/11-publik-sign-in-and-usage.md,
/// Scope 10).
pub const BUTTON_TOOLTIP: &str = "Up to 8 searches with publik API";

/// What the check says when neither way of searching is set up and the consent was cancelled.
/// Nothing is sent.
pub const NEEDS_SEARCH_PROVIDER: &str =
    "Plagiarism checks need publik API or a Brave Search API key (Settings → Providers).";

/// The search consent's title.
pub const SEARCH_CONSENT_TITLE: &str = "Choose how Redpen searches the web";
/// The search consent's data-path sentence: exactly what a check sends.
pub const SEARCH_DATA_PATH: &str = "A plagiarism check sends up to eight short phrases from the text you selected, each at most twelve words, to a web search, and nothing else. It runs only when you press Plagiarism check.";
/// The search consent's cost line, once publik API is set up on this computer.
pub const SEARCH_COST_LINE: &str = "Each search uses some of your publik plan, at most 8 a check.";

/// What the search consent shows: with no publik credential yet, publik's disclosure; with one,
/// the cost line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchConsentInfo {
    pub title: String,
    pub data_path: String,
    pub disclosure: Option<String>,
    pub cost_line: Option<String>,
}

/// The search consent's strings. `disclosure` is publik's own disclosure, shown verbatim while
/// this computer has no publik credential.
pub fn search_consent_info(has_credential: bool, disclosure: &str) -> SearchConsentInfo {
    SearchConsentInfo {
        title: SEARCH_CONSENT_TITLE.to_string(),
        data_path: SEARCH_DATA_PATH.to_string(),
        disclosure: (!has_credential).then(|| disclosure.to_string()),
        cost_line: has_credential.then(|| SEARCH_COST_LINE.to_string()),
    }
}

/// What happens to one sentence. Serialised with a `state` tag in snake case:
/// `{"state":"search","query":"\"…\""}`, `{"state":"too_short"}` and so on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SentenceState {
    /// Searched, with this query: the phrase inside double quotes.
    Search { query: String },
    /// Fewer than 8 words.
    TooShort,
    /// At least 80% of its words lie inside quotation marks: "Quoted, not checked".
    Quoted,
    /// Every candidate phrase overlaps private details: "Not checked: contains private
    /// details".
    PrivateDetails,
    /// Searchable, but not among the eight this check searches.
    NotSelected,
}

/// One sentence of the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedSentence {
    /// Among all sentences, from 0.
    pub index: usize,
    /// Byte offsets in the text, of the sentence itself: the white space between two sentences
    /// belongs to neither.
    pub start: usize,
    pub end: usize,
    /// How many words it has.
    pub words: usize,
    pub state: SentenceState,
}

/// What a check will do, before anything is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlagiarismPlan {
    pub sentences: Vec<PlannedSentence>,
    /// How many searchable sentences are not searched (`NotSelected`).
    pub not_searched: usize,
}

impl PlagiarismPlan {
    /// The queries the check sends, in text order: at most 8.
    pub fn queries(&self) -> Vec<&str> {
        self.sentences
            .iter()
            .filter_map(|s| match &s.state {
                SentenceState::Search { query } => Some(query.as_str()),
                _ => None,
            })
            .collect()
    }
}

/// Why a selection cannot be checked. Nothing is sent. `Display` is the message the interface
/// shows; serialised as `{"kind", "message"}`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlagiarismError {
    #[error(
        "Select at least {} words for a plagiarism check (this selection has {}).",
        group_thousands(MIN_WORDS),
        group_thousands(*words)
    )]
    TooFew { words: usize },
    #[error(
        "Select at most {} words for a plagiarism check (this selection has {}).",
        group_thousands(MAX_WORDS),
        group_thousands(*words)
    )]
    TooMany { words: usize },
}

impl PlagiarismError {
    /// `TooFew` or `TooMany`.
    pub fn kind(&self) -> &'static str {
        match self {
            PlagiarismError::TooFew { .. } => "TooFew",
            PlagiarismError::TooMany { .. } => "TooMany",
        }
    }

    /// `{"kind", "message"}`.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({"kind": self.kind(), "message": self.to_string()})
    }
}

impl Serialize for PlagiarismError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}

/// The plan for `text`: its sentences, the phrase of each one that can be searched, and the
/// eight (at most) that will be. `TooFew` under 40 words, `TooMany` over 1,500.
pub fn plan(text: &str) -> Result<PlagiarismPlan, PlagiarismError> {
    let total = words(text);
    if total < MIN_WORDS {
        return Err(PlagiarismError::TooFew { words: total });
    }
    if total > MAX_WORDS {
        return Err(PlagiarismError::TooMany { words: total });
    }
    let private = find_spans(text);
    let mut planned: Vec<PlannedSentence> = sentences::sentences(text)
        .iter()
        .enumerate()
        .map(|(index, s)| {
            let state = if s.words.len() < MIN_SENTENCE_WORDS {
                SentenceState::TooShort
            } else if sentences::is_quoted(text, s) {
                SentenceState::Quoted
            } else {
                match phrase::choose(text, &s.words, &private) {
                    Some(query) => SentenceState::Search { query },
                    None => SentenceState::PrivateDetails,
                }
            };
            PlannedSentence {
                index,
                start: s.start,
                end: s.end,
                words: s.words.len(),
                state,
            }
        })
        .collect();

    let searchable: Vec<usize> = planned
        .iter()
        .filter(|s| matches!(s.state, SentenceState::Search { .. }))
        .map(|s| s.index)
        .collect();
    let chosen = select::spread(searchable.len());
    let mut not_searched = 0;
    for (position, &index) in searchable.iter().enumerate() {
        if !chosen.contains(&position) {
            planned[index].state = SentenceState::NotSelected;
            not_searched += 1;
        }
    }
    Ok(PlagiarismPlan {
        sentences: planned,
        not_searched,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sentence of `n` words, numbered so that no two are alike, the first one capitalised
    /// (a full stop followed by a lower-case letter does not end a sentence).
    fn sentence(tag: &str, n: usize) -> String {
        let mut words: Vec<String> = (0..n).map(|i| format!("{tag}word{i}")).collect();
        words[0] = format!("{}{}", tag[..1].to_uppercase(), &words[0][1..]);
        format!("{}.", words.join(" "))
    }

    #[test]
    fn under_40_and_over_1500_words_are_refused_with_their_messages() {
        let few = plan(&sentence("a", 23)).unwrap_err();
        assert_eq!(few, PlagiarismError::TooFew { words: 23 });
        assert_eq!(
            few.to_string(),
            "Select at least 40 words for a plagiarism check (this selection has 23)."
        );
        let many = plan(&sentence("a", 1812)).unwrap_err();
        assert_eq!(
            many.to_string(),
            "Select at most 1,500 words for a plagiarism check (this selection has 1,812)."
        );
        assert_eq!(
            serde_json::to_value(&many).unwrap(),
            serde_json::json!({"kind": "TooMany",
                "message": "Select at most 1,500 words for a plagiarism check (this selection has 1,812)."})
        );
        assert!(plan(&sentence("a", 40)).is_ok());
        assert!(plan(&sentence("a", 1500)).is_ok());
        assert_eq!(plan(&sentence("a", 39)).unwrap_err().kind(), "TooFew");
        assert_eq!(plan(&sentence("a", 1501)).unwrap_err().kind(), "TooMany");
    }

    #[test]
    fn sentences_get_their_states() {
        let text = [
            sentence("a", 5),
            sentence("b", 8),
            sentence("c", 20),
            // 9 of 11 words inside the marks.
            "He wrote “q1 q2 q3 q4 q5 q6 q7 q8 q9”.".to_string(),
            // Ten words with a nine-digit number in the middle.
            "Please quote order number 123456789 when you write to us.".to_string(),
        ]
        .join(" ");
        let p = plan(&text).unwrap();
        let states: Vec<&str> = p
            .sentences
            .iter()
            .map(|s| match s.state {
                SentenceState::Search { .. } => "search",
                SentenceState::TooShort => "too_short",
                SentenceState::Quoted => "quoted",
                SentenceState::PrivateDetails => "private_details",
                SentenceState::NotSelected => "not_selected",
            })
            .collect();
        assert_eq!(
            states,
            ["too_short", "search", "search", "quoted", "private_details"]
        );
        assert_eq!(p.not_searched, 0);
        assert_eq!(p.sentences[2].words, 20);
        assert_eq!(p.queries().len(), 2);
        assert_eq!(
            p.queries()[0],
            "\"Bword0 bword1 bword2 bword3 bword4 bword5 bword6 bword7\""
        );
        // A 20-word sentence gives a 12-word phrase.
        assert_eq!(p.queries()[1].split(' ').count(), 12);
        // Spans cover the text in order.
        assert_eq!(p.sentences[0].start, 0);
        assert_eq!(p.sentences[4].end, text.len());
    }

    #[test]
    fn of_23_searchable_sentences_eight_are_spread_across_the_text() {
        let text: Vec<String> = (0..23).map(|i| sentence(&format!("s{i}x"), 8)).collect();
        let p = plan(&text.join(" ")).unwrap();
        let searched: Vec<usize> = p
            .sentences
            .iter()
            .filter(|s| matches!(s.state, SentenceState::Search { .. }))
            .map(|s| s.index)
            .collect();
        assert_eq!(searched, [0, 3, 6, 9, 13, 16, 19, 22]);
        assert_eq!(p.not_searched, 15);
        assert_eq!(p.queries().len(), 8);
    }

    #[test]
    fn states_serialise_with_a_state_tag() {
        assert_eq!(
            serde_json::to_value(SentenceState::Search {
                query: "\"a b\"".into()
            })
            .unwrap(),
            serde_json::json!({"state": "search", "query": "\"a b\""})
        );
        for (state, name) in [
            (SentenceState::TooShort, "too_short"),
            (SentenceState::Quoted, "quoted"),
            (SentenceState::PrivateDetails, "private_details"),
            (SentenceState::NotSelected, "not_selected"),
        ] {
            assert_eq!(
                serde_json::to_value(&state).unwrap(),
                serde_json::json!({"state": name})
            );
        }
    }

    #[test]
    fn the_consent_shows_the_disclosure_or_the_cost_line() {
        let first = search_consent_info(false, "DISCLOSURE");
        assert_eq!(first.title, "Choose how Redpen searches the web");
        assert_eq!(
            first.data_path,
            "A plagiarism check sends up to eight short phrases from the text you selected, each at most twelve words, to a web search, and nothing else. It runs only when you press Plagiarism check."
        );
        assert_eq!(first.disclosure.as_deref(), Some("DISCLOSURE"));
        assert_eq!(first.cost_line, None);
        let later = search_consent_info(true, "DISCLOSURE");
        assert_eq!(later.disclosure, None);
        assert_eq!(
            later.cost_line.as_deref(),
            Some("Each search uses some of your publik plan, at most 8 a check.")
        );
    }

    #[test]
    fn no_query_overlaps_private_details_or_exceeds_twelve_words() {
        let text = format!(
            "{} Write to ana@example.com or call 020 7946 0958 about the remarkable considerations everybody mentioned yesterday afternoon without hesitation or any delay. {}",
            sentence("a", 20),
            sentence("b", 20)
        );
        let p = plan(&text).unwrap();
        for q in p.queries() {
            assert!(q.starts_with('"') && q.ends_with('"'), "{q}");
            assert!(words(q) <= PHRASE_WORDS, "{q}");
            assert!(!q.contains("ana") && !q.contains("7946"), "{q}");
        }
        assert_eq!(p.queries().len(), 3);
    }
}
