//! Matching a searched phrase against a result's snippet, on this computer
//! (docs/modules/09-plagiarism-check.md, Scope 6).
//!
//! Query and snippet are normalised alike: HTML tags removed and the five entities `&amp; &lt;
//! &gt; &quot; &#39;` decoded, NFKC, lower case, curly quotes and apostrophes made straight, then
//! cut into words (UAX #29 words with a letter or digit). The strength is the share of the
//! query's distinct word 3-grams that the snippet holds too (containment over shingles, Broder
//! 1997). Labels are decided on the strength in thousandths, computed in integers, so a report
//! never depends on floating-point rounding.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::words::word_tokens;

/// The words of a 3-gram.
pub const SHINGLE_WORDS: usize = 3;
/// **Found on the web** from this strength, in thousandths.
pub const FOUND_PERMILLE: u32 = 600;
/// **Similar text** from this strength, in thousandths.
pub const SIMILAR_PERMILLE: u32 = 300;

/// What a result (and, by its strongest result, a sentence) is labelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Label {
    /// "Found on the web": strength 0.6 or more.
    Found,
    /// "Similar text": strength 0.3 or more.
    Similar,
}

impl Label {
    /// The label as the report shows it.
    pub fn text(self) -> &'static str {
        match self {
            Label::Found => "Found on the web",
            Label::Similar => "Similar text",
        }
    }

    /// The label for a strength in thousandths; `None` below 300, where a result is not shown.
    pub fn for_permille(permille: u32) -> Option<Self> {
        if permille >= FOUND_PERMILLE {
            Some(Label::Found)
        } else if permille >= SIMILAR_PERMILLE {
            Some(Label::Similar)
        } else {
            None
        }
    }
}

static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^<>]*>").expect("a pattern"));
static ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&(?:amp|lt|gt|quot|#39);").expect("a pattern"));

/// The normalised words of a query or a snippet.
pub fn normalise(text: &str) -> Vec<String> {
    let without_tags = TAG.replace_all(text, "");
    // One pass, so `&amp;lt;` becomes `&lt;` and no further.
    let decoded = ENTITY.replace_all(&without_tags, |c: &regex::Captures<'_>| match &c[0] {
        "&amp;" => "&",
        "&lt;" => "<",
        "&gt;" => ">",
        "&quot;" => "\"",
        _ => "'",
    });
    let folded: String = decoded
        .nfkc()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            '‘' | '’' => '\'',
            '“' | '”' => '"',
            other => other,
        })
        .collect();
    word_tokens(&folded)
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The distinct 3-grams of `words`.
fn shingles(words: &[String]) -> HashSet<&[String]> {
    words.windows(SHINGLE_WORDS).collect()
}

/// How many of the query's distinct word 3-grams the snippet shares, and how many the query has.
pub fn shared(query: &str, snippet: &str) -> (usize, usize) {
    let q = normalise(query);
    let s = normalise(snippet);
    let wanted = shingles(&q);
    let held = shingles(&s);
    (wanted.intersection(&held).count(), wanted.len())
}

/// The strength in thousandths, rounded down: `shared × 1000 / total`. A query with fewer than
/// three words has no 3-gram and strength 0.
pub fn permille(query: &str, snippet: &str) -> u32 {
    let (shared, total) = shared(query, snippet);
    if total == 0 {
        return 0;
    }
    u32::try_from(shared * 1000 / total).unwrap_or(1000)
}

/// Shared word 3-grams ÷ the query's word 3-grams, from 0.0 to 1.0.
pub fn strength(query: &str, snippet: &str) -> f32 {
    let (shared, total) = shared(query, snippet);
    if total == 0 {
        return 0.0;
    }
    shared as f32 / total as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUERY: &str = "\"largest coral reef system lies off the coast of Queensland\"";

    #[test]
    fn identical_text_has_strength_one() {
        let snippet = "Largest coral reef system lies off the coast of Queensland.";
        assert_eq!(shared(QUERY, snippet), (8, 8));
        assert_eq!(permille(QUERY, snippet), 1000);
        assert!((strength(QUERY, snippet) - 1.0).abs() < 1e-6);
        assert_eq!(Label::for_permille(1000), Some(Label::Found));
    }

    #[test]
    fn six_consecutive_words_of_ten_give_one_half() {
        // The query's ten words have eight 3-grams; six words in a row share four of them.
        let snippet = "Elsewhere, a coral reef system lies off the shore of another country.";
        assert_eq!(shared(QUERY, snippet), (4, 8));
        assert_eq!(permille(QUERY, snippet), 500);
        assert!((strength(QUERY, snippet) - 0.5).abs() < 1e-6);
        assert_eq!(Label::for_permille(500), Some(Label::Similar));
    }

    #[test]
    fn labels_change_at_600_and_300() {
        assert_eq!(Label::for_permille(600), Some(Label::Found));
        assert_eq!(Label::for_permille(599), Some(Label::Similar));
        assert_eq!(Label::for_permille(300), Some(Label::Similar));
        assert_eq!(Label::for_permille(299), None);
        assert_eq!(Label::Found.text(), "Found on the web");
        assert_eq!(Label::Similar.text(), "Similar text");
        assert_eq!(serde_json::to_value(Label::Found).unwrap(), "found");
    }

    #[test]
    fn tags_entities_case_and_curly_marks_do_not_count() {
        assert_eq!(
            normalise("The <strong>largest</strong> reef &amp; its “fish” don’t &lt;hide&gt;"),
            ["the", "largest", "reef", "its", "fish", "don't", "hide"]
        );
        let snippet =
            "the <strong>largest coral reef</strong> system lies off the coast of Queensland";
        assert_eq!(permille(QUERY, snippet), 1000);
        let q = "\"salt &amp; pepper and nothing else\"";
        assert_eq!(permille(q, "Salt &amp; pepper and nothing else"), 1000);
        assert_eq!(permille(q, "Salt & pepper and nothing else"), 1000);
        // NFKC: full-width letters and ligatures compare as their plain forms.
        assert_eq!(normalise("ｒｅｅｆ ﬁsh"), ["reef", "fish"]);
        // An entity is decoded once.
        assert_eq!(normalise("a &amp;lt; b"), ["a", "lt", "b"]);
    }

    #[test]
    fn a_query_under_three_words_has_no_strength() {
        assert_eq!(shared("\"coral reef\"", "coral reef"), (0, 0));
        assert_eq!(permille("\"coral reef\"", "coral reef"), 0);
        assert_eq!(strength("\"coral reef\"", "coral reef"), 0.0);
    }

    #[test]
    fn a_repeated_3_gram_counts_once() {
        // "a b c a b c" has four 3-grams, three of them distinct.
        assert_eq!(shared("\"a b c a b c\"", "a b c"), (1, 3));
    }
}
