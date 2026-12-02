# 08: Dictionary, styles and languages

## Goal

The user has a personal dictionary: Harper stops flagging its words, a spelling finding can be
added with one click, and the list can be managed in Settings and imported and exported as text.
Rewrites can follow a style preset (Plain English, Academic, Business). Text in other languages is
handled honestly: checks say they are English only, and rewrites keep the language.

## Depends on

01, 04, 06.

## Scope

- The personal dictionary store `dictionary.json` (docs/ARCHITECTURE.md §4): list, add, remove,
  saved atomically like `settings.json`; the Settings → Dictionary tab with add, remove, import and
  export. An entry is one word (letters, digits, apostrophes and hyphens), since Harper checks
  words.
- `Checker` takes the dictionary terms and merges them into Harper's dictionary (the pinned
  `harper-core` API for a user dictionary, recorded in Design notes); changing the dictionary
  rebuilds the checker.
- **Add to dictionary** on every Spelling finding in the popup: adds the span text as a term, then
  re-checks.
- Import and export as UTF-8 text: one word per line; blank lines and lines starting with `#`
  ignored; export sorted by term (case-insensitive), in the same format; import reports
  `{added, skipped}` with duplicates and invalid lines (more than one word) skipped.
- Style presets for Clearer, Shorter, More formal, Friendlier and Custom: the `{style}` values of
  docs/PUBLIK-INTEGRATION.md §6 (Own, Plain English, Academic, Business); a default in Settings →
  General and a selector in the popup's result view; Fix grammar ignores style. The prompt files do
  not change (the value of a placeholder does), so they stay v1; the style is part of the cache key.
- Language of the captured text by `whatlang` (at least 40 characters, reliable): non-English → the
  findings list is replaced by "Checks are available for English only. Rewrites work in your text's
  language." and `{dialect_name}` becomes `standard <Language>` (for example `standard French`).

## Files

- `crates/redpen-core/src/check/dictionary.rs`, `src/store/dictionary.rs` (store, import, export),
  `src/rewrite/styles.rs`, `src/lang.rs`
- `app/src/windows/settings/Dictionary.tsx` (list, add, remove, import, export),
  `app/src/components/StyleSelect.tsx`, `app/src/components/Findings.tsx` (Add to dictionary),
  `app/src-tauri/src/commands/dictionary.rs`
- `docs/HANDBOOK.md` (the chapter on the dictionary, presets and languages)
- Tests: `crates/redpen-core/tests/08_dictionary_styles_languages.rs`,
  `app/src/08-dictionary.test.ts`, `tests/cases/08-dictionary-styles-and-languages/`

## Interfaces

```rust
impl Checker { pub fn with_words(opts: CheckOptions, words: &[String]) -> Self; }
impl Dictionary {
    pub fn list(&self) -> &[Entry];
    pub fn add(&mut self, term: &str, added: &str) -> Result<(), DictError>;   // added: YYYY-MM-DD
    pub fn remove(&mut self, term: &str) -> bool;
    pub fn import(&mut self, text: &str, added: &str) -> ImportReport;         // {added, skipped}
    pub fn export(&self) -> String;
}
pub fn style_line(s: Style) -> &'static str;
pub fn dialect_name_for(d: Dialect, language: Option<&str>) -> String; // "British English" | "standard French"
```

Messages: "Checks are available for English only. Rewrites work in your text's language.";
dictionary "That word is already in your dictionary.", "A dictionary entry needs a word." and "A
dictionary entry is one word."; import "Added 3 words, skipped 2."; Tauri commands
`dictionary_list`, `dictionary_add`, `dictionary_remove`, `dictionary_import`, `dictionary_export`
(docs/ARCHITECTURE.md §5).

## Out of scope

- Grammar checking in languages other than English (Harper is English only at the time of writing;
  re-check before this module is implemented).
- A translated UI.

## Design notes

- Decided: presets are placeholder values, not new prompt versions, so a preset never orphans the
  cache of the others.
- Decided before implementation, so the core, the shell, the interface and their tests agree:
  - **No new dependency.** `harper-core` 3.0.0 (pinned) checks English only, as when this spec was
    written; `whatlang` is already in the build.
  - **Harper's user dictionary.** `Checker::with_words(opts, words)` puts the words into a
    `harper_core::spell::MutableDictionary` (`append_word_str` with default word metadata) and
    adds it to the `MergedDictionary` after the curated one; `Checker::new(opts)` is
    `with_words(opts, &[])`.
  - **The store** (`redpen_core::store::dictionary`, file `dictionary.json` in the config
    directory, format of docs/ARCHITECTURE.md §4):
    ```rust
    pub struct Entry { pub term: String, pub added: String }       // added: local day, YYYY-MM-DD
    pub struct ImportReport { pub added: usize, pub skipped: usize }   // Serialize; message()
    pub enum DictError { Duplicate, Empty, NotOneWord, Newer, Io(String) }
    impl Dictionary {
        pub const FILE: &'static str = "dictionary.json";
        pub fn new() -> Self;
        pub fn load(config_dir: &Path) -> Result<Self, DictError>;     // a missing file is empty
        pub fn save(&self, config_dir: &Path) -> Result<(), DictError>; // atomic, as settings.json
        pub fn words(&self) -> Vec<String>;                            // the terms, in file order
        // list, add, remove, import, export as in Interfaces
    }
    ```
    The core never reads the clock, so `add` and `import` take the day as `added` (the caller
    passes `store::db::local_day` of the injected clock). Entries keep the order they were added
    in. Unknown fields of the file and of an entry are kept on save. A file whose `version` is
    above 1 loads read-only: every change answers `Newer`.
  - **A valid term**: the text trimmed; empty is `Empty`; any white space inside, or any
    character that is not a Unicode letter, a digit, `'`, `’` or `-`, is `NotOneWord`; a term
    already in the list, compared exactly (so `redpen` and `Redpen` are two entries), is
    `Duplicate`. `remove` compares exactly too.
  - **Messages and kinds** (`DictError::kind()` and `Display`, serialised `{kind, message}`):
    `Duplicate` "That word is already in your dictionary.", `Empty` "A dictionary entry needs a
    word.", `NotOneWord` "A dictionary entry is one word.", `Newer` "The dictionary was written
    by a newer Redpen.", `Io` "The dictionary could not be saved."
  - **Import**: lines are split on `\n` (a trailing `\r` is dropped) and trimmed; blank lines
    and lines starting with `#` are ignored and counted nowhere; a valid new term is added; a
    duplicate (of the list or of an earlier line) or an invalid line is skipped.
    `ImportReport::message()` is "Added 3 words, skipped 2." and writes `word` when exactly one
    was added ("Added 1 word, skipped 0."). **Export**: every term followed by `\n`, sorted by
    the lower-cased term, ties by the term itself; an empty dictionary exports as the empty
    string.
  - **Sessions** (`redpen_core::flow::session`): `Sessions::set_words(&self, words: &[String])`
    replaces the dictionary words and drops the checker, so the next check builds a new one;
    `Sessions::add_to_dictionary(&self, id: &str, finding_id: &str, dictionary: &mut Dictionary,
    added: &str, settings: &Settings) -> Result<Session, SessionError>` adds the span text of a
    Spelling finding (a word already there is not an error), calls `set_words`, checks the
    session's text again and returns the session; the caller saves the dictionary. A finding id
    the session does not have, or one that is not Spelling, answers as `apply_fix` does for an
    unknown finding. `SessionError` gains `Dictionary(DictError)`, serialised as the wrapped
    error.
  - **Commands** (`app/src-tauri/src/commands/dictionary.rs`): `dictionary_list` → `[Entry]`;
    `dictionary_add {term}` and `dictionary_remove {term}` → the new `[Entry]`;
    `dictionary_import {text}` → `{added, skipped, message}`; `dictionary_export` → the text;
    `add_to_dictionary {session_id, finding_id}` → `Session`. Each change saves the file and
    calls `set_words`. Errors are `{kind, message}` as above. Import and export in Settings use
    the window's own file input and text only: no new plugin and no new capability
    (`core:default` stays the only grant).
  - **The popup**: event `{ type: 'add-to-dictionary'; finding_id: string }` gives the effect
    `{ call: 'add_to_dictionary'; args: { session_id, finding_id } }`; its answer comes back as
    the existing `{ type: 'fix-applied'; session }`. The button shows on Spelling findings only.
  - **Styles.** `Style` (module 04) keeps its values and its cache names (`own`,
    `plain_english`, `academic`, `business`); `style_line(s)` is the `{style}` value, the same
    text as `Style::sentence`. `Style::parse(name) -> Option<Style>` accepts the cache names and
    the same with hyphens (`plain-english`). The CLI's `--style` takes them all; anything else
    is "Unknown style \"x\". Use own, plain-english, academic or business." (replacing the
    sentence that offered only `own`).
  - **The default style** is a new setting, `rewrite.default_style` (`"own"` by default), in
    `settings.json` and Settings → General. `Sessions::rewrite` keeps its signature and uses the
    default; `Sessions::rewrite_with_style(id, action, instruction, variant, style: Style,
    settings)` takes one. The `rewrite` command gains an optional `style`; `RewriteResult` gains
    `style` (what was used). Reducer: the `rewrite` effect's `args` gain `style?: Style`
    (`type Style = 'own' | 'plain_english' | 'academic' | 'business'`); event `{ type: 'style';
    style: Style }` in the result view runs the same action again with that style and `variant`
    0, and Another version keeps the style; after Fix grammar the selector is not shown and the
    event does nothing.
  - **Languages.** The rewrite engine names the language itself: `dialect_name_for(dialect,
    lang::detect(text))` on the text as captured gives `{dialect_name}`: the dialect's name
    when no language is reliably detected or it is English, otherwise `standard <Language>`
    with `whatlang`'s English name. `dialect_name(d)` stays as it is. The cache input's
    `dialect` holds the same choice (the dialect's name as before for English, `standard
    French` otherwise), so no earlier English cache key moves. Requests for texts in other
    languages change with this module: the cases of earlier modules that send such a text now
    carry `standard <Language>`, and each is listed in the commit.
  - **The English-only notice**: `redpen_core::lang::ENGLISH_ONLY` is "Checks are available for
    English only. Rewrites work in your text's language." When a session's text is reliably in
    another language (`english` false), `findings` is empty, the session carries `check_notice`
    with that sentence (left out for English), and the popup shows it in place of the findings
    list. `redpen check` on the command line is unchanged.
  - **The command line.** `redpen check --dictionary FILE` reads FILE in the import format (one
    word per line) and checks with those words; `redpen prompt` and `redpen rewrite` take the
    four `--style` values.
- Decided during implementation:
  - **Where things live.** `Style`, `style_line` and `UnknownStyle` are in
    `redpen_core::rewrite::styles` (re-exported from `redpen_core::rewrite`, and `Style` from
    `rewrite::actions` as before); `dialect_name_for` is beside `dialect_name` in
    `rewrite::actions`, re-exported from `redpen_core::rewrite`. `check/dictionary.rs` builds the
    merged dictionary; when no word is given no user dictionary is added, so a checker without a
    personal dictionary is built exactly as Harper's own linter builds it and the findings of
    module 01 do not move.
  - **Harper's lookup.** A word is appended as typed; whether a differently capitalised form
    (`zorbleflax` for `Zorbleflax`) is also accepted is Harper's own rule, and the dictionary
    makes no promise about it.
  - **A valid term**, precisely: every character satisfies Rust's `char::is_alphabetic` or
    `char::is_numeric`, or is `'`, `’` or `-`. A letter written with a separate combining accent
    (decomposed text) is therefore not one word; text typed on Windows and Linux is composed, and
    no normalisation library is added for the rare other case.
  - **Import** also ignores a byte-order mark at the start of the text, which Windows editors
    write. On a read-only dictionary `Dictionary::import` adds nothing and counts every word as
    skipped; `Dictionary::remove` removes nothing and answers `false`. The commands answer
    `Newer` before either is tried.
  - **Loading.** A `dictionary.json` that is not the documented shape answers `Io` (with a
    reason that is an error kind, never file content); the app then runs with an empty
    dictionary for that start and logs the kind. An entry without `added` loads with an empty
    day. Unknown fields are kept from the file as it was loaded.
  - **Saving.** Every command changes a copy, saves it, and only then keeps it and calls
    `set_words`, so a change that could not be written changes nothing in memory.
    `dictionary_remove` of a word that is not there answers the unchanged list and writes
    nothing; `dictionary_import` writes only when it added a word. After a change in Settings
    the checker is built again in the background, so the next popup is as quick as before.
  - **`add_to_dictionary`** runs off the window's thread, since it builds the checker again
    before it answers. Its errors go through the same path as the other session commands. The
    reducer takes the event wherever the findings are shown (the check, consent, first-run and
    error views) and ignores it while a rewrite runs or its result is shown; a refusal arrives
    as the existing `command-failed` and shows the error view.
  - **A session's language is judged again** after each fix and after Add to dictionary, on
    the text as it then is, so `english` and `check_notice` always describe the text shown. A
    text over the length limit is refused whatever its language.
  - **Settings.** The setting is the object `rewrite: {default_style}` in `settings.json`; a
    file from before this module has none and reads as `own`. docs/ARCHITECTURE.md §4 and §5
    are updated for the setting, `check_notice`, `style`, the dictionary commands' results and
    errors, and `add_to_dictionary`.
  - **The interface.** The tabs are General, Providers, Privacy, Dictionary, About (the order
    of docs/PRODUCT.md §5). Settings → Dictionary lists the words sorted as the export sorts
    them, whatever order they were added in. The style selector is labelled "Style" in the
    popup and "Default style" in Settings → General, with the options Own, Plain English,
    Academic, Business. In the result view it shows the style the last call named, else the
    one the result says it used. A style chosen in the popup lasts for that result (Another
    version and Try again keep it); the next action starts from the default again.
  - **Export** hands the text to the web view as a download named `redpen-dictionary.txt` and
    also shows it in a read-only field to copy, because whether a web view saves a download
    differs between WebView2 and WebKitGTK and no file-dialog plugin is added. Saving the file
    is checked by hand on both platforms before a release (the manual list).
  - **The command line.** `--dictionary` is accepted by `redpen check` only. `--style` goes
    through `Style::parse`, so the names with underscores are accepted too.
  - **Earlier cases.** No golden case of an earlier module sends a text that is reliably in
    another language through `redpen prompt` or `redpen rewrite`, so no recording or expected
    file of modules 00 to 07 changed. Four tests of earlier modules changed with the schema
    and the interface: module 02's two tests of the full `settings.json` gained
    `rewrite.default_style`, and module 06's two view tests now expect the Dictionary tab and
    the second selector in Settings → General.

## Acceptance tests

Code tests in `crates/redpen-core/tests/08_dictionary_styles_languages.rs`; goldens (`redpen check`
with a dictionary file, `redpen prompt` with `--style`) in
`tests/cases/08-dictionary-styles-and-languages/`; Vitest in `app/src/08-dictionary.test.ts`.

1. `Zorbleflax is here.` has a Spelling finding on `Zorbleflax`; with `Zorbleflax` in the
   dictionary it has none.
2. Add to dictionary on that finding → the dictionary holds `Zorbleflax` and the re-check has no
   finding at that span.
3. Importing `Redpen`, `Siobhán`, `Kubernetes`, `Redpen` (duplicate), `red pen` (two words,
   invalid), a blank line and `# note` → added 3, skipped 2, "Added 3 words, skipped 2."
4. `export` of that dictionary is exactly `Kubernetes\nRedpen\nSiobhán\n`; importing it into an
   empty dictionary gives the same entries.
5. `redpen prompt --action clearer --style plain-english` → the system message contains
   `Style: Plain English: short sentences, everyday words, active voice, no jargon.`; the same for
   Academic and Business; Fix grammar's request is identical whatever the style.
6. The cache key of Clearer differs between Own and Business for the same text.
7. A 200-character French paragraph → the English-only message instead of findings; the Clearer
   request contains `Use standard French spelling.`; an English answer to it → the language warning.
8. The style selector in the result view re-runs the action with the chosen preset (reducer test).
9. `dictionary_add` of `Redpen` twice → "That word is already in your dictionary."; an empty term →
   "A dictionary entry needs a word."; `red pen` → "A dictionary entry is one word."; after
   `dictionary_remove` of `Zorbleflax`, test 1's sentence has its Spelling finding again;
   `dictionary.json` round trips with an unknown field kept.

## Status

Done (2026-12-02)
