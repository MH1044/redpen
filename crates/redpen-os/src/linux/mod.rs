//! Capture on Linux (docs/modules/07-capture-linux.md).
//!
//! - [`x11`]: the clipboard route of ADR-0003 on X11. The window in front and its process come
//!   from the window manager's properties, Ctrl+C, Ctrl+V and Ctrl+Z are XTest key presses, and
//!   the clipboard's text, HTML and image are saved and put back around every capture and
//!   replace.
//! - [`atspi`]: whether the focused element is a password field, asked on the accessibility
//!   bus.
//! - [`wayland`]: no key is ever sent. The check works on the text the user copied, the result
//!   goes on the clipboard, and the check shortcut is bound through the desktop portal.
//!
//! What to refuse and what to say is decided in `redpen_core::platform` from the facts read
//! here, so those rules are tested on every operating system. The calls block the calling
//! thread, as the Windows ones do; the D-Bus calls run on one background thread of their own
//! and are waited for with a limit.

pub mod atspi;
pub mod wayland;
pub mod x11;

use std::future::Future;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use redpen_core::platform::{Capture, Platform};

pub use self::wayland::{PortalShortcut, WaylandCapture, bind_check_shortcut};
pub use self::x11::{SavedClipboard, X11Capture, X11Clipboard};

/// The capture for `p`: [`WaylandCapture`] on Wayland, [`X11Capture`] otherwise.
pub fn capture_for(p: Platform) -> Arc<dyn Capture> {
    match p {
        Platform::LinuxWayland => Arc::new(WaylandCapture::new()),
        Platform::LinuxX11 | Platform::Windows => Arc::new(X11Capture::new()),
    }
}

/// Whether the accessibility bus answers, so password fields can be told apart on X11. When it
/// does not, Settings → Privacy says so (`redpen_core::platform::privacy_note`).
pub fn accessibility_reachable() -> bool {
    atspi::reachable()
}

/// The runtime the D-Bus calls run on: one worker thread, started on first use. It is apart
/// from the caller's runtime, so a capture call made from async code can wait for an answer
/// without blocking the runtime it was called from on itself.
fn bus_runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RUNTIME: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_name("redpen-desktop-bus")
                .enable_all()
                .build()
                .ok()
        })
        .as_ref()
}

/// Starts `task` on the bus runtime and returns at once. `None` when the runtime could not be
/// started.
pub(crate) fn spawn_on_bus<F>(task: F) -> Option<tokio::task::JoinHandle<()>>
where
    F: Future<Output = ()> + Send + 'static,
{
    bus_runtime().map(|rt| rt.spawn(task))
}

/// Runs `call` on the bus runtime and waits for its answer for at most `limit`. `None` when it
/// did not answer in time (it is then dropped) or the runtime could not be started.
pub(crate) fn wait_on_bus<T, F>(call: F, limit: Duration) -> Option<T>
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let (answer, waiting) = std::sync::mpsc::channel();
    let task = spawn_on_bus(async move {
        let _ = answer.send(call.await);
    })?;
    match waiting.recv_timeout(limit) {
        Ok(value) => Some(value),
        Err(_) => {
            task.abort();
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_call_answers_or_runs_out_of_time() {
        assert_eq!(wait_on_bus(async { 7 }, Duration::from_secs(5)), Some(7));
        let slow = async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            7
        };
        assert_eq!(wait_on_bus(slow, Duration::from_millis(20)), None);
    }

    #[test]
    fn a_bus_call_can_be_made_from_async_code() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime starts");
        let answer = rt.block_on(async { wait_on_bus(async { 7 }, Duration::from_secs(5)) });
        assert_eq!(answer, Some(7));
    }

    #[test]
    fn wayland_gets_the_capture_that_cannot_type() {
        assert!(!capture_for(Platform::LinuxWayland).can_type());
        assert!(capture_for(Platform::LinuxX11).can_type());
    }
}
