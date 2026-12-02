//! `dictionary.json` (docs/ARCHITECTURE.md §4): the personal dictionary, the words Harper stops
//! flagging (docs/modules/08-dictionary-styles-and-languages.md).
//!
//! ```json
//! {"version": 1, "entries": [{"term": "Redpen", "added": "2026-09-29"}]}
//! ```
//!
//! An entry is one word: letters, digits, apostrophes (`'` or `’`) and hyphens, with no white
//! space, since Harper checks words. Terms are compared exactly, so `redpen` and `Redpen` are
//! two entries, and entries keep the order they were added in. The store never reads the clock:
//! [`Dictionary::add`] and [`Dictionary::import`] take the day from the caller.
//!
//! The file is written atomically, like `settings.json`. Fields this version does not know, of
//! the file and of each entry, are written back as they were read. A file whose `version` is
//! above 1 loads read-only: every change answers [`DictError::Newer`] and the file stays as it
//! is.
//!
//! Import and export are plain UTF-8 text, one word per line; see [`Dictionary::import`] and
//! [`Dictionary::export`].

use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value};

/// The dictionary version this Redpen reads and writes.
pub const DICTIONARY_VERSION: u32 = 1;

/// One word of the dictionary and the local day (`YYYY-MM-DD`) it was added on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub term: String,
    pub added: String,
}

/// What an import did: how many words it added, and how many lines it skipped (duplicates and
/// lines that are not one word). Blank lines and `#` lines are counted nowhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ImportReport {
    pub added: usize,
    pub skipped: usize,
}

impl ImportReport {
    /// "Added 3 words, skipped 2."; `word` when exactly one was added.
    pub fn message(&self) -> String {
        let noun = if self.added == 1 { "word" } else { "words" };
        format!("Added {} {noun}, skipped {}.", self.added, self.skipped)
    }
}

/// Why the dictionary did not change. `Display` is the message the user sees.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DictError {
    #[error("That word is already in your dictionary.")]
    Duplicate,
    #[error("A dictionary entry needs a word.")]
    Empty,
    #[error("A dictionary entry is one word.")]
    NotOneWord,
    /// The file's `version` is above 1: it stays as it is.
    #[error("The dictionary was written by a newer Redpen.")]
    Newer,
    /// The file could not be read or written. The reason (an error kind, never a path) is for
    /// logs; the message does not carry it.
    #[error("The dictionary could not be saved.")]
    Io(String),
}

impl DictError {
    /// The error's name, as the interface receives it.
    pub fn kind(&self) -> &'static str {
        match self {
            DictError::Duplicate => "Duplicate",
            DictError::Empty => "Empty",
            DictError::NotOneWord => "NotOneWord",
            DictError::Newer => "Newer",
            DictError::Io(_) => "Io",
        }
    }

    /// `{"kind", "message"}`.
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).expect("an error serialises")
    }
}

/// Serialised as `{"kind", "message"}`.
impl Serialize for DictError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("kind", self.kind())?;
        map.serialize_entry("message", &self.to_string())?;
        map.end()
    }
}

/// `text` as a dictionary term: trimmed, and one word of letters, digits, apostrophes and
/// hyphens.
pub fn valid_term(text: &str) -> Result<&str, DictError> {
    let term = text.trim();
    if term.is_empty() {
        return Err(DictError::Empty);
    }
    let allowed = |c: char| c.is_alphabetic() || c.is_numeric() || matches!(c, '\'' | '’' | '-');
    if term.chars().all(allowed) {
        Ok(term)
    } else {
        Err(DictError::NotOneWord)
    }
}

/// The personal dictionary. Equality compares the entries only.
#[derive(Debug, Clone, Default)]
pub struct Dictionary {
    entries: Vec<Entry>,
    /// Each entry's fields this version does not know, by position.
    entry_extras: Vec<Map<String, Value>>,
    /// The file's fields this version does not know.
    extra: Map<String, Value>,
    /// The file's `version` is newer than this Redpen's.
    read_only: bool,
}

impl PartialEq for Dictionary {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries
    }
}

impl Eq for Dictionary {}

impl Dictionary {
    /// The file's name in the config directory.
    pub const FILE: &'static str = "dictionary.json";

    /// An empty dictionary.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads `<config_dir>/dictionary.json`; a missing file is an empty dictionary, and is not
    /// written until [`Dictionary::save`]. A file with a newer `version` loads read-only, its
    /// entries read as well as they can be.
    pub fn load(config_dir: &Path) -> Result<Self, DictError> {
        let text = match std::fs::read_to_string(config_dir.join(Self::FILE)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::new()),
            Err(e) => return Err(DictError::Io(e.kind().to_string())),
        };
        let invalid = || DictError::Io("invalid data".to_string());
        let value: Value = serde_json::from_str(&text).map_err(|_| invalid())?;
        let Value::Object(mut object) = value else {
            return Err(invalid());
        };
        let read_only = newer(object.get("version"));
        object.remove("version");
        let listed = match object.remove("entries") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(listed)) => listed,
            // A newer version may have changed the shape; read-only, nothing is lost.
            Some(_) if read_only => Vec::new(),
            Some(_) => return Err(invalid()),
        };
        let mut dictionary = Self {
            extra: object,
            read_only,
            ..Self::default()
        };
        for item in listed {
            let entry = match item {
                Value::Object(mut fields) => match fields.remove("term") {
                    Some(Value::String(term)) => {
                        let added = match fields.remove("added") {
                            Some(Value::String(added)) => added,
                            _ => String::new(),
                        };
                        Some((Entry { term, added }, fields))
                    }
                    _ => None,
                },
                _ => None,
            };
            match entry {
                Some((entry, fields)) => {
                    dictionary.entries.push(entry);
                    dictionary.entry_extras.push(fields);
                }
                None if read_only => {}
                None => return Err(invalid()),
            }
        }
        Ok(dictionary)
    }

    /// Whether the file was written by a newer Redpen, so every change is refused.
    pub fn read_only(&self) -> bool {
        self.read_only
    }

    /// Writes `<config_dir>/dictionary.json` atomically (a temporary file, then a rename), as
    /// version 1, with the unknown fields it was loaded with. Refused with [`DictError::Newer`]
    /// when this dictionary, or the file on disk, came from a newer Redpen; the file is then
    /// left as it is.
    pub fn save(&self, config_dir: &Path) -> Result<(), DictError> {
        let path = config_dir.join(Self::FILE);
        let newer_on_disk = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|v| newer(v.get("version")));
        if self.read_only || newer_on_disk {
            return Err(DictError::Newer);
        }
        let entries: Vec<Value> = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let mut fields = Map::new();
                fields.insert("term".into(), Value::from(e.term.as_str()));
                fields.insert("added".into(), Value::from(e.added.as_str()));
                for (k, v) in self.entry_extras.get(i).into_iter().flatten() {
                    fields.insert(k.clone(), v.clone());
                }
                Value::Object(fields)
            })
            .collect();
        let mut out = Map::new();
        out.insert("version".into(), Value::from(DICTIONARY_VERSION));
        out.insert("entries".into(), Value::Array(entries));
        for (k, v) in &self.extra {
            out.insert(k.clone(), v.clone());
        }
        let mut text = serde_json::to_string_pretty(&Value::Object(out)).expect("JSON serialises");
        text.push('\n');
        super::write_atomic(&path, text.as_bytes(), false)
            .map_err(|e| DictError::Io(e.kind().to_string()))
    }

    /// The entries, in the order they were added.
    pub fn list(&self) -> &[Entry] {
        &self.entries
    }

    /// The terms, in file order: what [`crate::check::Checker::with_words`] takes.
    pub fn words(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.term.clone()).collect()
    }

    /// Whether `term` is in the dictionary, compared exactly.
    pub fn contains(&self, term: &str) -> bool {
        self.entries.iter().any(|e| e.term == term)
    }

    /// Adds `term` (trimmed) with the day `added` (`YYYY-MM-DD`). Refused when the dictionary
    /// is read-only (`Newer`), the term is empty (`Empty`) or not one word (`NotOneWord`), or
    /// it is already there (`Duplicate`).
    pub fn add(&mut self, term: &str, added: &str) -> Result<(), DictError> {
        if self.read_only {
            return Err(DictError::Newer);
        }
        let term = valid_term(term)?;
        if self.contains(term) {
            return Err(DictError::Duplicate);
        }
        self.entries.push(Entry {
            term: term.to_string(),
            added: added.to_string(),
        });
        self.entry_extras.push(Map::new());
        Ok(())
    }

    /// Removes `term` (trimmed, compared exactly). True when it was there; a read-only
    /// dictionary removes nothing.
    pub fn remove(&mut self, term: &str) -> bool {
        if self.read_only {
            return false;
        }
        let term = term.trim();
        match self.entries.iter().position(|e| e.term == term) {
            Some(i) => {
                self.entries.remove(i);
                if i < self.entry_extras.len() {
                    self.entry_extras.remove(i);
                }
                true
            }
            None => false,
        }
    }

    /// Adds the words of `text`, one per line, with the day `added`. Lines are split on `\n`
    /// (a `\r` before it is dropped) and trimmed; blank lines and lines starting with `#` are
    /// ignored; a duplicate (of the dictionary or of an earlier line) and a line that is not one
    /// word are skipped. A byte-order mark at the start of the text is ignored. A read-only
    /// dictionary adds nothing: every word is skipped.
    pub fn import(&mut self, text: &str, added: &str) -> ImportReport {
        let mut report = ImportReport::default();
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        for line in text.split('\n') {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            match self.add(line, added) {
                Ok(()) => report.added += 1,
                Err(_) => report.skipped += 1,
            }
        }
        report
    }

    /// Every term followed by `\n`, sorted by the lower-cased term, ties by the term itself: the
    /// format [`Dictionary::import`] reads. An empty dictionary exports as the empty string.
    pub fn export(&self) -> String {
        let mut terms: Vec<&str> = self.entries.iter().map(|e| e.term.as_str()).collect();
        terms.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b)));
        terms.iter().flat_map(|t| [*t, "\n"]).collect()
    }
}

/// Whether a file's `version` is above this Redpen's.
fn newer(version: Option<&Value>) -> bool {
    version
        .and_then(Value::as_u64)
        .is_some_and(|v| v > u64::from(DICTIONARY_VERSION))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DAY: &str = "2026-09-29";

    fn terms(d: &Dictionary) -> Vec<&str> {
        d.list().iter().map(|e| e.term.as_str()).collect()
    }

    #[test]
    fn add_list_and_remove() {
        let mut d = Dictionary::new();
        assert!(d.list().is_empty());
        d.add("Redpen", DAY).unwrap();
        d.add("  Siobh\u{e1}n ", "2026-09-30").unwrap();
        assert_eq!(
            d.list(),
            [
                Entry {
                    term: "Redpen".into(),
                    added: DAY.into()
                },
                Entry {
                    term: "Siobh\u{e1}n".into(),
                    added: "2026-09-30".into()
                }
            ]
        );
        assert_eq!(d.words(), ["Redpen", "Siobh\u{e1}n"]);
        assert!(d.contains("Redpen") && !d.contains("redpen"));
        assert!(!d.remove("redpen"));
        assert!(d.remove("Redpen"));
        assert!(!d.remove("Redpen"));
        assert_eq!(terms(&d), ["Siobh\u{e1}n"]);
    }

    #[test]
    fn a_term_is_one_word() {
        for ok in [
            "Redpen",
            "co-op",
            "o'clock",
            "rock\u{2019}n\u{2019}roll",
            "B2B",
            "na\u{ef}ve",
            "\u{6771}\u{4eac}",
        ] {
            assert_eq!(valid_term(ok), Ok(ok), "{ok}");
        }
        assert_eq!(valid_term(" padded\t"), Ok("padded"));
        for empty in ["", "   ", "\t\n"] {
            assert_eq!(valid_term(empty), Err(DictError::Empty));
        }
        for bad in [
            "red pen",
            "red\tpen",
            "red\u{a0}pen",
            "a.b",
            "x_y",
            "C++",
            "a/b",
            "hello!",
        ] {
            assert_eq!(valid_term(bad), Err(DictError::NotOneWord), "{bad}");
        }
    }

    #[test]
    fn refusals_have_their_messages_and_kinds() {
        let mut d = Dictionary::new();
        d.add("Redpen", DAY).unwrap();
        let duplicate = d.add("Redpen", DAY).unwrap_err();
        assert_eq!(duplicate, DictError::Duplicate);
        assert_eq!(
            duplicate.to_string(),
            "That word is already in your dictionary."
        );
        // Case matters: two entries.
        d.add("redpen", DAY).unwrap();
        let empty = d.add("  ", DAY).unwrap_err();
        assert_eq!(empty.to_string(), "A dictionary entry needs a word.");
        let two = d.add("red pen", DAY).unwrap_err();
        assert_eq!(two.to_string(), "A dictionary entry is one word.");
        assert_eq!(
            two.to_json(),
            json!({"kind": "NotOneWord", "message": "A dictionary entry is one word."})
        );
        assert_eq!(
            DictError::Newer.to_json(),
            json!({"kind": "Newer", "message": "The dictionary was written by a newer Redpen."})
        );
        assert_eq!(
            DictError::Io("permission denied".into()).to_json(),
            json!({"kind": "Io", "message": "The dictionary could not be saved."})
        );
        assert_eq!(DictError::Duplicate.kind(), "Duplicate");
        assert_eq!(DictError::Empty.kind(), "Empty");
        assert_eq!(terms(&d), ["Redpen", "redpen"]);
    }

    #[test]
    fn import_counts_added_and_skipped() {
        let mut d = Dictionary::new();
        let text = "Redpen\nSiobh\u{e1}n\r\nKubernetes\nRedpen\nred pen\n\n# note\n";
        let report = d.import(text, DAY);
        assert_eq!(
            report,
            ImportReport {
                added: 3,
                skipped: 2
            }
        );
        assert_eq!(report.message(), "Added 3 words, skipped 2.");
        assert_eq!(terms(&d), ["Redpen", "Siobh\u{e1}n", "Kubernetes"]);
        assert!(d.list().iter().all(|e| e.added == DAY));
        assert_eq!(
            serde_json::to_value(report).unwrap(),
            json!({"added": 3, "skipped": 2})
        );
        // A word already in the dictionary is a duplicate too; a byte-order mark is not a word.
        let again = d.import("\u{feff}Redpen\n  Zorbleflax  ", DAY);
        assert_eq!(
            again,
            ImportReport {
                added: 1,
                skipped: 1
            }
        );
        assert_eq!(again.message(), "Added 1 word, skipped 1.");
        assert_eq!(
            ImportReport::default().message(),
            "Added 0 words, skipped 0."
        );
        assert_eq!(d.import("", DAY), ImportReport::default());
    }

    #[test]
    fn export_is_sorted_and_imports_back() {
        let mut d = Dictionary::new();
        d.import("Redpen\nSiobh\u{e1}n\nKubernetes\n", DAY);
        assert_eq!(d.export(), "Kubernetes\nRedpen\nSiobh\u{e1}n\n");
        let mut back = Dictionary::new();
        back.import(&d.export(), DAY);
        assert_eq!(terms(&back), ["Kubernetes", "Redpen", "Siobh\u{e1}n"]);
        assert_eq!(Dictionary::new().export(), "");
        // Case-insensitive order, ties by the term itself.
        let mut mixed = Dictionary::new();
        mixed.import("zeta\nalpha\nBeta\nbeta\nAlpha\n", DAY);
        assert_eq!(mixed.export(), "Alpha\nalpha\nBeta\nbeta\nzeta\n");
    }

    #[test]
    fn a_missing_file_is_empty_and_save_writes_the_architecture_format() {
        let dir = tempfile::tempdir().unwrap();
        let mut d = Dictionary::load(dir.path()).unwrap();
        assert!(d.list().is_empty() && !d.read_only());
        assert!(!dir.path().join("dictionary.json").exists());
        d.add("Redpen", DAY).unwrap();
        d.add("Siobh\u{e1}n", DAY).unwrap();
        d.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(dir.path().join("dictionary.json")).unwrap();
        assert!(text.ends_with("}\n"));
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            json!({"version": 1, "entries": [{"term": "Redpen", "added": "2026-09-29"},
                                             {"term": "Siobh\u{e1}n", "added": "2026-09-29"}]})
        );
        assert_eq!(Dictionary::load(dir.path()).unwrap(), d);
        assert!(!dir.path().join("dictionary.json.tmp").exists());
    }

    #[test]
    fn unknown_fields_survive_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let original = json!({
            "version": 1,
            "future": {"x": 1},
            "entries": [
                {"term": "Redpen", "added": "2026-09-29", "note": "the app"},
                {"term": "Zorbleflax", "added": "2026-09-30"},
                {"term": "Kubernetes", "added": "2026-10-01", "source": "import"}
            ]
        });
        std::fs::write(
            dir.path().join("dictionary.json"),
            serde_json::to_string(&original).unwrap(),
        )
        .unwrap();
        let mut d = Dictionary::load(dir.path()).unwrap();
        assert!(d.remove("Zorbleflax"));
        d.add("Siobh\u{e1}n", "2026-10-02").unwrap();
        d.save(dir.path()).unwrap();
        let written: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.path().join("dictionary.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            written,
            json!({
                "version": 1,
                "future": {"x": 1},
                "entries": [
                    {"term": "Redpen", "added": "2026-09-29", "note": "the app"},
                    {"term": "Kubernetes", "added": "2026-10-01", "source": "import"},
                    {"term": "Siobh\u{e1}n", "added": "2026-10-02"}
                ]
            })
        );
    }

    #[test]
    fn a_newer_file_is_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"version": 2, "entries": [{"term": "Redpen", "added": "2026-09-29"}, 7]}"#;
        std::fs::write(dir.path().join("dictionary.json"), text).unwrap();
        let mut d = Dictionary::load(dir.path()).unwrap();
        assert!(d.read_only());
        assert_eq!(terms(&d), ["Redpen"]);
        assert_eq!(d.add("Zorbleflax", DAY), Err(DictError::Newer));
        assert_eq!(d.add("", DAY), Err(DictError::Newer));
        assert!(!d.remove("Redpen"));
        assert_eq!(
            d.import("Zorbleflax\nKubernetes\n", DAY),
            ImportReport {
                added: 0,
                skipped: 2
            }
        );
        assert_eq!(d.save(dir.path()), Err(DictError::Newer));
        // A dictionary that was not loaded from it cannot overwrite it either.
        assert_eq!(Dictionary::new().save(dir.path()), Err(DictError::Newer));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("dictionary.json")).unwrap(),
            text
        );
    }

    #[test]
    fn a_broken_file_is_an_error_that_quotes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        for broken in [
            "{not json",
            "[]",
            r#"{"version": 1, "entries": "Redpen"}"#,
            r#"{"version": 1, "entries": [{"added": "2026-09-29"}]}"#,
        ] {
            std::fs::write(dir.path().join("dictionary.json"), broken).unwrap();
            let e = Dictionary::load(dir.path()).unwrap_err();
            assert_eq!(e.kind(), "Io", "{broken}");
            assert_eq!(e.to_string(), "The dictionary could not be saved.");
        }
        // An entry without a day still loads.
        std::fs::write(
            dir.path().join("dictionary.json"),
            r#"{"entries": [{"term": "Redpen"}]}"#,
        )
        .unwrap();
        let d = Dictionary::load(dir.path()).unwrap();
        assert_eq!(
            d.list(),
            [Entry {
                term: "Redpen".into(),
                added: String::new()
            }]
        );
    }
}
