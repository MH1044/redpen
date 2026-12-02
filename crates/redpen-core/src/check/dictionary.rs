//! The user's words for Harper (docs/modules/08-dictionary-styles-and-languages.md): the personal
//! dictionary's terms become a `harper_core::spell::MutableDictionary`, which
//! [`super::Checker::with_words`] adds to the merged dictionary after the curated one, so a
//! word the user added is a word Harper knows.
//!
//! Each word is appended with `append_word_str` and Harper's default word metadata: nothing is
//! claimed about its part of speech, only that it is spelled right. The list is fixed once the
//! checker is built: a change to the dictionary builds a new checker.

use std::sync::Arc;

use harper_core::DictWordMetadata;
use harper_core::spell::{Dictionary, FstDictionary, MergedDictionary, MutableDictionary};

/// The dictionary a checker lints with: Harper's curated one, then `words` when there are any.
pub(super) fn merged(words: &[String]) -> Arc<MergedDictionary> {
    let mut dictionary = MergedDictionary::new();
    dictionary.add_dictionary(FstDictionary::curated() as Arc<dyn Dictionary>);
    if let Some(user) = user_dictionary(words) {
        dictionary.add_dictionary(Arc::new(user) as Arc<dyn Dictionary>);
    }
    Arc::new(dictionary)
}

/// `words` as a Harper dictionary; `None` when no word is left after trimming, so a checker
/// without a personal dictionary is built exactly as Harper's own linter builds it.
fn user_dictionary(words: &[String]) -> Option<MutableDictionary> {
    let mut user = MutableDictionary::new();
    let mut any = false;
    for word in words.iter().map(|w| w.trim()).filter(|w| !w.is_empty()) {
        user.append_word_str(word, DictWordMetadata::default());
        any = true;
    }
    any.then_some(user)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(word: &str) -> Vec<char> {
        word.chars().collect()
    }

    #[test]
    fn the_users_words_are_words_harper_knows() {
        let none = merged(&[]);
        assert!(!none.contains_word(&chars("Zorbleflax")));
        assert!(none.contains_word(&chars("cat")));
        let with = merged(&["Zorbleflax".to_string(), " Siobh\u{e1}n ".to_string()]);
        assert!(with.contains_word(&chars("Zorbleflax")));
        assert!(with.contains_word(&chars("Siobh\u{e1}n")));
        assert!(with.contains_word(&chars("cat")));
        assert!(!with.contains_word(&chars("Zorbleflux")));
    }

    #[test]
    fn blank_words_add_no_dictionary() {
        assert!(user_dictionary(&[]).is_none());
        assert!(user_dictionary(&[String::new(), "  ".to_string()]).is_none());
        assert!(user_dictionary(&["Redpen".to_string()]).is_some());
    }
}
