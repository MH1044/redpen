//! `redpen release-check --version V [--root DIR]` (docs/modules/10-packaging-and-release.md):
//! what the Release workflow asks before it builds anything, and what
//! `scripts/release-check.sh` runs from the repository root.
//!
//! In this order it looks for the release notes `docs/releases/<version>.md`; compares the
//! version with `Cargo.toml` (`[workspace.package]`), `app/src-tauri/tauri.conf.json` and
//! `app/package.json`; and reads `app/src-tauri/publik-app-token.txt`, which holds a token when
//! a line that is not a comment starts with `pat_`. Every refusal goes to standard error, one
//! a line, and the exit code is 1; with none it prints `Release check passed for <version>.`
//! and exits 0. A leading `v` on the version is accepted (a tag is `v0.5.0`). The token's value
//! is never printed. Usage errors exit 2.

use std::io::Write;
use std::path::Path;

use super::{Failure, GATE_FAILED, OK, fail};

/// The refusal when no usable app token is in the token file.
pub const TOKEN_MISSING: &str = "Publik app token missing; see docs/PUBLIK-INTEGRATION.md §2.";

/// The three files that carry the version, as a refusal names them, with their paths.
const VERSION_FILES: [(&str, &str); 3] = [
    ("Cargo.toml", "Cargo.toml"),
    ("tauri.conf.json", "app/src-tauri/tauri.conf.json"),
    ("package.json", "app/package.json"),
];

/// The token file, relative to the repository root.
const TOKEN_FILE: &str = "app/src-tauri/publik-app-token.txt";

/// The notes of `version`, relative to the repository root.
pub fn notes_path(version: &str) -> String {
    format!("docs/releases/{version}.md")
}

/// `version` without a leading `v`, when what is left is a version: digits and dots, with an
/// optional pre-release or build part of letters, digits, dots and hyphens. Anything else
/// (a path, an empty string) is `None`.
pub fn tag_version(version: &str) -> Option<&str> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let core = version.split(['-', '+']).next().unwrap_or("");
    let numbers: Vec<&str> = core.split('.').collect();
    let numeric = numbers.len() == 3
        && numbers
            .iter()
            .all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    let plain = version
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    (numeric && plain && !version.contains("..")).then_some(version)
}

/// The `version` of `[workspace.package]` in a `Cargo.toml`.
pub fn workspace_version(cargo_toml: &str) -> Option<String> {
    let mut inside = false;
    for line in cargo_toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[workspace.package]";
            continue;
        }
        if !inside {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "version" {
            continue;
        }
        let value = value.split('#').next().unwrap_or("").trim();
        let value = value.strip_prefix('"')?.strip_suffix('"')?;
        return Some(value.to_string());
    }
    None
}

/// The top-level `version` of a JSON file (`tauri.conf.json`, `package.json`).
pub fn json_version(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    value.get("version")?.as_str().map(str::to_string)
}

/// Whether the token file holds an app token: a line that is neither empty nor a `#` comment
/// and starts with `pat_` followed by something.
pub fn holds_token(token_file: &str) -> bool {
    token_file
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .any(|line| {
            line.strip_prefix("pat_")
                .is_some_and(|rest| !rest.is_empty())
        })
}

/// Every reason the repository at `root` cannot be released as `version`, in the order of the
/// module's specification; empty when it can.
pub fn refusals(root: &Path, version: &str) -> Vec<String> {
    let mut out = Vec::new();
    let notes = notes_path(version);
    if !root.join(&notes).is_file() {
        out.push(format!("{notes} is missing."));
    }
    for (name, path) in VERSION_FILES {
        let found = std::fs::read_to_string(root.join(path))
            .ok()
            .and_then(|text| {
                if name == "Cargo.toml" {
                    workspace_version(&text)
                } else {
                    json_version(&text)
                }
            });
        match found {
            Some(found) if found == version => {}
            Some(found) => out.push(format!("Version mismatch: tag {version}, {name} {found}.")),
            None => out.push(format!(
                "Version mismatch: tag {version}, {name} has no version."
            )),
        }
    }
    let token = std::fs::read_to_string(root.join(TOKEN_FILE)).unwrap_or_default();
    if !holds_token(&token) {
        out.push(TOKEN_MISSING.to_string());
    }
    out
}

/// `--version V [--root DIR]`.
fn parse(args: &[String]) -> Result<(String, String), Failure> {
    let mut version = None;
    let mut root = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| Failure::usage(format!("{flag} needs a value. Run redpen --help.")))
        };
        match arg.as_str() {
            "--version" => version = Some(value("--version")?),
            "--root" => root = Some(value("--root")?),
            other => {
                return Err(Failure::usage(format!(
                    "unknown argument {other}. Run redpen --help."
                )));
            }
        }
    }
    let given = version.ok_or_else(|| {
        Failure::usage("release-check needs --version. Run redpen --help.".to_string())
    })?;
    let version = tag_version(&given).ok_or_else(|| {
        Failure::usage(format!(
            "--version takes a version such as 0.5.0, not {given}."
        ))
    })?;
    Ok((version.to_string(), root.unwrap_or_else(|| ".".into())))
}

pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let (version, root) = match parse(args) {
        Ok(parsed) => parsed,
        Err(failure) => return fail(failure, err),
    };
    let refusals = refusals(Path::new(&root), &version);
    if refusals.is_empty() {
        let _ = writeln!(out, "Release check passed for {version}.");
        return OK;
    }
    for refusal in &refusals {
        let _ = writeln!(err, "{refusal}");
    }
    GATE_FAILED
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repository with every file a release of 0.5.0 needs. The token is a made-up
    /// placeholder, put together here so that no token-shaped text stands in this file.
    fn repository() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("docs/releases")).unwrap();
        std::fs::create_dir_all(root.join("app/src-tauri")).unwrap();
        std::fs::write(root.join("docs/releases/0.5.0.md"), "# Redpen 0.5.0\n").unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"0.5.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("app/src-tauri/tauri.conf.json"),
            "{\"productName\": \"Redpen\", \"version\": \"0.5.0\"}\n",
        )
        .unwrap();
        std::fs::write(
            root.join("app/package.json"),
            "{\"name\": \"redpen-app\", \"version\": \"0.5.0\"}\n",
        )
        .unwrap();
        std::fs::write(
            root.join(TOKEN_FILE),
            format!("# The app token.\n{}{}\n", "pat_", "placeholder"),
        )
        .unwrap();
        dir
    }

    fn run_in(root: &Path, version: &str) -> (i32, String, String) {
        let args: Vec<String> = ["--version", version, "--root", root.to_str().unwrap()]
            .iter()
            .map(|a| a.to_string())
            .collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(&args, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn a_complete_repository_passes() {
        let dir = repository();
        assert_eq!(
            run_in(dir.path(), "0.5.0"),
            (
                0,
                "Release check passed for 0.5.0.\n".to_string(),
                String::new()
            )
        );
        // A tag's leading v is accepted.
        assert_eq!(
            run_in(dir.path(), "v0.5.0").1,
            "Release check passed for 0.5.0.\n"
        );
    }

    #[test]
    fn missing_notes_are_refused() {
        let dir = repository();
        std::fs::remove_file(dir.path().join("docs/releases/0.5.0.md")).unwrap();
        assert_eq!(
            run_in(dir.path(), "0.5.0"),
            (
                1,
                String::new(),
                "docs/releases/0.5.0.md is missing.\n".to_string()
            )
        );
    }

    #[test]
    fn each_file_with_another_version_is_named() {
        let dir = repository();
        std::fs::write(
            dir.path().join("app/src-tauri/tauri.conf.json"),
            "{\"version\": \"0.4.2\"}",
        )
        .unwrap();
        assert_eq!(
            run_in(dir.path(), "0.5.0"),
            (
                1,
                String::new(),
                "Version mismatch: tag 0.5.0, tauri.conf.json 0.4.2.\n".to_string()
            )
        );
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[package]\nversion = \"9.9.9\"\n[workspace.package]\nversion = \"0.4.2\" # old\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("app/package.json"),
            "{\"version\": \"0.4.1\"}",
        )
        .unwrap();
        assert_eq!(
            run_in(dir.path(), "0.5.0").2,
            "Version mismatch: tag 0.5.0, Cargo.toml 0.4.2.\n\
             Version mismatch: tag 0.5.0, tauri.conf.json 0.4.2.\n\
             Version mismatch: tag 0.5.0, package.json 0.4.1.\n"
        );
    }

    #[test]
    fn a_file_without_a_version_is_refused() {
        let dir = repository();
        std::fs::write(dir.path().join("app/package.json"), "{}").unwrap();
        std::fs::remove_file(dir.path().join("Cargo.toml")).unwrap();
        assert_eq!(
            run_in(dir.path(), "0.5.0").2,
            "Version mismatch: tag 0.5.0, Cargo.toml has no version.\n\
             Version mismatch: tag 0.5.0, package.json has no version.\n"
        );
    }

    #[test]
    fn a_token_file_without_a_token_is_refused() {
        let dir = repository();
        for placeholder in [
            "# No publik API app token yet.\n",
            "",
            "\n\n",
            "pat_\n",
            "token\n",
            "# pat_commented\n",
        ] {
            std::fs::write(dir.path().join(TOKEN_FILE), placeholder).unwrap();
            assert_eq!(
                run_in(dir.path(), "0.5.0"),
                (
                    1,
                    String::new(),
                    "Publik app token missing; see docs/PUBLIK-INTEGRATION.md §2.\n".to_string()
                ),
                "{placeholder:?}"
            );
        }
        std::fs::remove_file(dir.path().join(TOKEN_FILE)).unwrap();
        assert_eq!(run_in(dir.path(), "0.5.0").2, format!("{TOKEN_MISSING}\n"));
    }

    #[test]
    fn every_refusal_is_printed_in_order_and_the_token_never_is() {
        let dir = repository();
        std::fs::remove_file(dir.path().join("docs/releases/0.5.0.md")).unwrap();
        let (code, out, err) = run_in(dir.path(), "0.6.0");
        assert_eq!(code, 1);
        assert!(out.is_empty());
        assert_eq!(
            err,
            "docs/releases/0.6.0.md is missing.\n\
             Version mismatch: tag 0.6.0, Cargo.toml 0.5.0.\n\
             Version mismatch: tag 0.6.0, tauri.conf.json 0.5.0.\n\
             Version mismatch: tag 0.6.0, package.json 0.5.0.\n"
        );
        let (_, out, err) = run_in(dir.path(), "0.5.0");
        assert!(!out.contains("placeholder") && !err.contains("placeholder"));
    }

    #[test]
    fn usage_errors_exit_2() {
        let run_args = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            let mut out = Vec::new();
            let mut err = Vec::new();
            let code = run(&args, &mut out, &mut err);
            assert!(out.is_empty());
            (code, String::from_utf8(err).unwrap())
        };
        assert_eq!(
            run_args(&[]),
            (
                2,
                "error: release-check needs --version. Run redpen --help.\n".to_string()
            )
        );
        assert_eq!(
            run_args(&["--version"]).1,
            "error: --version needs a value. Run redpen --help.\n"
        );
        assert_eq!(
            run_args(&["0.5.0"]).1,
            "error: unknown argument 0.5.0. Run redpen --help.\n"
        );
        for bad in ["", "v", "latest", "0.5", "../0.5.0", "0.5.0/x", "0.5.0 "] {
            assert_eq!(
                run_args(&["--version", bad]),
                (
                    2,
                    format!("error: --version takes a version such as 0.5.0, not {bad}.\n")
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn versions_are_read_as_written() {
        assert_eq!(tag_version("v1.2.3"), Some("1.2.3"));
        assert_eq!(tag_version("1.2.3-beta.1"), Some("1.2.3-beta.1"));
        assert_eq!(
            workspace_version("[workspace.package]\nversion = \"0.1.0\"\n").as_deref(),
            Some("0.1.0")
        );
        assert_eq!(workspace_version("[package]\nversion = \"0.1.0\"\n"), None);
        assert_eq!(
            json_version("{\"version\": \"0.1.0\"}").as_deref(),
            Some("0.1.0")
        );
        assert_eq!(json_version("{\"version\": 1}"), None);
        assert_eq!(json_version("not json"), None);
    }
}
