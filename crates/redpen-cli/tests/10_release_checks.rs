//! Module 10 tests of the release check and of the files a release is built from
//! (docs/modules/10-packaging-and-release.md, Acceptance tests). A test named `tNN_…` covers
//! acceptance test NN, and `e_…` an error path or a Design note the list leaves implicit. The
//! update check, starting with the system and the About list are in
//! app/src-tauri/tests/10_release.rs.
//!
//! Expected values come from the spec: the three refusal sentences, their order, the exit codes
//! and the passing line of `redpen release-check`; the limit of the listing summary; the
//! reserved example domains of the host list; the bundle targets and the installer jobs. The
//! folders the release check reads are built here in a temporary directory, so every refusal is
//! true by construction (tests/cases/10-packaging-and-release/REFERENCE.md). Nothing is taken
//! from Redpen's own output, and nothing here builds an installer or reaches the network.
//!
//! Acceptance tests 8 and 9 run real installers and are CI jobs; the tests of them here read
//! the workflow files and check that the jobs are written as the spec describes.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use regex::Regex;
use serde_json::Value;

const REDPEN: &str = env!("CARGO_BIN_EXE_redpen");

/// The refusal for a missing token, whatever the version.
const TOKEN_MISSING: &str = "Publik app token missing; see docs/PUBLIK-INTEGRATION.md §2.";

/// The placeholder token file: one comment line and no token.
const PLACEHOLDER: &str = "# No publik API app token yet: the maintainer adds it once.\n";

// ---------------------------------------------------------------------------------------------
// Helpers

/// The repository root: the first ancestor of this crate that holds the workspace Cargo.toml.
fn repo_root() -> PathBuf {
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    loop {
        if let Ok(text) = fs::read_to_string(dir.join("Cargo.toml"))
            && text.contains("[workspace]")
        {
            return dir;
        }
        assert!(dir.pop(), "no workspace Cargo.toml above the crate");
    }
}

fn read(relative: &str) -> String {
    let path = repo_root().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{relative} could not be read: {e}"))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// An invented app token in the shape of a real one, put together at run time so that no token
/// is written in this file.
fn fake_token() -> String {
    format!("pat_{}_{}", "redpen", "0a1b2c3d4e5f6g7h8i9j")
}

/// What a folder to release from holds. `None` leaves the file out.
struct Tree {
    notes_for: Option<&'static str>,
    cargo: &'static str,
    tauri: &'static str,
    package: &'static str,
    token_file: Option<String>,
}

impl Tree {
    /// A folder ready to release `version`: notes, three equal versions and a token.
    fn ready(version: &'static str) -> Self {
        Tree {
            notes_for: Some(version),
            cargo: version,
            tauri: version,
            package: version,
            token_file: Some(format!("{}\n", fake_token())),
        }
    }

    fn build(&self) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let root = dir.path();
        let write = |relative: &str, content: String| {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().expect("a parent")).expect("folders are made");
            fs::write(&path, content).expect("the file is written");
        };
        // The workspace version is the one under [workspace.package]; the version of a
        // dependency below it is another number on purpose.
        write(
            "Cargo.toml",
            format!(
                "[workspace]\nresolver = \"3\"\nmembers = []\n\n[workspace.package]\nversion = \"{}\"\nedition = \"2024\"\n\n[workspace.dependencies]\nserde = {{ version = \"9.9.9\" }}\n",
                self.cargo
            ),
        );
        write(
            "app/src-tauri/tauri.conf.json",
            format!(
                "{{\n  \"productName\": \"Redpen\",\n  \"version\": \"{}\",\n  \"identifier\": \"io.github.mh1044.redpen\"\n}}\n",
                self.tauri
            ),
        );
        write(
            "app/package.json",
            format!(
                "{{\n  \"name\": \"redpen-app\",\n  \"version\": \"{}\",\n  \"dependencies\": {{\"react\": \"^9.9.9\"}}\n}}\n",
                self.package
            ),
        );
        if let Some(version) = self.notes_for {
            write(
                &format!("docs/releases/{version}.md"),
                format!("# Redpen {version}\n\nNotes of an invented release.\n"),
            );
        }
        if let Some(content) = &self.token_file {
            write("app/src-tauri/publik-app-token.txt", content.clone());
        }
        dir
    }
}

/// `redpen release-check --version <version> --root <root>`.
fn release_check(version: &str, root: &Path) -> Output {
    Command::new(REDPEN)
        .args(["release-check", "--version", version, "--root"])
        .arg(root)
        .output()
        .expect("the redpen binary starts")
}

/// Runs the check on `tree` for `version` and requires exit code 1, exactly these lines on
/// standard error, in this order, and no passing line.
fn assert_refused(tree: &Tree, version: &str, lines: &[&str]) {
    let dir = tree.build();
    let output = release_check(version, dir.path());
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let expected: String = lines.iter().map(|line| format!("{line}\n")).collect();
    assert_eq!(stderr, expected, "every refusal, one a line");
    assert!(!stdout.contains("passed"), "stdout:\n{stdout}");
    assert_never_printed(&stdout, &stderr);
}

/// The token's value is never printed.
fn assert_never_printed(stdout: &str, stderr: &str) {
    let token = fake_token();
    assert!(!stdout.contains(&token), "the token is on standard output");
    assert!(!stderr.contains(&token), "the token is on standard error");
}

// ---------------------------------------------------------------------------------------------
// Acceptance 5: the release check

#[test]
fn t05_a_ready_folder_passes() {
    let dir = Tree::ready("0.5.0").build();
    let output = release_check("0.5.0", dir.path());
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "stderr:\n{stderr}");
    assert_eq!(stdout, "Release check passed for 0.5.0.\n");
    assert_eq!(stderr, "");
    assert_never_printed(&stdout, &stderr);
}

#[test]
fn t05_a_leading_v_is_accepted() {
    let dir = Tree::ready("0.5.0").build();
    let output = release_check("v0.5.0", dir.path());
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr:\n{}",
        text(&output.stderr)
    );
    assert_eq!(text(&output.stdout), "Release check passed for 0.5.0.\n");

    // The refusals name the version without it too.
    let tree = Tree {
        notes_for: None,
        ..Tree::ready("0.5.0")
    };
    assert_refused(&tree, "v0.5.0", &["docs/releases/0.5.0.md is missing."]);
}

#[test]
fn t05_the_folder_is_the_working_directory_without_root() {
    let dir = Tree::ready("0.5.0").build();
    let output = Command::new(REDPEN)
        .args(["release-check", "--version", "0.5.0"])
        .current_dir(dir.path())
        .output()
        .expect("the redpen binary starts");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr:\n{}",
        text(&output.stderr)
    );
    assert_eq!(text(&output.stdout), "Release check passed for 0.5.0.\n");
}

#[test]
fn t05_missing_notes_are_refused() {
    let tree = Tree {
        notes_for: None,
        ..Tree::ready("0.5.0")
    };
    assert_refused(&tree, "0.5.0", &["docs/releases/0.5.0.md is missing."]);

    // The notes of another version do not count.
    let tree = Tree {
        notes_for: Some("0.4.2"),
        ..Tree::ready("0.5.0")
    };
    assert_refused(&tree, "0.5.0", &["docs/releases/0.5.0.md is missing."]);
}

#[test]
fn t05_a_version_mismatch_is_refused_naming_the_file() {
    // The spec's sentence: the tag is 0.5.0 and tauri.conf.json says 0.4.2.
    let tree = Tree {
        tauri: "0.4.2",
        ..Tree::ready("0.5.0")
    };
    assert_refused(
        &tree,
        "0.5.0",
        &["Version mismatch: tag 0.5.0, tauri.conf.json 0.4.2."],
    );

    let tree = Tree {
        cargo: "0.4.2",
        ..Tree::ready("0.5.0")
    };
    assert_refused(
        &tree,
        "0.5.0",
        &["Version mismatch: tag 0.5.0, Cargo.toml 0.4.2."],
    );

    let tree = Tree {
        package: "0.6.0",
        ..Tree::ready("0.5.0")
    };
    assert_refused(
        &tree,
        "0.5.0",
        &["Version mismatch: tag 0.5.0, package.json 0.6.0."],
    );
}

#[test]
fn t05_each_file_that_differs_gets_its_own_line() {
    // Compared in the order Cargo.toml, tauri.conf.json, package.json.
    let tree = Tree {
        cargo: "0.4.0",
        tauri: "0.4.1",
        package: "0.4.2",
        ..Tree::ready("0.5.0")
    };
    assert_refused(
        &tree,
        "0.5.0",
        &[
            "Version mismatch: tag 0.5.0, Cargo.toml 0.4.0.",
            "Version mismatch: tag 0.5.0, tauri.conf.json 0.4.1.",
            "Version mismatch: tag 0.5.0, package.json 0.4.2.",
        ],
    );

    // The three files agree with each other but not with the tag: still three lines.
    let tree = Tree {
        notes_for: Some("0.5.0"),
        ..Tree::ready("0.4.2")
    };
    assert_refused(
        &tree,
        "0.5.0",
        &[
            "Version mismatch: tag 0.5.0, Cargo.toml 0.4.2.",
            "Version mismatch: tag 0.5.0, tauri.conf.json 0.4.2.",
            "Version mismatch: tag 0.5.0, package.json 0.4.2.",
        ],
    );
}

#[test]
fn t05_the_placeholder_token_file_is_refused() {
    let tree = Tree {
        token_file: Some(PLACEHOLDER.to_string()),
        ..Tree::ready("0.5.0")
    };
    assert_refused(&tree, "0.5.0", &[TOKEN_MISSING]);
}

#[test]
fn t05_a_token_counts_only_on_a_line_that_is_not_a_comment() {
    let token = fake_token();
    let without = [
        String::new(),
        "\n\n".to_string(),
        format!("# {token}\n"),
        format!("#{token}\n"),
        "not-a-token\n".to_string(),
        format!("token = {token}\n"),
    ];
    for content in without {
        let tree = Tree {
            token_file: Some(content.clone()),
            ..Tree::ready("0.5.0")
        };
        let dir = tree.build();
        let output = release_check("0.5.0", dir.path());
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "token file {content:?}");
        assert_eq!(
            stderr,
            format!("{TOKEN_MISSING}\n"),
            "token file {content:?}"
        );
        assert_never_printed(&text(&output.stdout), &stderr);
    }

    // A comment line first, then the token: that is how the maintainer's file looks.
    let tree = Tree {
        token_file: Some(format!("{PLACEHOLDER}{token}\n")),
        ..Tree::ready("0.5.0")
    };
    let dir = tree.build();
    let output = release_check("0.5.0", dir.path());
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr:\n{}",
        text(&output.stderr)
    );
}

#[test]
fn e_a_missing_token_file_is_refused_as_no_token() {
    let tree = Tree {
        token_file: None,
        ..Tree::ready("0.5.0")
    };
    assert_refused(&tree, "0.5.0", &[TOKEN_MISSING]);
}

#[test]
fn t05_every_refusal_is_reported_at_once_in_order() {
    // Missing notes, one differing file and the placeholder token: notes first, then the
    // versions, then the token.
    let tree = Tree {
        notes_for: None,
        cargo: "0.5.0",
        tauri: "0.4.2",
        package: "0.5.0",
        token_file: Some(PLACEHOLDER.to_string()),
    };
    assert_refused(
        &tree,
        "0.5.0",
        &[
            "docs/releases/0.5.0.md is missing.",
            "Version mismatch: tag 0.5.0, tauri.conf.json 0.4.2.",
            TOKEN_MISSING,
        ],
    );
}

#[test]
fn e_release_check_without_a_version_is_a_usage_error() {
    let dir = Tree::ready("0.5.0").build();
    for args in [
        vec!["release-check"],
        vec!["release-check", "--version"],
        vec!["release-check", "--bogus", "0.5.0"],
    ] {
        let output = Command::new(REDPEN)
            .args(&args)
            .current_dir(dir.path())
            .output()
            .expect("the redpen binary starts");
        let stdout = text(&output.stdout);
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.starts_with("error: "), "{args:?}: {stderr}");
        assert!(!stdout.contains("passed"), "{args:?}: {stdout}");
    }
}

#[test]
fn e_help_lists_release_check() {
    let output = Command::new(REDPEN)
        .arg("--help")
        .output()
        .expect("the redpen binary starts");
    assert!(
        text(&output.stdout).contains("redpen release-check"),
        "the usage names the command"
    );
}

/// The token in a `publik-app-token.txt`, by the spec's rule: a line that is not a comment and
/// starts with `pat_`.
fn holds_token(file_text: &str) -> bool {
    file_text
        .lines()
        .map(str::trim)
        .any(|line| !line.starts_with('#') && line.starts_with("pat_"))
}

#[test]
fn t05_this_repository_passes_but_for_the_token() {
    // The notes of the current version exist and the three versions agree (acceptance 6), so
    // the only refusal left is the token's, until the maintainer adds it.
    let version = workspace_version(&read("Cargo.toml"));
    let output = release_check(&version, &repo_root());
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    if holds_token(&read("app/src-tauri/publik-app-token.txt")) {
        assert_eq!(output.status.code(), Some(0), "stderr:\n{stderr}");
        assert_eq!(stdout, format!("Release check passed for {version}.\n"));
    } else {
        assert_eq!(output.status.code(), Some(1), "stdout:\n{stdout}");
        assert_eq!(stderr, format!("{TOKEN_MISSING}\n"));
    }
}

#[test]
fn t05_the_scripts_run_the_command() {
    // scripts/release-check.sh <version> and scripts/release-check.ps1 <version> only run
    // `redpen release-check --version <version>` from the repository root.
    for script in ["scripts/release-check.sh", "scripts/release-check.ps1"] {
        let body = read(script);
        assert!(body.contains("release-check"), "{script} runs the command");
        assert!(body.contains("--version"), "{script} passes the version");
        assert!(
            !body.contains("is missing.") && !body.contains("Version mismatch"),
            "{script} leaves the sentences to the command"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Acceptance 6: one version in three files

/// The `version` under `[workspace.package]` of a root Cargo.toml.
fn workspace_version(cargo_toml: &str) -> String {
    let mut in_section = false;
    for line in cargo_toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_section = line == "[workspace.package]";
            continue;
        }
        if in_section
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "version"
        {
            return value.trim().trim_matches('"').to_string();
        }
    }
    panic!("Cargo.toml has no version under [workspace.package]");
}

fn json_file(relative: &str) -> Value {
    serde_json::from_str(&read(relative)).unwrap_or_else(|e| panic!("{relative} is not JSON: {e}"))
}

#[test]
fn t06_the_three_files_carry_the_same_version() {
    let cargo = workspace_version(&read("Cargo.toml"));
    let tauri = json_file("app/src-tauri/tauri.conf.json")["version"]
        .as_str()
        .expect("tauri.conf.json has a version")
        .to_string();
    let package = json_file("app/package.json")["version"]
        .as_str()
        .expect("package.json has a version")
        .to_string();
    assert_eq!(tauri, cargo, "tauri.conf.json against Cargo.toml");
    assert_eq!(package, cargo, "package.json against Cargo.toml");
    assert!(
        Regex::new(r"^\d+\.\d+\.\d+$").unwrap().is_match(&cargo),
        "{cargo} is major.minor.patch"
    );
}

#[test]
fn t06_the_current_version_has_its_release_notes() {
    let version = workspace_version(&read("Cargo.toml"));
    let notes = read(&format!("docs/releases/{version}.md"));
    assert!(!notes.trim().is_empty(), "the notes say something");
}

// ---------------------------------------------------------------------------------------------
// Acceptance 7: the listing summary

/// The Summary cell of the listing draft, docs/PRODUCT.md §9.
fn listing_summary_cell() -> String {
    let product = read("docs/PRODUCT.md");
    let start = product
        .find("\n## 9.")
        .expect("docs/PRODUCT.md has a section 9");
    let section = &product[start + 1..];
    let end = section[1..].find("\n## ").map_or(section.len(), |i| i + 1);
    let section = &section[..end];
    let row = section
        .lines()
        .find(|line| line.trim_start().starts_with("| Summary |"))
        .expect("the listing draft has a Summary row");
    let cells: Vec<&str> = row.trim().trim_matches('|').split('|').collect();
    assert_eq!(cells.len(), 2, "the Summary row has a field and a value");
    cells[1].trim().to_string()
}

#[test]
fn t07_the_listing_summary_is_short_and_has_no_address() {
    let cell = listing_summary_cell();
    // The draft notes the length after the summary, as "(70 characters)"; the note is not part
    // of the summary, and it has to be right.
    let note = Regex::new(r"\s*\((\d+) characters\)$").unwrap();
    let (summary, noted) = match note.captures(&cell) {
        Some(found) => (
            cell[..found.get(0).unwrap().start()].to_string(),
            Some(found[1].parse::<usize>().expect("a number")),
        ),
        None => (cell.clone(), None),
    };
    let length = summary.chars().count();
    assert!(length > 0, "the summary is not empty");
    assert!(length <= 80, "{length} characters: {summary:?}");
    assert!(
        !cell.to_lowercase().contains("http"),
        "no address in the summary: {cell:?}"
    );
    assert!(!cell.contains("://"), "no address in the summary: {cell:?}");
    if let Some(noted) = noted {
        assert_eq!(noted, length, "the noted length of {summary:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Acceptance 11: every host in the source is listed in SECURITY.md

/// The hosts of the `https://` and `http://` literals in `text`, lower-cased. A literal whose
/// address carries user information (`user@host`) names no host of its own and is left out.
fn hosts_in(text: &str) -> BTreeSet<String> {
    let literal = Regex::new(r"(?i)https?://([a-z0-9.\-]+)(.?)").unwrap();
    let mut hosts = BTreeSet::new();
    for found in literal.captures_iter(text) {
        if &found[2] == "@" {
            continue;
        }
        let host = found[1].trim_matches('.').to_ascii_lowercase();
        if !host.is_empty() {
            hosts.insert(host);
        }
    }
    hosts
}

/// The reserved example domains, which never name a real service (RFC 2606, RFC 6761).
fn is_reserved(host: &str) -> bool {
    let under = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    under("example.com")
        || under("example.org")
        || under("example.net")
        || under("example")
        || under("invalid")
        || under("test")
}

/// Whether `host` is written in `document` as a host of its own: not as the tail of a longer
/// name (`github.com` inside `api.github.com`) nor the head of one (`github.com.evil.example`).
fn is_written(document: &str, host: &str) -> bool {
    let document = document.to_ascii_lowercase();
    let bytes = document.as_bytes();
    let name = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    let mut from = 0;
    while let Some(at) = document[from..].find(host) {
        let start = from + at;
        let end = start + host.len();
        let before_ok = start == 0 || !(name(bytes[start - 1]) || bytes[start - 1] == b'.');
        let after_ok = match (bytes.get(end), bytes.get(end + 1)) {
            (None, _) => true,
            (Some(&b), _) if name(b) => false,
            (Some(b'.'), Some(&next)) if name(next) => false,
            _ => true,
        };
        if before_ok && after_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

/// A Rust file without its unit tests: the text before the first `#[cfg(test)]` that opens a
/// module in the file.
fn without_test_module(source: &str) -> &str {
    let mut offset = 0;
    let mut lines = source.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        if line.trim() == "#[cfg(test)]"
            && let Some(next) = lines.peek()
            && (next.trim_start().starts_with("mod ") || next.trim_start().starts_with("pub mod "))
            && next.contains('{')
        {
            return &source[..offset];
        }
        offset += line.len();
    }
    source
}

/// Whether this file or folder holds tests only.
fn is_test_path(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    name == "tests"
        || name == "tests.rs"
        || name == "__tests__"
        || name.contains(".test.")
        || name.starts_with("test-setup.")
}

fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if is_test_path(&path) {
            continue;
        }
        if path.is_dir() {
            source_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// Every host in a literal of the non-test source, with one file it is written in.
fn hosts_in_source() -> Vec<(String, String)> {
    let root = repo_root();
    let mut folders = vec![root.join("app").join("src"), root.join("app/src-tauri/src")];
    let crates = fs::read_dir(root.join("crates")).expect("crates/ is read");
    for entry in crates.filter_map(|e| e.ok()) {
        folders.push(entry.path().join("src"));
    }
    let mut files = Vec::new();
    for folder in &folders {
        source_files(folder, &mut files);
    }
    files.sort();
    assert!(
        files.len() > 40,
        "the walk found the source: {}",
        files.len()
    );

    let mut found: Vec<(String, String)> = Vec::new();
    for file in files {
        // Images and other files that are not text hold no literal.
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let is_rust = file.extension().is_some_and(|e| e == "rs");
        let content = if is_rust {
            without_test_module(&content)
        } else {
            &content
        };
        let shown = file
            .strip_prefix(&root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        for host in hosts_in(content) {
            if !found.iter().any(|(known, _)| *known == host) {
                found.push((host, shown.clone()));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn t11_the_scan_reads_hosts_as_the_spec_says() {
    // True by construction: one line for each rule.
    let sample = r#"
        const A: &str = "https://publikhq.com/api/v1";
        let b = format!("http://localhost:11434/api/tags");
        // See https://API.Search.Brave.com/res/v1/web/search?q=x for the interface.
        let c = "https://user@crafted.example/path";
        let d = "https://[::1]:8080/";
        let e = "https://";
        let f = "ftp://files.example.org/";
        let g = "https://docs.example.org.";
    "#;
    let hosts: Vec<String> = hosts_in(sample).into_iter().collect();
    assert_eq!(
        hosts,
        [
            "api.search.brave.com",
            "docs.example.org",
            "localhost",
            "publikhq.com"
        ]
    );

    for reserved in [
        "example.com",
        "api.example.com",
        "example.org",
        "en.example.org",
        "example.net",
        "evil.example",
        "fake.invalid",
        "redpen.test",
    ] {
        assert!(is_reserved(reserved), "{reserved} is reserved");
    }
    for real in [
        "publikhq.com",
        "localhost",
        "example.com.evil.io",
        "notexample.com",
        "github.com",
    ] {
        assert!(!is_reserved(real), "{real} is not reserved");
    }

    let document = "Calls go to `api.github.com` and to http://localhost:11434/api/tags.";
    assert!(is_written(document, "api.github.com"));
    assert!(is_written(document, "localhost"));
    assert!(
        !is_written(document, "github.com"),
        "the tail of a longer name"
    );
    assert!(!is_written(document, "api.github"), "the head of one");
    assert!(is_written("The page is on github.com.", "github.com"));

    let rust = "const A: &str = \"https://a.example\";\n#[cfg(test)]\nmod tests {\n    const B: &str = \"https://b.example\";\n}\n";
    assert_eq!(
        without_test_module(rust),
        "const A: &str = \"https://a.example\";\n"
    );
    let no_tests = "#[cfg(test)]\nmod tests;\nconst A: u8 = 1;\n";
    assert_eq!(without_test_module(no_tests), no_tests);
}

#[test]
fn t11_every_host_in_the_source_is_listed_in_security_md() {
    let security = read("SECURITY.md");
    let found = hosts_in_source();

    let missing: Vec<String> = found
        .iter()
        .filter(|(host, _)| !is_reserved(host) && !is_written(&security, host))
        .map(|(host, file)| format!("{host} (in {file})"))
        .collect();
    assert!(
        missing.is_empty(),
        "SECURITY.md lists every host the source names; add these to it, or write the literal \
         with a reserved example domain: {missing:?}"
    );
}

#[test]
fn t11_the_named_hosts_are_in_the_source_and_in_security_md() {
    let security = read("SECURITY.md");
    let found: BTreeSet<String> = hosts_in_source()
        .into_iter()
        .map(|(host, _)| host)
        .collect();
    // The four the acceptance test names are there to be found, so the scan is not empty-handed.
    for host in [
        "publikhq.com",
        "api.search.brave.com",
        "api.github.com",
        "localhost",
    ] {
        assert!(found.contains(host), "{host} is in a literal of the source");
        assert!(is_written(&security, host), "{host} is in SECURITY.md");
    }
    // The release page the tray item opens.
    assert!(
        is_written(&security, "github.com"),
        "github.com is in SECURITY.md"
    );
}

// ---------------------------------------------------------------------------------------------
// Scope: the bundles

#[test]
fn e_the_bundle_targets_are_nsis_appimage_and_deb() {
    let conf = json_file("app/src-tauri/tauri.conf.json");
    let bundle = &conf["bundle"];
    assert_eq!(bundle["active"], Value::Bool(true));
    let targets: BTreeSet<&str> = bundle["targets"]
        .as_array()
        .expect("bundle.targets is a list")
        .iter()
        .map(|t| t.as_str().expect("a target name"))
        .collect();
    assert_eq!(
        targets,
        BTreeSet::from(["appimage", "deb", "nsis"]),
        "no macOS bundle, no MSI"
    );

    // Per user, without administrator, and WebView2 through the download bootstrapper: Tauri's
    // defaults, so each key may be left out, but may not say anything else.
    let install_mode = &bundle["windows"]["nsis"]["installMode"];
    assert!(
        install_mode.is_null() || install_mode == "currentUser",
        "the installer asks for no administrator: {install_mode}"
    );
    let webview = &bundle["windows"]["webviewInstallMode"]["type"];
    assert!(
        webview.is_null() || webview == "downloadBootstrapper",
        "WebView2 comes through the download bootstrapper: {webview}"
    );
}

#[test]
fn e_the_window_gets_no_new_permission() {
    let capability = json_file("app/src-tauri/capabilities/default.json");
    assert_eq!(
        capability["permissions"],
        serde_json::json!(["core:default"])
    );
}

#[test]
fn e_the_bundler_is_a_development_package_with_a_script() {
    let package = json_file("app/package.json");
    let cli = package["devDependencies"]["@tauri-apps/cli"]
        .as_str()
        .expect("@tauri-apps/cli is a development dependency");
    assert!(
        cli.trim_start_matches(['^', '~', '=']).starts_with("2."),
        "@tauri-apps/cli 2.x, got {cli}"
    );
    assert!(
        package["dependencies"]["@tauri-apps/cli"].is_null(),
        "the bundler is not shipped"
    );
    assert_eq!(package["scripts"]["tauri"], "tauri");
}

#[test]
fn e_the_new_dependencies_have_their_rows_in_third_party_md() {
    let third_party = read("THIRD_PARTY.md");
    for name in ["tauri-plugin-autostart", "semver", "@tauri-apps/cli"] {
        assert!(
            third_party
                .lines()
                .any(|line| line.starts_with('|') && line.contains(name)),
            "THIRD_PARTY.md has a row for {name}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Acceptance 8 and 9, and the release workflow: the jobs are written as the spec describes

/// The text of one job of a workflow: from its `  <name>:` line to the next job's.
fn job<'a>(workflow: &'a str, name: &str) -> &'a str {
    let header = format!("\n  {name}:");
    let start = workflow
        .find(&header)
        .unwrap_or_else(|| panic!("the workflow has a job {name}"));
    let rest = &workflow[start + 1..];
    let next = Regex::new(r"\n  [A-Za-z0-9_-]+:[ \t]*\r?\n").unwrap();
    let end = next.find_at(rest, 1).map_or(rest.len(), |m| m.start());
    &rest[..end]
}

#[test]
fn t08_the_windows_installer_smoke_job_is_in_ci() {
    let ci = read(".github/workflows/ci.yml");
    let text = job(&ci, "installer-windows");
    assert!(text.contains("windows-latest"), "on the Windows runner");
    assert!(
        text.contains("tauri") && text.to_lowercase().contains("nsis"),
        "it builds the NSIS installer"
    );
    assert!(text.contains("/S"), "a silent install and uninstall");
    assert!(text.contains("/D="), "into a temporary folder");
    assert!(text.contains("--smoke"), "it starts the installed app");
    assert!(
        text.contains("redpen-app.exe"),
        "the installed program is redpen-app"
    );
    assert!(text.to_lowercase().contains("uninstall"), "it uninstalls");
    assert!(
        text.contains("Test-Path") || text.contains("-d ") || text.contains("-e "),
        "it checks the folder is gone"
    );
}

#[test]
fn t09_the_linux_installer_smoke_job_is_in_ci() {
    let ci = read(".github/workflows/ci.yml");
    let text = job(&ci, "installer-linux");
    let lower = text.to_lowercase();
    assert!(text.contains("ubuntu-24.04"), "on the Linux runner");
    assert!(
        lower.contains("appimage") && lower.contains("deb"),
        "it builds both"
    );
    assert!(
        text.contains("xvfb-run"),
        "the AppImage runs under xvfb-run"
    );
    assert!(text.contains("dbus-run-session"), "with a session bus");
    assert!(
        text.contains("APPIMAGE_EXTRACT_AND_RUN"),
        "the runners have no FUSE"
    );
    assert!(text.contains("--smoke"), "it starts the app");
}

#[test]
fn e_the_release_workflow_checks_verifies_builds_and_publishes_last() {
    let release = read(".github/workflows/release.yml");
    let lower = release.to_lowercase();

    assert!(
        Regex::new(r#"tags:\s*(\[\s*['"]v\*['"]\s*\]|\r?\n\s*-\s*['"]v\*['"])"#)
            .unwrap()
            .is_match(&release),
        "it runs on a tag v<version>"
    );
    assert!(
        release.contains("workflow_dispatch"),
        "and by hand with a version"
    );
    assert!(
        release.contains("release-check"),
        "the release check comes first"
    );
    assert!(
        !release.contains("write the release notes first"),
        "the notes gate's sentence is the release check's"
    );
    assert!(
        release.contains("windows-latest") && release.contains("ubuntu-24.04"),
        "both runners"
    );
    assert!(lower.contains("verify"), "verify before the bundles");
    assert!(
        lower.contains("nsis") && lower.contains("appimage") && lower.contains("deb"),
        "the three bundles"
    );
    assert!(lower.contains("draft"), "a draft release first");
    assert!(
        release.contains("docs/releases/"),
        "whose notes are the version's file"
    );
    assert!(
        release.contains("needs:"),
        "publication waits for the jobs before it"
    );

    // Only the last job may write; everything else reads.
    assert_eq!(
        release.matches("contents: write").count(),
        1,
        "one job with write access"
    );
    assert!(release.contains("contents: read"), "the others read");
    let top = &release[..release.find("\njobs:").expect("the workflow has jobs")];
    assert!(
        !top.contains("contents: write"),
        "the write access is the last job's, not the workflow's"
    );
    let last_job_start = Regex::new(r"\n  [A-Za-z0-9_-]+:[ \t]*\r?\n")
        .unwrap()
        .find_iter(&release)
        .last()
        .expect("the workflow has jobs")
        .start();
    assert!(
        release.find("contents: write").unwrap() > last_job_start,
        "the job that writes is the last one"
    );
}
