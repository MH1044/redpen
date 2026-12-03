//! Build script: Tauri's own set-up, and the publik API app token (docs/modules/03-publik.md).
//!
//! The token is public by design and committed as `publik-app-token.txt` beside this file
//! (docs/PUBLIK-CONTRACT.md §2); `PUBLIK_APP_TOKEN` in the build environment overrides it. The
//! first line that is neither empty nor a `#` comment is compiled in as
//! `REDPEN_PUBLIK_APP_TOKEN`; `publik.rs` accepts it only if it starts with `pat_`, so the
//! placeholder file (one comment line) builds an app that says it has no token.
//!
//! The About screen's third-party list (docs/modules/10-packaging-and-release.md) is the table
//! rows of `THIRD_PARTY.md` at the repository root, read here by the core's own parser and
//! written to `$OUT_DIR/third_party.rs` as one `(name, licence, used_for, section)` tuple a
//! row, so a build always shows the list it was built from. The parser's file is compiled into
//! this script directly: depending on the whole core here would build it a second time.

use std::fs;
use std::path::PathBuf;

#[path = "../../crates/redpen-core/src/about.rs"]
mod about;

const TOKEN_FILE: &str = "publik-app-token.txt";

fn main() {
    println!("cargo:rerun-if-changed={TOKEN_FILE}");
    println!("cargo:rerun-if-env-changed=PUBLIK_APP_TOKEN");
    let from_env = std::env::var("PUBLIK_APP_TOKEN")
        .ok()
        .and_then(|v| first_token_line(&v));
    let token = from_env
        .or_else(|| {
            fs::read_to_string(TOKEN_FILE)
                .ok()
                .and_then(|v| first_token_line(&v))
        })
        .unwrap_or_default();
    println!("cargo:rustc-env=REDPEN_PUBLIK_APP_TOKEN={token}");
    write_third_party();
    tauri_build::build()
}

/// Writes the rows of `THIRD_PARTY.md` as Rust source for `commands::about`.
fn write_third_party() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let file = manifest.join("..").join("..").join("THIRD_PARTY.md");
    println!("cargo:rerun-if-changed={}", file.display());
    let markdown = fs::read_to_string(&file)
        .unwrap_or_else(|e| panic!("THIRD_PARTY.md cannot be read at the repository root: {e}"));
    let mut out = String::from(
        "/// Every table row of `THIRD_PARTY.md`: name, licence, what it is used for, section.\n\
         pub static THIRD_PARTY: &[(&str, &str, &str, &str)] = &[\n",
    );
    for row in about::parse_third_party(&markdown) {
        out.push_str(&format!(
            "    ({:?}, {:?}, {:?}, {:?}),\n",
            row.name, row.licence, row.used_for, row.section
        ));
    }
    out.push_str("];\n");
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by cargo"));
    fs::write(out_dir.join("third_party.rs"), out).expect("the third-party list is written");
}

/// The first line that is neither empty nor a comment, trimmed.
fn first_token_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_string)
}
