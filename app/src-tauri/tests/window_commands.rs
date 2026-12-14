//! Every command that makes a window is `async`.
//!
//! On Windows, a window made inside a synchronous Tauri command never loads its page: WebView2
//! needs the main thread, which the synchronous command holds, so the window stays blank (Tauri's
//! own documentation of `WebviewWindowBuilder::new`, "Known issues"). Sign in with publik met
//! this: its window opened white and empty. Window code cannot run in a test without a desktop,
//! so this reads the command sources instead: for each `#[tauri::command]` function whose body
//! reaches one of the shell's window makers, the function must be `async fn`.

use std::fs;
use std::path::Path;

/// The calls that make (or may make) a window of Redpen's.
const WINDOW_MAKERS: &[&str] = &[
    "open_gate_sign_in(",
    "windows::open_settings(",
    "windows::open_welcome(",
    "windows::open_gate(",
    "windows::open_sign_in(",
    "windows::create_popup(",
    "WebviewWindowBuilder",
];

/// `text` with `//` comments blanked out, so a comment naming a window maker does not count.
fn without_line_comments(text: &str) -> String {
    text.lines()
        .map(|line| match line.find("//") {
            Some(i) => &line[..i],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Each command in `source`: its signature line and its body (braces matched from the first `{`
/// after `fn`).
fn commands(source: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = source;
    while let Some(at) = rest.find("#[tauri::command") {
        let after = &rest[at..];
        let fn_at = after
            .find("fn ")
            .expect("a command attribute is followed by a function");
        let line_start = after[..fn_at].rfind('\n').map_or(0, |i| i + 1);
        let signature_end = after[fn_at..].find('\n').map_or(after.len(), |i| fn_at + i);
        let signature = after[line_start..signature_end].trim().to_string();
        let open = fn_at + after[fn_at..].find('{').expect("a function body");
        let mut depth = 0usize;
        let mut close = open;
        for (i, c) in after[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = open + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        found.push((signature, after[open..=close].to_string()));
        rest = &after[close..];
    }
    found
}

#[test]
fn every_command_that_makes_a_window_is_async() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
    let mut checked = 0;
    let mut sync_window_commands = Vec::new();
    for entry in fs::read_dir(&dir).expect("the commands folder reads") {
        let path = entry.expect("an entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text = without_line_comments(&fs::read_to_string(&path).expect("a command file reads"));
        for (signature, body) in commands(&text) {
            if WINDOW_MAKERS.iter().any(|m| body.contains(m)) {
                checked += 1;
                if !signature.contains("async fn") {
                    sync_window_commands.push(format!(
                        "{}: {signature}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                }
            }
        }
    }
    assert!(
        sync_window_commands.is_empty(),
        "commands that make a window must be async (a window made in a synchronous command \
         stays blank on Windows): {sync_window_commands:?}"
    );
    // Sign in with publik, Settings from the popup and the welcome window, and the search
    // consent's own-key choice at least.
    assert!(
        checked >= 3,
        "only {checked} window-making commands were found"
    );
}

#[test]
fn the_reader_finds_sync_and_async_commands_and_ignores_comments() {
    let source = "#[tauri::command]\npub fn a(app: AppHandle) {\n    if x { y(); }\n    \
                  crate::open_gate_sign_in(&app);\n}\n\n/// b\n#[tauri::command(rename_all = \
                  \"snake_case\")]\npub async fn b() -> Result<(), E> {\n    Ok(())\n}\n";
    let found = commands(source);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].0, "pub fn a(app: AppHandle) {");
    assert!(found[0].1.contains("open_gate_sign_in("));
    assert_eq!(found[1].0, "pub async fn b() -> Result<(), E> {");
    assert!(!found[1].1.contains("open_gate_sign_in("));
    assert_eq!(
        without_line_comments("x(); // windows::open_gate(\ny();"),
        "x(); \ny();"
    );
}
