//! The phrase searched for a sentence (docs/modules/09-plagiarism-check.md, Scope 3).
//!
//! Every window of L = min(12, words) consecutive words is a candidate, except one that overlaps
//! a span of the redaction detector ([`crate::redact::find_spans`]). The window with the most
//! words of 6 or more characters wins, the earliest on a tie. The query is the window's words as
//! written, joined by single spaces, inside double quotes, so the search is for the exact phrase.

use std::ops::Range;

use super::PHRASE_WORDS;

/// A word this long or longer counts towards a window's score.
pub const LONG_WORD_CHARS: usize = 6;

/// The longest query a search takes, in characters, quotes included (publik API's limit).
pub const MAX_QUERY_CHARS: usize = 400;

/// The query for a sentence whose words are at `words` in `text`, or `None` when every window
/// overlaps one of `private` (the redaction detector's spans for the whole text).
pub fn choose(text: &str, words: &[Range<usize>], private: &[Range<usize>]) -> Option<String> {
    let len = words.len().min(PHRASE_WORDS);
    if len == 0 {
        return None;
    }
    let mut best: Option<(usize, usize)> = None;
    for first in 0..=words.len() - len {
        let window = &words[first..first + len];
        let (start, end) = (window[0].start, window[len - 1].end);
        if private.iter().any(|p| p.start < end && start < p.end) {
            continue;
        }
        let score = window
            .iter()
            .filter(|w| text[(*w).clone()].chars().count() >= LONG_WORD_CHARS)
            .count();
        // Strictly greater, so the earliest window keeps a tie.
        if best.is_none_or(|(_, top)| score > top) {
            best = Some((first, score));
        }
    }
    let (first, _) = best?;
    query(text, &words[first..first + len])
}

/// The words inside double quotes; over 400 characters, words are dropped from the end.
fn query(text: &str, window: &[Range<usize>]) -> Option<String> {
    let mut kept = window.len();
    loop {
        if kept == 0 {
            return None;
        }
        let phrase: Vec<&str> = window[..kept].iter().map(|w| &text[w.clone()]).collect();
        let q = format!("\"{}\"", phrase.join(" "));
        if q.chars().count() <= MAX_QUERY_CHARS {
            return Some(q);
        }
        kept -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::super::sentences::sentences;
    use super::*;
    use crate::redact::find_spans;

    fn chosen(text: &str) -> Option<String> {
        let s = sentences(text);
        assert_eq!(s.len(), 1, "{text}");
        choose(text, &s[0].words, &find_spans(text))
    }

    #[test]
    fn a_short_sentence_is_searched_whole() {
        assert_eq!(
            chosen("Coral reefs grow slowly, over many thousands of years.").as_deref(),
            Some("\"Coral reefs grow slowly over many thousands of years\"")
        );
    }

    #[test]
    fn the_window_with_the_most_long_words_wins_and_ties_go_to_the_earliest() {
        // 14 words; windows start at 0, 1 and 2. Long words (6 or more characters): "biggest"
        // (index 1), "structures" (10), "anywhere" (12), "planet" (13). Window 0 holds 2,
        // window 1 holds 3, window 2 holds 3: the earlier of the two best, window 1.
        let text = "The biggest reef is a big one and one of structures made anywhere planet.";
        assert_eq!(
            chosen(text).as_deref(),
            Some("\"biggest reef is a big one and one of structures made anywhere\"")
        );
        // All windows equal: the first.
        let flat = "a b c d e f g h i j k l m n.";
        assert_eq!(chosen(flat).as_deref(), Some("\"a b c d e f g h i j k l\""));
    }

    #[test]
    fn a_window_over_private_details_is_never_chosen() {
        // 16 words; the address is words 2 and 3, so only the window from word 4 is free of it.
        let text = "Write to ana@example.com today because the committee considered everything remarkably thoroughly yesterday afternoon without delay.";
        assert_eq!(
            chosen(text).as_deref(),
            Some(
                "\"today because the committee considered everything remarkably thoroughly yesterday afternoon without delay\""
            )
        );
    }

    #[test]
    fn no_window_free_of_private_details_gives_none() {
        // Ten words with a nine-digit number in the middle: every window of ten holds it.
        assert_eq!(
            chosen("Please quote order number 123456789 when you write to us."),
            None
        );
    }

    #[test]
    fn a_query_over_400_characters_loses_words_from_its_end() {
        let long = "a".repeat(60);
        let text = format!("{}.", [long.as_str(); 9].join(" "));
        let q = chosen(&text).unwrap();
        // Six words of 60 characters, five spaces and two quotes: 367; a seventh would be 428.
        assert_eq!(q.chars().count(), 367);
        assert!(q.starts_with('"') && q.ends_with('"'));
    }
}
