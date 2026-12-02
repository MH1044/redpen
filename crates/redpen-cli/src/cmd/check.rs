//! `redpen check [--dialect D] [--disable C]... [--dictionary WORDS] FILE`: Harper's findings for
//! the file, as `{"findings": [...]}` (docs/modules/01-harper-check.md). With `--dictionary`,
//! the words of that file (one per line, the format the personal dictionary imports and
//! exports) are words Harper knows (docs/modules/08-dictionary-styles-and-languages.md).

use std::io::Write;

use redpen_core::check::{CheckOptions, Checker, Finding};
use redpen_core::store::Dictionary;
use serde::Serialize;

use super::{Accepts, fail, parse, print, read_text, refused};

pub const ACCEPTS: Accepts = Accepts {
    disable: true,
    runs: false,
    dictionary: true,
};

#[derive(Serialize)]
struct Output<'a> {
    findings: &'a [Finding],
}

/// The words of a dictionary file in the import format: one word per line, blank lines and
/// `#` lines ignored, duplicates and lines that are not one word left out.
fn dictionary_words(text: &str) -> Vec<String> {
    let mut dictionary = Dictionary::new();
    // The day an entry was added is not part of a check.
    dictionary.import(text, "");
    dictionary.words()
}

pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let opts = match parse("check", args, ACCEPTS) {
        Ok(opts) => opts,
        Err(failure) => return fail(failure, err),
    };
    let words = match opts.dictionary.as_deref().map(read_text) {
        Some(Ok(text)) => dictionary_words(&text),
        Some(Err(failure)) => return fail(failure, err),
        None => Vec::new(),
    };
    let text = match read_text(opts.file.as_deref().unwrap_or_default()) {
        Ok(text) => text,
        Err(failure) => return fail(failure, err),
    };
    let checker = Checker::with_words(
        CheckOptions {
            dialect: opts.dialect,
            disabled: opts.disabled,
        },
        &words,
    );
    match checker.check(&text) {
        Ok(findings) => print(
            &Output {
                findings: &findings,
            },
            out,
        ),
        Err(e) => refused(&e, out, err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn run_capturing(list: &[&str]) -> (i32, String, String) {
        let args: Vec<String> = list.iter().map(|a| a.to_string()).collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(&args, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    fn spelling_starts(out: &str) -> Vec<u64> {
        let value: Value = serde_json::from_str(out).unwrap();
        value["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["category"] == "spelling")
            .map(|f| f["span"]["chars"][0].as_u64().unwrap())
            .collect()
    }

    #[test]
    fn a_dictionary_file_stops_its_words_being_flagged() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.txt");
        std::fs::write(&input, "Zorbleflax is here.").unwrap();
        let input = input.to_str().unwrap();
        let (code, out, _) = run_capturing(&[input]);
        assert_eq!(code, 0);
        assert_eq!(spelling_starts(&out), [0]);

        let words = dir.path().join("words.txt");
        std::fs::write(&words, "# names\r\n\r\nZorbleflax\r\nred pen\r\n").unwrap();
        let (code, out, err) = run_capturing(&["--dictionary", words.to_str().unwrap(), input]);
        assert_eq!((code, err.as_str()), (0, ""));
        assert!(spelling_starts(&out).is_empty(), "{out}");
    }

    #[test]
    fn a_dictionary_file_that_cannot_be_read_is_a_usage_error() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.txt");
        std::fs::write(&input, "Hello.").unwrap();
        let missing = dir.path().join("missing.txt");
        let (code, out, err) = run_capturing(&[
            "--dictionary",
            missing.to_str().unwrap(),
            input.to_str().unwrap(),
        ]);
        assert_eq!(code, 2);
        assert!(out.is_empty());
        assert!(err.starts_with("error: could not read "), "{err}");
    }

    #[test]
    fn dictionary_files_follow_the_import_format() {
        assert_eq!(
            dictionary_words("Redpen\nSiobh\u{e1}n\n\n# note\nred pen\nRedpen\n"),
            ["Redpen", "Siobh\u{e1}n"]
        );
        assert!(dictionary_words("").is_empty());
    }
}
