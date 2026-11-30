//! Redpen on Wayland (docs/modules/07-capture-linux.md). A Wayland desktop does not let one app
//! see another's windows or send it keys, so [`WaylandCapture`] sends none: the check works on
//! the text the user copied, and Accept leaves the result on the clipboard for the user to
//! paste. The check shortcut is bound through the desktop portal's GlobalShortcuts interface
//! ([`bind_check_shortcut`]), where the desktop offers it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;
use redpen_core::platform::{Capture, CaptureError, Foreground, WindowRef};

use super::spawn_on_bus;
use super::x11::X11Clipboard;

/// The id of the check shortcut in the portal session.
pub const SHORTCUT_ID: &str = "check";

/// What the desktop shows the user for the shortcut.
pub const SHORTCUT_DESCRIPTION: &str = "Check the copied text";

/// How long [`bind_check_shortcut`] waits for the portal to open a session.
pub const PORTAL_WAIT: Duration = Duration::from_secs(2);

fn wayland_error() -> CaptureError {
    CaptureError::system("wayland")
}

fn portal_error() -> CaptureError {
    CaptureError::system("portal")
}

/// The [`Capture`] of Linux on Wayland: it reads and writes the clipboard and nothing else.
pub struct WaylandCapture {
    /// Made on first use and kept, so Redpen still owns the clipboard when the user pastes.
    clipboard: Mutex<Option<X11Clipboard>>,
}

impl std::fmt::Debug for WaylandCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaylandCapture").finish_non_exhaustive()
    }
}

impl Default for WaylandCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl WaylandCapture {
    pub fn new() -> Self {
        Self {
            clipboard: Mutex::new(None),
        }
    }

    fn with_clipboard<T>(
        &self,
        call: impl FnOnce(&X11Clipboard) -> Result<T, CaptureError>,
    ) -> Result<T, CaptureError> {
        let mut slot = self.clipboard.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(X11Clipboard::new()?);
        }
        call(slot.as_ref().expect("the clipboard was just made"))
    }
}

impl Capture for WaylandCapture {
    /// Redpen cannot see which window is in front: a window that names none, with no process.
    fn foreground(&self) -> Result<Foreground, CaptureError> {
        Ok(Foreground::default())
    }

    fn inspect(&self, _w: &WindowRef) -> Result<Option<Foreground>, CaptureError> {
        Ok(None)
    }

    fn modifiers_down(&self) -> bool {
        false
    }

    /// The text the user copied. No key is sent, so the clipboard is only read.
    fn read_selection(&self, _timeout: Duration) -> Result<String, CaptureError> {
        self.with_clipboard(|clipboard| clipboard.text())?
            .ok_or(CaptureError::CopyFirst)
    }

    fn focus(&self, _w: &WindowRef) -> Result<bool, CaptureError> {
        Ok(false)
    }

    /// Never reached: Accept puts the text on the clipboard when `can_type` is false.
    fn paste(&self, _text: &str, _restore_delay: Duration) -> Result<(), CaptureError> {
        Err(wayland_error())
    }

    /// Never reached: nothing is typed, so there is nothing to undo.
    fn send_undo(&self) -> Result<(), CaptureError> {
        Err(wayland_error())
    }

    fn set_clipboard_text(&self, text: &str) -> Result<(), CaptureError> {
        self.with_clipboard(|clipboard| clipboard.set_text(text))
    }

    fn can_type(&self) -> bool {
        false
    }
}

/// The check shortcut as bound with the desktop. Dropping it lets go of the shortcut.
pub struct PortalShortcut {
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}

impl std::fmt::Debug for PortalShortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortalShortcut").finish_non_exhaustive()
    }
}

impl Drop for PortalShortcut {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

/// Binds the check shortcut through the desktop portal's GlobalShortcuts interface, with
/// `trigger` as the combination Redpen would like (`redpen_core::platform::portal_trigger` of
/// the setting; the desktop, or the user in its dialog, has the last word). `on_press` runs at
/// every press, on a background thread.
///
/// Returns once the portal has opened a session, within [`PORTAL_WAIT`]; the desktop may then
/// ask the user to confirm the shortcut, and presses arrive after that. Where the portal does
/// not offer the interface the answer is `System("portal")`.
pub fn bind_check_shortcut(
    trigger: Option<String>,
    on_press: Arc<dyn Fn() + Send + Sync>,
) -> Result<PortalShortcut, CaptureError> {
    let (opened, waiting) = std::sync::mpsc::channel();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    spawn_on_bus(async move {
        let portal = match GlobalShortcuts::new().await {
            Ok(portal) => portal,
            Err(_) => {
                let _ = opened.send(false);
                return;
            }
        };
        let session = match portal.create_session(Default::default()).await {
            Ok(session) => session,
            Err(_) => {
                let _ = opened.send(false);
                return;
            }
        };
        let _ = opened.send(true);
        let shortcut = NewShortcut::new(SHORTCUT_ID, SHORTCUT_DESCRIPTION)
            .preferred_trigger(trigger.as_deref());
        tokio::pin!(stopped);
        let bound = async {
            let presses = portal.receive_activated().await.ok()?;
            let request = portal
                .bind_shortcuts(&session, &[shortcut], None, Default::default())
                .await
                .ok()?;
            request.response().ok()?;
            Some(presses)
        };
        let presses = tokio::select! {
            presses = bound => presses,
            _ = &mut stopped => None,
        };
        if let Some(presses) = presses {
            tokio::pin!(presses);
            loop {
                tokio::select! {
                    press = presses.next() => match press {
                        Some(press) if press.shortcut_id() == SHORTCUT_ID => on_press(),
                        Some(_) => {}
                        None => break,
                    },
                    _ = &mut stopped => break,
                }
            }
        } else {
            // The desktop or the user said no: nothing to hear until Redpen lets go.
            tracing::info!("the desktop did not bind the check shortcut");
            let _ = (&mut stopped).await;
        }
        let _ = session.close().await;
    })
    .ok_or_else(portal_error)?;
    match waiting.recv_timeout(PORTAL_WAIT) {
        Ok(true) => Ok(PortalShortcut { stop: Some(stop) }),
        // Refused, or no answer in time: letting go of `stop` ends the background task.
        _ => Err(portal_error()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wayland_capture_sends_no_key_and_sees_no_window() {
        let capture = WaylandCapture::new();
        assert!(!capture.can_type());
        assert!(!capture.modifiers_down());
        assert_eq!(capture.foreground(), Ok(Foreground::default()));
        assert_eq!(capture.foreground().unwrap().window, WindowRef::default());
        assert_eq!(capture.foreground().unwrap().process, "");
        let w = WindowRef { id: 7, pid: 70 };
        assert_eq!(capture.inspect(&w), Ok(None));
        assert_eq!(capture.focus(&w), Ok(false));
        assert_eq!(
            capture.paste("x", Duration::ZERO),
            Err(CaptureError::system("wayland"))
        );
        assert_eq!(capture.send_undo(), Err(CaptureError::system("wayland")));
    }

    #[test]
    fn the_shortcut_is_named_for_the_desktop_s_dialog() {
        assert_eq!(SHORTCUT_ID, "check");
        assert_eq!(SHORTCUT_DESCRIPTION, "Check the copied text");
    }

    #[test]
    fn without_a_portal_binding_fails_within_the_wait() {
        // Run only where no session bus is named (the plain test run of CI).
        let named = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        if named("DBUS_SESSION_BUS_ADDRESS") || named("XDG_RUNTIME_DIR") {
            return;
        }
        let started = std::time::Instant::now();
        let bound = bind_check_shortcut(Some("CTRL+ALT+r".into()), Arc::new(|| {}));
        assert_eq!(bound.err(), Some(CaptureError::system("portal")));
        assert!(started.elapsed() < PORTAL_WAIT + Duration::from_secs(1));
    }
}
