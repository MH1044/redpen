//! Module 07 tests on Linux (docs/modules/07-capture-linux.md, Acceptance tests 1 and 8). A test
//! named `tNN_…` covers bullet NN; `s_…` covers a Design note on the real system. Bullets 2 to 7
//! are the fake tests in `crates/redpen-core/tests/07_platforms.rs`.
//!
//! The clipboard tests replace the X11 CLIPBOARD, so they run only with `REDPEN_DESKTOP_TESTS=1`
//! (Design notes): in CI on `ubuntu-latest` under `xvfb-run`, and on a developer's computer only
//! on purpose. Without it each prints the skip line and passes. They share one lock, so two of
//! them never run at once. No window manager runs under `xvfb-run`, so there is no active window:
//! these tests use `X11Clipboard` only.
//!
//! Expected values are true by construction: whatever this file puts on the clipboard is what a
//! save and restore cycle must give back. `tests/cases/07-capture-linux/REFERENCE.md` lists the
//! fixtures.
//!
//! The spec does not say where in `redpen-os` `SystemEnv` lives; that name is gathered in
//! `mod api`, so a different path changes one line there and no expected value.
#![cfg(target_os = "linux")]

use std::sync::{Arc, Mutex, MutexGuard};

use redpen_core::platform::{Capture, CaptureError, Env, Platform};
use redpen_os::linux::x11::{SavedClipboard, X11Clipboard};

mod api {
    /// The environment of this process; an empty value counts as unset.
    pub use redpen_os::SystemEnv;
}

const SKIP: &str =
    "Set REDPEN_DESKTOP_TESTS=1 to run the desktop tests; they replace the clipboard.";

/// What the clipboard holds before the cycle: HTML with its plain text.
const HTML: &str = "<b>keep me</b>";
const PLAIN: &str = "keep me";
/// What replaces it between the save and the restore, as a capture's copy would.
const OTHER: &str = "hello wrold";

static DESKTOP: Mutex<()> = Mutex::new(());

/// The lock the clipboard tests share, or `None` (after the skip line) without
/// `REDPEN_DESKTOP_TESTS=1`.
fn desktop() -> Option<MutexGuard<'static, ()>> {
    if std::env::var("REDPEN_DESKTOP_TESTS").as_deref() != Ok("1") {
        println!("{SKIP}");
        return None;
    }
    Some(DESKTOP.lock().unwrap_or_else(|e| e.into_inner()))
}

fn clipboard() -> X11Clipboard {
    X11Clipboard::new().expect("the X11 clipboard opens under xvfb-run")
}

// Bullet 1: CLIPBOARD text and HTML are identical after a save and restore cycle.
#[test]
fn t01_text_and_html_are_identical_after_a_save_and_restore_cycle() {
    let Some(_guard) = desktop() else { return };
    let clip = clipboard();

    clip.set_html(HTML, PLAIN).expect("HTML is put");
    assert_eq!(clip.text().expect("text reads").as_deref(), Some(PLAIN));
    assert_eq!(clip.html().expect("HTML reads").as_deref(), Some(HTML));

    let saved: SavedClipboard = clip.save().expect("saved");

    clip.set_text(OTHER).expect("replaced");
    assert_eq!(clip.text().expect("text reads").as_deref(), Some(OTHER));

    clip.restore(&saved).expect("restored");
    assert_eq!(
        clip.text().expect("text reads").as_deref(),
        Some(PLAIN),
        "the text is what it was"
    );
    assert_eq!(
        clip.html().expect("HTML reads").as_deref(),
        Some(HTML),
        "the HTML is what it was"
    );
}

// Bullet 1, text only: a clipboard that held plain text holds the same text afterwards, and gains
// no HTML.
#[test]
fn t01_plain_text_is_identical_after_a_save_and_restore_cycle() {
    let Some(_guard) = desktop() else { return };
    let clip = clipboard();

    clip.set_text(PLAIN).expect("text is put");
    assert_eq!(clip.html().expect("HTML reads"), None);
    let saved = clip.save().expect("saved");

    clip.set_html("<i>hello wrold</i>", OTHER)
        .expect("replaced");
    assert_eq!(clip.text().expect("text reads").as_deref(), Some(OTHER));

    clip.restore(&saved).expect("restored");
    assert_eq!(clip.text().expect("text reads").as_deref(), Some(PLAIN));
    assert_eq!(clip.html().expect("HTML reads"), None);
}

// Bullet 1, twice over: a second cycle starts from the restored contents, which Redpen still
// serves, and gives them back again.
#[test]
fn t01_a_restored_clipboard_survives_a_second_cycle() {
    let Some(_guard) = desktop() else { return };
    let clip = clipboard();

    clip.set_html(HTML, PLAIN).expect("HTML is put");
    for round in 1..=2 {
        let saved = clip.save().expect("saved");
        clip.set_text(OTHER).expect("replaced");
        clip.restore(&saved).expect("restored");
        assert_eq!(
            clip.text().expect("text reads").as_deref(),
            Some(PLAIN),
            "round {round}"
        );
        assert_eq!(
            clip.html().expect("HTML reads").as_deref(),
            Some(HTML),
            "round {round}"
        );
    }
}

// Bullet 8: the Linux capture is compiled into this test binary, which `verify` builds and runs on
// `ubuntu-latest`. Naming the entry points with their types is the whole check: nothing here
// connects to a display or a bus.
#[test]
fn t08_the_linux_capture_is_compiled_in() {
    let _pick: fn(Platform) -> Arc<dyn Capture> = redpen_os::linux::capture_for;
    let _bus: fn() -> bool = redpen_os::linux::accessibility_reachable;
    let _open: fn() -> Result<X11Clipboard, CaptureError> = X11Clipboard::new;
}

// Design notes: `SystemEnv` reads the process environment, and an empty value counts as unset.
// Read-only, so it runs without the desktop.
#[test]
fn s_the_system_environment_reads_this_process() {
    let env: &dyn Env = &api::SystemEnv;
    assert_eq!(env.var("REDPEN_TEST_07_A_NAME_NOBODY_SETS"), None);
    // `cargo test` sets this for every test binary.
    assert_eq!(
        env.var("CARGO_PKG_NAME").as_deref(),
        Some("redpen-os"),
        "a set variable is read"
    );
    for (name, value) in std::env::vars() {
        if value.is_empty() {
            assert_eq!(env.var(&name), None, "an empty value counts as unset");
        }
    }
}
