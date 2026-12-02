//! Style presets (docs/modules/08-dictionary-styles-and-languages.md): the `{style}` values of
//! docs/PUBLIK-INTEGRATION.md §6 for Clearer, Shorter, More formal, Friendlier and Custom.
//!
//! A preset is the value of a placeholder, never a new prompt version, so choosing one leaves the
//! prompt files as they are and the answers cached for the other presets in place. The preset is
//! part of the cache key. Fix grammar keeps the author's style by definition and ignores it.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A style preset (`{style}`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    #[default]
    Own,
    PlainEnglish,
    Academic,
    Business,
}

impl Style {
    /// Every preset, in the order the selectors show them.
    pub const ALL: [Style; 4] = [
        Style::Own,
        Style::PlainEnglish,
        Style::Academic,
        Style::Business,
    ];

    /// The snake-case name the cache input and `settings.json` hold: `own`, `plain_english`,
    /// `academic`, `business`.
    pub fn as_str(self) -> &'static str {
        match self {
            Style::Own => "own",
            Style::PlainEnglish => "plain_english",
            Style::Academic => "academic",
            Style::Business => "business",
        }
    }

    /// What the selectors call it: "Own", "Plain English", "Academic", "Business".
    pub fn label(self) -> &'static str {
        match self {
            Style::Own => "Own",
            Style::PlainEnglish => "Plain English",
            Style::Academic => "Academic",
            Style::Business => "Business",
        }
    }

    /// The `{style}` value.
    pub fn sentence(self) -> &'static str {
        match self {
            Style::Own => "Keep the author's own style.",
            Style::PlainEnglish => {
                "Plain English: short sentences, everyday words, active voice, no jargon."
            }
            Style::Academic => {
                "Academic: precise and formal, no contractions, hedged only where the text hedges."
            }
            Style::Business => {
                "Business: concise and courteous, the request or decision first, no filler."
            }
        }
    }

    /// The preset named by [`Self::as_str`], or the same name written with hyphens
    /// (`plain-english`), as the command line takes it.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|s| s.as_str() == name || s.as_str().replace('_', "-") == name)
    }
}

impl fmt::Display for Style {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The `{style}` value of preset `s`: the same text as [`Style::sentence`].
pub fn style_line(s: Style) -> &'static str {
    s.sentence()
}

/// A style name that is not one of the four.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Unknown style \"{0}\". Use own, plain-english, academic or business.")]
pub struct UnknownStyle(pub String);

impl FromStr for Style {
    type Err = UnknownStyle;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or_else(|| UnknownStyle(s.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_are_the_section_6_values() {
        assert_eq!(style_line(Style::Own), "Keep the author's own style.");
        assert_eq!(
            style_line(Style::PlainEnglish),
            "Plain English: short sentences, everyday words, active voice, no jargon."
        );
        assert_eq!(
            style_line(Style::Academic),
            "Academic: precise and formal, no contractions, hedged only where the text hedges."
        );
        assert_eq!(
            style_line(Style::Business),
            "Business: concise and courteous, the request or decision first, no filler."
        );
        for s in Style::ALL {
            assert_eq!(style_line(s), s.sentence());
        }
    }

    #[test]
    fn names_parse_with_underscores_and_hyphens() {
        for s in Style::ALL {
            assert_eq!(Style::parse(s.as_str()), Some(s));
            assert_eq!(Style::parse(&s.as_str().replace('_', "-")), Some(s));
            assert_eq!(
                serde_json::to_value(s).unwrap(),
                serde_json::json!(s.as_str())
            );
            assert_eq!(s.to_string(), s.as_str());
        }
        assert_eq!(Style::parse("plain-english"), Some(Style::PlainEnglish));
        assert_eq!(Style::parse("Plain English"), None);
        assert_eq!(Style::parse(""), None);
        assert_eq!(
            "formal".parse::<Style>().unwrap_err().to_string(),
            "Unknown style \"formal\". Use own, plain-english, academic or business."
        );
    }

    #[test]
    fn the_labels_are_the_selectors_words() {
        let labels: Vec<&str> = Style::ALL.iter().map(|s| s.label()).collect();
        assert_eq!(labels, ["Own", "Plain English", "Academic", "Business"]);
        assert_eq!(Style::default(), Style::Own);
    }
}
