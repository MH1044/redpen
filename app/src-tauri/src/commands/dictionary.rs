//! Dictionary commands (docs/ARCHITECTURE.md §5, docs/modules/08-dictionary-styles-and-languages.md):
//! `dictionary_list`, `dictionary_add`, `dictionary_remove`, `dictionary_import`,
//! `dictionary_export` for Settings → Dictionary, and `add_to_dictionary` for the popup's button
//! on a Spelling finding.
//!
//! The rules are in [`DictionaryService`], without Tauri: it holds the personal dictionary read
//! from `dictionary.json` at start, and every change is saved first, then kept and handed to
//! the checker ([`Sessions::set_words`]), so a change that could not be written changes nothing.
//! Errors reach the interface as `{kind, message}`. Import and export pass text only: the
//! Settings window reads and writes the file itself, so no command takes a path.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use redpen_core::clock::Clock;
use redpen_core::flow::{Session, SessionError, Sessions};
use redpen_core::provider::ProviderResolver;
use redpen_core::store::{DictError, Dictionary, Entry, ImportReport, Settings, local_day};
use serde::Serialize;
use tauri::State;

use super::CommandError;
use crate::AppState;

impl From<DictError> for CommandError {
    fn from(e: DictError) -> Self {
        CommandError(e.to_json())
    }
}

/// What `dictionary_import` returns: the counts and the sentence that reports them
/// ("Added 3 words, skipped 2.").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportView {
    pub added: usize,
    pub skipped: usize,
    pub message: String,
}

impl From<ImportReport> for ImportView {
    fn from(report: ImportReport) -> Self {
        Self {
            added: report.added,
            skipped: report.skipped,
            message: report.message(),
        }
    }
}

/// The personal dictionary in memory, its file, and the sessions whose checker uses its words.
pub struct DictionaryService {
    dictionary: Mutex<Dictionary>,
    config_dir: PathBuf,
    sessions: Arc<Sessions>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for DictionaryService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DictionaryService")
            .field("entries", &self.lock().list().len())
            .finish_non_exhaustive()
    }
}

impl DictionaryService {
    /// Reads `dictionary.json` from `config_dir` and gives its words to the checker of
    /// `sessions`. A file that cannot be read leaves the dictionary empty for this run.
    pub fn new(config_dir: &Path, sessions: Arc<Sessions>, clock: Arc<dyn Clock>) -> Self {
        let dictionary = Dictionary::load(config_dir).unwrap_or_else(|e| {
            tracing::warn!(error = e.kind(), "dictionary.json could not be read");
            Dictionary::new()
        });
        sessions.set_words(&dictionary.words());
        Self {
            dictionary: Mutex::new(dictionary),
            config_dir: config_dir.to_path_buf(),
            sessions,
            clock,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Dictionary> {
        self.dictionary.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Today, as the clock's local day (`YYYY-MM-DD`): what a new entry's `added` holds.
    fn today(&self) -> String {
        local_day(self.clock.now_ms(), self.clock.utc_offset_minutes())
    }

    /// Saves `next`, then keeps it and gives its words to the checker.
    fn commit(&self, current: &mut Dictionary, next: Dictionary) -> Result<(), DictError> {
        next.save(&self.config_dir)?;
        self.sessions.set_words(&next.words());
        *current = next;
        Ok(())
    }

    /// The entries, in the order they were added.
    pub fn list(&self) -> Vec<Entry> {
        self.lock().list().to_vec()
    }

    /// Adds `term`; the new list.
    pub fn add(&self, term: &str) -> Result<Vec<Entry>, DictError> {
        let mut current = self.lock();
        let mut next = current.clone();
        next.add(term, &self.today())?;
        self.commit(&mut current, next)?;
        Ok(current.list().to_vec())
    }

    /// Removes `term`; the new list. A term that is not there changes nothing.
    pub fn remove(&self, term: &str) -> Result<Vec<Entry>, DictError> {
        let mut current = self.lock();
        if current.read_only() {
            return Err(DictError::Newer);
        }
        let mut next = current.clone();
        if next.remove(term) {
            self.commit(&mut current, next)?;
        }
        Ok(current.list().to_vec())
    }

    /// Adds the words of `text` (one per line); how many were added and skipped.
    pub fn import(&self, text: &str) -> Result<ImportView, DictError> {
        let mut current = self.lock();
        if current.read_only() {
            return Err(DictError::Newer);
        }
        let mut next = current.clone();
        let report = next.import(text, &self.today());
        if report.added > 0 {
            self.commit(&mut current, next)?;
        }
        Ok(report.into())
    }

    /// The dictionary as text, one word per line, sorted.
    pub fn export(&self) -> String {
        self.lock().export()
    }

    /// Add to dictionary in the popup: the word of Spelling finding `finding_id` of session
    /// `session_id` is added and saved, and the session comes back checked again.
    pub fn add_from_finding(
        &self,
        session_id: &str,
        finding_id: &str,
        settings: &Settings,
    ) -> Result<Session, SessionError> {
        let mut current = self.lock();
        let before = current.list().len();
        let mut next = current.clone();
        let today = self.today();
        let added = self
            .sessions
            .add_to_dictionary(session_id, finding_id, &mut next, &today, settings);
        let changed = next.list().len() != before;
        let saved = match added {
            Ok(session) if changed => next
                .save(&self.config_dir)
                .map(|()| session)
                .map_err(SessionError::from),
            other => other,
        };
        match saved {
            Ok(session) => {
                *current = next;
                Ok(session)
            }
            Err(e) => {
                if changed {
                    // The word was not saved: the checker goes back to the words that are.
                    self.sessions.set_words(&current.words());
                }
                Err(e)
            }
        }
    }
}

#[tauri::command]
pub fn dictionary_list(state: State<'_, AppState>) -> Vec<Entry> {
    state.dictionary.list()
}

#[tauri::command]
pub fn dictionary_add(
    state: State<'_, AppState>,
    term: String,
) -> Result<Vec<Entry>, CommandError> {
    let entries = state.dictionary.add(&term)?;
    crate::warm_checker(&state, state.settings.get());
    Ok(entries)
}

#[tauri::command]
pub fn dictionary_remove(
    state: State<'_, AppState>,
    term: String,
) -> Result<Vec<Entry>, CommandError> {
    let entries = state.dictionary.remove(&term)?;
    crate::warm_checker(&state, state.settings.get());
    Ok(entries)
}

#[tauri::command]
pub fn dictionary_import(
    state: State<'_, AppState>,
    text: String,
) -> Result<ImportView, CommandError> {
    let report = state.dictionary.import(&text)?;
    crate::warm_checker(&state, state.settings.get());
    Ok(report)
}

#[tauri::command]
pub fn dictionary_export(state: State<'_, AppState>) -> String {
    state.dictionary.export()
}

/// The popup's Add to dictionary. The check runs again with the new word before the session
/// comes back, so this command does not run on the window's thread.
#[tauri::command(rename_all = "snake_case")]
pub async fn add_to_dictionary(
    state: State<'_, AppState>,
    session_id: String,
    finding_id: String,
) -> Result<Session, CommandError> {
    let settings = state.settings.get();
    state
        .dictionary
        .add_from_finding(&session_id, &finding_id, &settings)
        .map_err(|e| super::session::session_error(&e, state.resolver.tier_context().claim_state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use redpen_core::check::Category;
    use redpen_core::clock::{FakeClock, FakeSleeper, Sleeper};
    use redpen_core::net::FakeTransport;
    use redpen_core::platform::FakeCapture;
    use redpen_core::provider::{AiClient, FixedResolver, NoopStatusSink, ResolvedProvider};
    use redpen_core::store::Db;
    use serde_json::{Value, json};

    /// 2026-09-29 12:00 UTC, in milliseconds.
    const NOON: i64 = 1_790_683_200_000;

    fn sessions(selection: &str) -> Arc<Sessions> {
        let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(NOON));
        let sleeper: Arc<dyn Sleeper> = Arc::new(FakeSleeper::new());
        let ai = Arc::new(AiClient::new(
            Arc::new(FakeTransport::scripted(Vec::new())),
            Db::open_in_memory().unwrap(),
            clock.clone(),
            sleeper.clone(),
            Arc::new(NoopStatusSink),
        ));
        Arc::new(Sessions::new(
            Arc::new(FakeCapture::new().with_selection(selection)),
            ai,
            Arc::new(FixedResolver::new(ResolvedProvider::fake())),
            clock,
            sleeper,
        ))
    }

    fn service(dir: &Path, sessions: Arc<Sessions>) -> DictionaryService {
        DictionaryService::new(dir, sessions, Arc::new(FakeClock::at(NOON)))
    }

    fn terms(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.term.as_str()).collect()
    }

    fn file(dir: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join("dictionary.json")).unwrap())
            .unwrap()
    }

    fn has_spelling(s: &Session, word: &str) -> bool {
        let start = s.text[..s.text.find(word).unwrap()].chars().count();
        s.findings
            .iter()
            .any(|f| f.category == Category::Spelling && f.span.chars.0 == start)
    }

    #[test]
    fn add_and_remove_save_the_file_and_answer_the_new_list() {
        let dir = tempfile::tempdir().unwrap();
        let s = service(dir.path(), sessions("Hello."));
        assert!(s.list().is_empty());
        assert!(!dir.path().join("dictionary.json").exists());
        let entries = s.add(" Redpen ").unwrap();
        assert_eq!(
            entries,
            [Entry {
                term: "Redpen".into(),
                added: "2026-09-29".into()
            }]
        );
        assert_eq!(
            file(dir.path()),
            json!({"version": 1, "entries": [{"term": "Redpen", "added": "2026-09-29"}]})
        );
        assert_eq!(
            terms(&s.add("Zorbleflax").unwrap()),
            ["Redpen", "Zorbleflax"]
        );
        assert_eq!(terms(&s.remove("Redpen").unwrap()), ["Zorbleflax"]);
        // A term that is not there changes nothing.
        assert_eq!(terms(&s.remove("Redpen").unwrap()), ["Zorbleflax"]);
        assert_eq!(file(dir.path())["entries"].as_array().unwrap().len(), 1);
        // The next start reads it back.
        assert_eq!(
            terms(&service(dir.path(), sessions("Hello.")).list()),
            ["Zorbleflax"]
        );
    }

    #[test]
    fn refusals_reach_the_interface_as_kind_and_message() {
        let dir = tempfile::tempdir().unwrap();
        let s = service(dir.path(), sessions("Hello."));
        s.add("Redpen").unwrap();
        let cases = [
            (
                "Redpen",
                "Duplicate",
                "That word is already in your dictionary.",
            ),
            ("", "Empty", "A dictionary entry needs a word."),
            ("red pen", "NotOneWord", "A dictionary entry is one word."),
        ];
        for (term, kind, message) in cases {
            let e = CommandError::from(s.add(term).unwrap_err());
            assert_eq!(e.0, json!({"kind": kind, "message": message}), "{term:?}");
        }
        assert_eq!(terms(&s.list()), ["Redpen"]);
    }

    #[test]
    fn import_reports_and_export_gives_the_sorted_text() {
        let dir = tempfile::tempdir().unwrap();
        let s = service(dir.path(), sessions("Hello."));
        let report = s
            .import("Redpen\nSiobh\u{e1}n\nKubernetes\nRedpen\nred pen\n\n# note\n")
            .unwrap();
        assert_eq!(
            serde_json::to_value(&report).unwrap(),
            json!({"added": 3, "skipped": 2, "message": "Added 3 words, skipped 2."})
        );
        assert_eq!(s.export(), "Kubernetes\nRedpen\nSiobh\u{e1}n\n");
        assert_eq!(file(dir.path())["entries"].as_array().unwrap().len(), 3);
        let nothing = s.import("# only a note\n").unwrap();
        assert_eq!(nothing.message, "Added 0 words, skipped 0.");
    }

    #[test]
    fn a_newer_file_refuses_every_change() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"version": 2, "entries": [{"term": "Redpen", "added": "2026-09-29"}]}"#;
        std::fs::write(dir.path().join("dictionary.json"), text).unwrap();
        let s = service(dir.path(), sessions("Hello."));
        assert_eq!(terms(&s.list()), ["Redpen"]);
        let newer = json!({"kind": "Newer",
                           "message": "The dictionary was written by a newer Redpen."});
        assert_eq!(
            CommandError::from(s.add("Zorbleflax").unwrap_err()).0,
            newer
        );
        assert_eq!(CommandError::from(s.remove("Redpen").unwrap_err()).0, newer);
        assert_eq!(
            CommandError::from(s.import("Zorbleflax").unwrap_err()).0,
            newer
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("dictionary.json")).unwrap(),
            text
        );
    }

    #[tokio::test]
    async fn the_checker_follows_the_dictionary() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = sessions("Zorbleflax is here.");
        let s = service(dir.path(), sessions.clone());
        let settings = Settings::default();
        let opened = sessions.open(&settings).await.unwrap();
        assert!(has_spelling(&opened, "Zorbleflax"));

        // Add to dictionary on the finding: saved, and the session has no finding there.
        let finding = opened
            .findings
            .iter()
            .find(|f| f.category == Category::Spelling)
            .unwrap()
            .id
            .clone();
        let after = s.add_from_finding(&opened.id, &finding, &settings).unwrap();
        assert!(!has_spelling(&after, "Zorbleflax"));
        assert_eq!(
            file(dir.path()),
            json!({"version": 1, "entries": [{"term": "Zorbleflax", "added": "2026-09-29"}]})
        );
        // The same press again finds no such finding and leaves the dictionary alone.
        let stale = s
            .add_from_finding(&opened.id, &finding, &settings)
            .unwrap_err();
        assert_eq!(stale.kind(), "StaleFinding");
        assert_eq!(terms(&s.list()), ["Zorbleflax"]);

        // Removed in Settings: the next check flags the word again.
        s.remove("Zorbleflax").unwrap();
        let again = sessions.open(&settings).await.unwrap();
        assert!(has_spelling(&again, "Zorbleflax"));
        // Added in Settings: gone again, and a new start reads the file.
        s.add("Zorbleflax").unwrap();
        let known = sessions.open(&settings).await.unwrap();
        assert!(!has_spelling(&known, "Zorbleflax"));
    }
}
