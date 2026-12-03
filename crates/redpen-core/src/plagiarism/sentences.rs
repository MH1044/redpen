//! Sentences and their words (docs/modules/09-plagiarism-check.md, Scope 2).
//!
//! A text splits at Unicode UAX #29 sentence boundaries. A sentence's span is the piece between
//! two boundaries without the white space at either end, so the report's underline never runs
//! under the space between two sentences. A piece without a word (a line of dashes, a lone
//! ellipsis) is not a sentence. Words are UAX #29 words that contain a letter or a digit
//! ([`crate::words::is_word`]).

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::words::is_word;

/// One sentence: its byte span in the text and the byte span of each of its words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    pub start: usize,
    pub end: usize,
    pub words: Vec<Range<usize>>,
}

/// The sentences of `text`, in order.
pub fn sentences(text: &str) -> Vec<Sentence> {
    text.split_sentence_bound_indices()
        .filter_map(|(start, piece)| {
            let words: Vec<Range<usize>> = piece
                .split_word_bound_indices()
                .filter(|(_, w)| is_word(w))
                .map(|(at, w)| start + at..start + at + w.len())
                .collect();
            let lead = piece.len() - piece.trim_start().len();
            (!words.is_empty()).then(|| Sentence {
                start: start + lead,
                end: start + piece.trim_end().len(),
                words,
            })
        })
        .collect()
}

/// How much of a sentence must lie inside quotation marks for it to count as quoted: 80%.
pub const QUOTED_PERCENT: usize = 80;

/// Whether at least 80% of the sentence's words lie between a pair of quotation marks: `"…"`,
/// `“…”` or `«…»`. An opening mark with no closing mark in the same sentence quotes nothing.
pub fn is_quoted(text: &str, s: &Sentence) -> bool {
    let mut pairs: Vec<Range<usize>> = Vec::new();
    // The closing mark being waited for, and where its opening mark ended.
    let mut open: Option<(char, usize)> = None;
    for (at, c) in text[s.start..s.end].char_indices() {
        let at = s.start + at;
        match (open, c) {
            (Some((closer, from)), c) if c == closer => {
                pairs.push(from..at);
                open = None;
            }
            (None, '"') => open = Some(('"', at + c.len_utf8())),
            (None, '“') => open = Some(('”', at + c.len_utf8())),
            (None, '«') => open = Some(('»', at + c.len_utf8())),
            _ => {}
        }
    }
    let inside = s
        .words
        .iter()
        .filter(|w| pairs.iter().any(|p| p.start <= w.start && w.end <= p.end))
        .count();
    inside * 100 >= QUOTED_PERCENT * s.words.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_follow_uax_29_and_cover_their_words() {
        let text = "Coral reefs are old. They grow slowly, by 2.5 cm a year!  Is that fast?";
        let found = sentences(text);
        let pieces: Vec<&str> = found.iter().map(|s| &text[s.start..s.end]).collect();
        assert_eq!(
            pieces,
            [
                "Coral reefs are old.",
                "They grow slowly, by 2.5 cm a year!",
                "Is that fast?"
            ]
        );
        assert_eq!(found[0].words.len(), 4);
        // "2.5" is one word, and punctuation is none.
        let second: Vec<&str> = found[1].words.iter().map(|w| &text[w.clone()]).collect();
        assert_eq!(
            second,
            ["They", "grow", "slowly", "by", "2.5", "cm", "a", "year"]
        );
    }

    #[test]
    fn a_piece_without_a_word_is_not_a_sentence() {
        assert!(sentences("").is_empty());
        assert!(sentences(" \n ... \n").is_empty());
        let text = "One two.\n---\n  Three four.\n";
        let found = sentences(text);
        assert_eq!(found.len(), 2);
        assert_eq!(&text[found[1].start..found[1].end], "Three four.");
    }

    #[test]
    fn quoted_means_four_fifths_of_the_words_inside_one_pair_of_marks() {
        let quoted = |text: &str| {
            let s = sentences(text);
            assert_eq!(s.len(), 1, "{text}");
            is_quoted(text, &s[0])
        };
        // 9 of 10 words inside the marks.
        assert!(quoted(
            "Darwin “reefs are built by the smallest of living creatures”."
        ));
        assert!(quoted(
            "\"Reefs are built by the smallest of living creatures\" indeed."
        ));
        assert!(quoted("«Les récifs sont bâtis par de petits animaux» ici."));
        // 4 of 5 is exactly 80%.
        assert!(quoted("He “went there and back”."));
        // 3 of 6 is not.
        assert!(!quoted("He said “there and back” twice."));
        // An opening mark alone quotes nothing.
        assert!(!quoted("He said “there and back again and again."));
        assert!(!quoted("Nothing here is quoted at all."));
    }
}
