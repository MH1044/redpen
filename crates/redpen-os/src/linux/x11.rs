//! Capture on X11 (docs/modules/07-capture-linux.md): the clipboard route of ADR-0003.
//!
//! - The window in front is the root window's `_NET_ACTIVE_WINDOW`; its process is `_NET_WM_PID`
//!   and the name in `/proc/<pid>/comm`. With the focused element's role from [`super::atspi`]
//!   these are the facts `redpen_core::platform::foreground_from_facts` judges.
//! - Ctrl+C, Ctrl+V and Ctrl+Z are XTest key presses, their keycodes found from the keysyms on
//!   the keyboard mapping in use.
//! - A copy is seen as a change of the CLIPBOARD selection's owner (XFixes) after the Ctrl+C.
//! - [`X11Clipboard`] saves the clipboard's text, HTML and image and puts them back. It lives
//!   as long as the capture, so Redpen still owns the selection when another app asks for the
//!   restored contents.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use arboard::{Clipboard, ImageData, SetExtLinux};
use redpen_core::platform::{
    Accessibility, Capture, CaptureError, Foreground, LinuxFacts, Point, WindowRef,
    foreground_from_facts,
};
use x11rb::connection::Connection;
use x11rb::errors::{ConnectionError, ReplyError};
use x11rb::protocol::Event;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask,
    KEY_PRESS_EVENT, KEY_RELEASE_EVENT, KeyButMask, Window, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::atspi;

/// How often the waits here look again (for the copy, for the window to come to the front).
pub const POLL: Duration = Duration::from_millis(5);

/// How long `focus` waits for the window manager to bring the window to the front.
pub const FOCUS_WAIT: Duration = Duration::from_millis(300);

/// The keysyms of the keys Redpen presses (X11 `keysymdef.h`).
const KEYSYM_CONTROL_L: u32 = 0xFFE3;
const KEYSYM_C: u32 = 0x0063;
const KEYSYM_V: u32 = 0x0076;
const KEYSYM_Z: u32 = 0x007A;

/// "The request comes from a pager": the source a tool gives `_NET_ACTIVE_WINDOW` so the window
/// manager brings the window to the front for the user (EWMH, source indication).
const SOURCE_PAGER: u32 = 2;

fn x11_error() -> CaptureError {
    CaptureError::system("x11")
}

fn xtest_error() -> CaptureError {
    CaptureError::system("xtest")
}

fn clipboard_error(e: &arboard::Error) -> CaptureError {
    match e {
        arboard::Error::ClipboardOccupied => CaptureError::ClipboardBusy,
        _ => CaptureError::system("clipboard"),
    }
}

/// A read that found nothing of the kind asked for is `None`, not an error.
fn present<T>(read: Result<T, arboard::Error>) -> Result<Option<T>, CaptureError> {
    match read {
        Ok(value) => Ok(Some(value)),
        Err(arboard::Error::ContentNotAvailable | arboard::Error::ConversionFailure) => Ok(None),
        Err(e) => Err(clipboard_error(&e)),
    }
}

// ---------------------------------------------------------------------------------------------
// The clipboard.

/// What the clipboard held: its text, HTML and image, each when present.
#[derive(Clone, Default)]
pub struct SavedClipboard {
    text: Option<String>,
    html: Option<String>,
    image: Option<ImageData<'static>>,
}

impl SavedClipboard {
    /// Whether the clipboard held none of the three.
    pub fn is_empty(&self) -> bool {
        self.text.is_none() && self.html.is_none() && self.image.is_none()
    }
}

/// Sizes only: what was on the clipboard never reaches a log line.
impl std::fmt::Debug for SavedClipboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SavedClipboard")
            .field("text_bytes", &self.text.as_ref().map(String::len))
            .field("html_bytes", &self.html.as_ref().map(String::len))
            .field("image_bytes", &self.image.as_ref().map(|i| i.bytes.len()))
            .finish()
    }
}

/// The CLIPBOARD selection. While this value lives Redpen answers requests for what it put
/// there, so one is kept for as long as the capture.
pub struct X11Clipboard {
    inner: Mutex<Clipboard>,
}

impl std::fmt::Debug for X11Clipboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("X11Clipboard").finish_non_exhaustive()
    }
}

impl X11Clipboard {
    pub fn new() -> Result<Self, CaptureError> {
        let clipboard = Clipboard::new().map_err(|e| clipboard_error(&e))?;
        Ok(Self {
            inner: Mutex::new(clipboard),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Clipboard> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The clipboard's text, HTML and image as they are now.
    pub fn save(&self) -> Result<SavedClipboard, CaptureError> {
        let mut clipboard = self.lock();
        Ok(SavedClipboard {
            text: present(clipboard.get().text())?.filter(|t| !t.is_empty()),
            html: present(clipboard.get().html())?.filter(|h| !h.is_empty()),
            image: present(clipboard.get().image())?,
        })
    }

    /// Puts `saved` back. The clipboard takes one entry: text with its HTML when there was
    /// text; otherwise the image; otherwise the HTML alone; and it is emptied when it held
    /// none of them.
    pub fn restore(&self, saved: &SavedClipboard) -> Result<(), CaptureError> {
        let mut clipboard = self.lock();
        let done = match (&saved.text, &saved.html, &saved.image) {
            (Some(text), Some(html), _) => clipboard.set().html(html.as_str(), Some(text.as_str())),
            (Some(text), None, _) => clipboard.set().text(text.as_str()),
            (None, _, Some(image)) => clipboard.set().image(image.clone()),
            (None, Some(html), None) => clipboard.set().html(html.as_str(), None),
            (None, None, None) => clipboard.clear(),
        };
        done.map_err(|e| clipboard_error(&e))
    }

    /// The clipboard's text; `None` when it holds none.
    pub fn text(&self) -> Result<Option<String>, CaptureError> {
        Ok(present(self.lock().get().text())?.filter(|t| !t.is_empty()))
    }

    /// The clipboard's HTML; `None` when it holds none.
    pub fn html(&self) -> Result<Option<String>, CaptureError> {
        Ok(present(self.lock().get().html())?.filter(|h| !h.is_empty()))
    }

    /// Puts `text` on the clipboard as an ordinary entry.
    pub fn set_text(&self, text: &str) -> Result<(), CaptureError> {
        self.lock()
            .set()
            .text(text)
            .map_err(|e| clipboard_error(&e))
    }

    /// Puts `html` on the clipboard, with `alt_text` for apps that take plain text.
    pub fn set_html(&self, html: &str, alt_text: &str) -> Result<(), CaptureError> {
        self.lock()
            .set()
            .html(html, Some(alt_text))
            .map_err(|e| clipboard_error(&e))
    }

    /// Puts `text` on the clipboard for a paste, marked so clipboard managers leave it out of
    /// their history.
    fn set_temporary_text(&self, text: &str) -> Result<(), CaptureError> {
        self.lock()
            .set()
            .exclude_from_history()
            .text(text)
            .map_err(|e| clipboard_error(&e))
    }
}

// ---------------------------------------------------------------------------------------------
// The X server.

/// A reply that failed because the window is gone (an X11 error), or because the connection
/// broke.
enum Lost {
    Window,
    Connection,
}

impl From<ReplyError> for Lost {
    fn from(e: ReplyError) -> Self {
        match e {
            ReplyError::X11Error(_) => Lost::Window,
            ReplyError::ConnectionError(_) => Lost::Connection,
        }
    }
}

impl From<ConnectionError> for Lost {
    fn from(_: ConnectionError) -> Self {
        Lost::Connection
    }
}

/// The key of a combination with Ctrl.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    C,
    V,
    Z,
}

impl Key {
    fn keysym(self) -> u32 {
        match self {
            Key::C => KEYSYM_C,
            Key::V => KEYSYM_V,
            Key::Z => KEYSYM_Z,
        }
    }
}

/// The keycode that types `keysym` on the mapping `keysyms` (`per_keycode` symbols for each
/// keycode from `first`): the key whose first symbol it is, else the first key that has it in
/// any other place (a second layout, for a keyboard whose first layout is not Latin).
fn keycode_for(keysyms: &[u32], per_keycode: usize, first: u8, keysym: u32) -> Option<u8> {
    if per_keycode == 0 {
        return None;
    }
    let rows = || keysyms.chunks(per_keycode).enumerate();
    let row = rows()
        .find(|(_, row)| row.first() == Some(&keysym))
        .or_else(|| rows().find(|(_, row)| row.contains(&keysym)))?
        .0;
    u8::try_from(row).ok()?.checked_add(first)
}

/// The connection to the X server and what Redpen needs on it.
struct Server {
    conn: RustConnection,
    root: Window,
    /// A window of Redpen's own, never shown, that hears about the CLIPBOARD's owner.
    listener: Window,
    net_active_window: Atom,
    net_wm_pid: Atom,
    clipboard: Atom,
}

impl Server {
    fn connect() -> Result<Self, CaptureError> {
        let (conn, screen) = x11rb::connect(None).map_err(|_| x11_error())?;
        let root = conn
            .setup()
            .roots
            .get(screen)
            .map(|s| s.root)
            .ok_or_else(x11_error)?;
        let atom = |name: &[u8]| -> Result<Atom, CaptureError> {
            Ok(conn
                .intern_atom(false, name)
                .map_err(|_| x11_error())?
                .reply()
                .map_err(|_| x11_error())?
                .atom)
        };
        let net_active_window = atom(b"_NET_ACTIVE_WINDOW")?;
        let net_wm_pid = atom(b"_NET_WM_PID")?;
        let clipboard = atom(b"CLIPBOARD")?;
        // Both extensions answer their version before anything else is asked of them.
        conn.xfixes_query_version(5, 0)
            .map_err(|_| x11_error())?
            .reply()
            .map_err(|_| x11_error())?;
        conn.xtest_get_version(2, 2)
            .map_err(|_| xtest_error())?
            .reply()
            .map_err(|_| xtest_error())?;
        let listener = conn.generate_id().map_err(|_| x11_error())?;
        conn.create_window(
            0,
            listener,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new(),
        )
        .map_err(|_| x11_error())?
        .check()
        .map_err(|_| x11_error())?;
        Ok(Self {
            conn,
            root,
            listener,
            net_active_window,
            net_wm_pid,
            clipboard,
        })
    }

    /// One 32-bit value of a window's property; `None` when the window has no such property.
    fn property(
        &self,
        window: Window,
        property: Atom,
        kind: AtomEnum,
    ) -> Result<Option<u32>, Lost> {
        let reply = self
            .conn
            .get_property(false, window, property, kind, 0, 1)?
            .reply()?;
        Ok(reply.value32().and_then(|mut values| values.next()))
    }

    /// The window in front, as the window manager names it; `None` when it names none.
    fn active_window(&self) -> Result<Option<Window>, CaptureError> {
        match self.property(self.root, self.net_active_window, AtomEnum::WINDOW) {
            Ok(window) => Ok(window.filter(|w| *w != x11rb::NONE)),
            Err(_) => Err(x11_error()),
        }
    }

    /// The mouse pointer on the root window, and the modifier keys down now.
    fn pointer(&self) -> Result<(Point, KeyButMask), CaptureError> {
        let reply = self
            .conn
            .query_pointer(self.root)
            .map_err(|_| x11_error())?
            .reply()
            .map_err(|_| x11_error())?;
        let at = Point {
            x: i32::from(reply.root_x),
            y: i32::from(reply.root_y),
        };
        Ok((at, reply.mask))
    }

    /// The facts about `window`; `None` when it is gone. The focused element's role is asked
    /// only `with_role`, for the window in front: for any other it is not known.
    fn facts(&self, window: Window, with_role: bool) -> Result<Option<LinuxFacts>, CaptureError> {
        let pid = match self.property(window, self.net_wm_pid, AtomEnum::CARDINAL) {
            Ok(pid) => pid.filter(|p| *p != 0),
            Err(Lost::Window) => return Ok(None),
            Err(Lost::Connection) => return Err(x11_error()),
        };
        let comm = pid.and_then(|p| std::fs::read_to_string(format!("/proc/{p}/comm")).ok());
        let accessibility = match pid {
            // Redpen's own window (the popup) holds no field Redpen would read or type into.
            Some(p) if with_role && p != std::process::id() => atspi::focused_role(p),
            _ => Accessibility::NoFocus,
        };
        let (cursor, _) = self.pointer()?;
        Ok(Some(LinuxFacts {
            window,
            pid,
            comm,
            accessibility,
            cursor,
        }))
    }

    /// Presses and releases Ctrl+`key` through XTest.
    fn send_ctrl(&self, key: Key) -> Result<(), CaptureError> {
        let setup = self.conn.setup();
        let first = setup.min_keycode;
        let count = setup.max_keycode.saturating_sub(first).saturating_add(1);
        let mapping = self
            .conn
            .get_keyboard_mapping(first, count)
            .map_err(|_| xtest_error())?
            .reply()
            .map_err(|_| xtest_error())?;
        let per_keycode = usize::from(mapping.keysyms_per_keycode);
        let code = |keysym| {
            keycode_for(&mapping.keysyms, per_keycode, first, keysym).ok_or_else(xtest_error)
        };
        let control = code(KEYSYM_CONTROL_L)?;
        let letter = code(key.keysym())?;
        for (kind, keycode) in [
            (KEY_PRESS_EVENT, control),
            (KEY_PRESS_EVENT, letter),
            (KEY_RELEASE_EVENT, letter),
            (KEY_RELEASE_EVENT, control),
        ] {
            self.conn
                .xtest_fake_input(kind, keycode, x11rb::CURRENT_TIME, self.root, 0, 0, 0)
                .map_err(|_| xtest_error())?;
        }
        self.conn.sync().map_err(|_| xtest_error())
    }

    /// Starts or stops hearing about changes of the CLIPBOARD's owner.
    fn listen_for_owner(&self, on: bool) -> Result<(), CaptureError> {
        let mask = if on {
            SelectionEventMask::SET_SELECTION_OWNER
        } else {
            SelectionEventMask::from(0u32)
        };
        self.conn
            .xfixes_select_selection_input(self.listener, self.clipboard, mask)
            .map_err(|_| x11_error())?;
        self.conn.sync().map_err(|_| x11_error())
    }

    /// Sends Ctrl+C and waits up to `timeout` for the CLIPBOARD to get a new owner. True when
    /// it did: the app in front copied something.
    fn copy(&self, timeout: Duration) -> Result<bool, CaptureError> {
        self.listen_for_owner(true)?;
        let copied = self.copy_and_wait(timeout);
        let stopped = self.listen_for_owner(false);
        // Whatever arrived after the answer is of no use.
        while let Ok(Some(_)) = self.conn.poll_for_event() {}
        let copied = copied?;
        stopped?;
        Ok(copied)
    }

    fn copy_and_wait(&self, timeout: Duration) -> Result<bool, CaptureError> {
        // Owner changes from before the key press are not the copy.
        while self
            .conn
            .poll_for_event()
            .map_err(|_| x11_error())?
            .is_some()
        {}
        self.send_ctrl(Key::C)?;
        let deadline = Instant::now() + timeout;
        loop {
            while let Some(event) = self.conn.poll_for_event().map_err(|_| x11_error())? {
                if let Event::XfixesSelectionNotify(change) = event
                    && change.selection == self.clipboard
                {
                    return Ok(true);
                }
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(POLL);
        }
    }

    /// Asks the window manager to bring `window` to the front, and waits up to [`FOCUS_WAIT`]
    /// for it to be there.
    fn activate(&self, window: Window) -> Result<bool, CaptureError> {
        let message = ClientMessageEvent::new(
            32,
            window,
            self.net_active_window,
            [SOURCE_PAGER, x11rb::CURRENT_TIME, 0, 0, 0],
        );
        self.conn
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                message,
            )
            .map_err(|_| x11_error())?;
        self.conn.sync().map_err(|_| x11_error())?;
        let deadline = Instant::now() + FOCUS_WAIT;
        loop {
            if self.active_window()? == Some(window) {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(POLL);
        }
    }
}

/// The X11 window id a [`WindowRef`] names; `None` when it is not one.
fn window_id(w: &WindowRef) -> Option<Window> {
    u32::try_from(w.id).ok().filter(|id| *id != x11rb::NONE)
}

// ---------------------------------------------------------------------------------------------
// The capture.

struct Desktop {
    server: Server,
    clipboard: X11Clipboard,
}

/// The [`Capture`] of Linux X11. It connects to the X server on first use, and again after a
/// connection that failed, so it can be made before the display is known to be there.
pub struct X11Capture {
    desktop: Mutex<Option<Desktop>>,
}

impl std::fmt::Debug for X11Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("X11Capture").finish_non_exhaustive()
    }
}

impl Default for X11Capture {
    fn default() -> Self {
        Self::new()
    }
}

impl X11Capture {
    pub fn new() -> Self {
        // Ready before the first capture has to ask for a role within its time limit.
        atspi::warm();
        Self {
            desktop: Mutex::new(None),
        }
    }

    /// Runs `call` with the connection and the clipboard, making them first when needed. One
    /// call at a time: a capture step is never mixed with another's keys or clipboard writes.
    fn with<T>(
        &self,
        call: impl FnOnce(&Desktop) -> Result<T, CaptureError>,
    ) -> Result<T, CaptureError> {
        let mut slot = self.desktop.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(Desktop {
                server: Server::connect()?,
                clipboard: X11Clipboard::new()?,
            });
        }
        let result = call(slot.as_ref().expect("the desktop was just made"));
        // A broken connection is made again on the next call.
        if matches!(&result, Err(CaptureError::System(code)) if code == "x11") {
            *slot = None;
        }
        result
    }
}

impl Capture for X11Capture {
    fn foreground(&self) -> Result<Foreground, CaptureError> {
        self.with(|d| {
            let window = d
                .server
                .active_window()?
                .ok_or(CaptureError::NothingCopied)?;
            let facts = d
                .server
                .facts(window, true)?
                .ok_or(CaptureError::NothingCopied)?;
            Ok(foreground_from_facts(&facts))
        })
    }

    fn inspect(&self, w: &WindowRef) -> Result<Option<Foreground>, CaptureError> {
        let Some(window) = window_id(w) else {
            return Ok(None);
        };
        self.with(|d| {
            let in_front = d.server.active_window()? == Some(window);
            let Some(facts) = d.server.facts(window, in_front)? else {
                return Ok(None);
            };
            let fg = foreground_from_facts(&facts);
            // A window id the server gave to another process is another window.
            Ok((fg.window == *w).then_some(fg))
        })
    }

    fn modifiers_down(&self) -> bool {
        let held = KeyButMask::SHIFT | KeyButMask::CONTROL | KeyButMask::MOD1 | KeyButMask::MOD4;
        self.with(|d| Ok(d.server.pointer()?.1.intersects(held)))
            .unwrap_or(false)
    }

    fn read_selection(&self, timeout: Duration) -> Result<String, CaptureError> {
        self.with(|d| {
            let started = Instant::now();
            let saved = d.clipboard.save()?;
            if !d.server.copy(timeout)? {
                // Nothing was copied, so the clipboard is as it was: nothing to put back.
                return Err(CaptureError::NothingCopied);
            }
            let copied = d.clipboard.text();
            d.clipboard.restore(&saved)?;
            let copied = copied?;
            tracing::debug!(
                elapsed_ms = started.elapsed().as_millis() as u64,
                copied = copied.as_ref().map(String::len).unwrap_or(0),
                "read_selection"
            );
            copied.ok_or(CaptureError::NothingCopied)
        })
    }

    fn focus(&self, w: &WindowRef) -> Result<bool, CaptureError> {
        let window = window_id(w).ok_or(CaptureError::WindowGone)?;
        self.with(|d| {
            if d.server.facts(window, false)?.is_none() {
                return Err(CaptureError::WindowGone);
            }
            if d.server.active_window()? == Some(window) {
                return Ok(true);
            }
            d.server.activate(window)
        })
    }

    fn paste(&self, text: &str, restore_delay: Duration) -> Result<(), CaptureError> {
        self.with(|d| {
            let saved = d.clipboard.save()?;
            let typed = d
                .clipboard
                .set_temporary_text(text)
                .and_then(|()| d.server.send_ctrl(Key::V))
                .map(|()| std::thread::sleep(restore_delay));
            // Put back what the clipboard held, even when the paste itself failed half way.
            let restored = d.clipboard.restore(&saved);
            tracing::debug!(bytes = text.len(), "paste");
            typed.and(restored)
        })
    }

    fn send_undo(&self) -> Result<(), CaptureError> {
        self.with(|d| d.server.send_ctrl(Key::Z))
    }

    fn set_clipboard_text(&self, text: &str) -> Result<(), CaptureError> {
        self.with(|d| d.clipboard.set_text(text))
    }

    fn can_type(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mapping of three keys from keycode 8, two symbols each.
    const MAPPING: [u32; 6] = [0x0061, 0x0041, 0x06D3, 0x0063, 0x0063, 0x0043];

    #[test]
    fn a_keycode_is_the_key_whose_first_symbol_matches() {
        // Keycode 10 types `c` first; keycode 9 has it only on its second layout.
        assert_eq!(keycode_for(&MAPPING, 2, 8, 0x0063), Some(10));
        assert_eq!(keycode_for(&MAPPING, 2, 8, 0x0061), Some(8));
    }

    #[test]
    fn a_symbol_on_a_second_layout_still_has_a_keycode() {
        assert_eq!(keycode_for(&MAPPING, 2, 8, 0x0043), Some(10));
        assert_eq!(keycode_for(&MAPPING[..4], 2, 8, 0x0063), Some(9));
    }

    #[test]
    fn a_symbol_no_key_types_has_no_keycode() {
        assert_eq!(keycode_for(&MAPPING, 2, 8, KEYSYM_Z), None);
        assert_eq!(keycode_for(&MAPPING, 0, 8, 0x0063), None);
        assert_eq!(keycode_for(&[], 2, 8, 0x0063), None);
        // A keycode past 255 does not exist.
        assert_eq!(keycode_for(&MAPPING, 2, 254, 0x0063), None);
    }

    #[test]
    fn the_keys_are_the_latin_letters() {
        assert_eq!(Key::C.keysym(), u32::from(b'c'));
        assert_eq!(Key::V.keysym(), u32::from(b'v'));
        assert_eq!(Key::Z.keysym(), u32::from(b'z'));
    }

    #[test]
    fn a_window_ref_names_an_x11_window_or_none() {
        assert_eq!(
            window_id(&WindowRef {
                id: 0x0460_0007,
                pid: 1
            }),
            Some(0x0460_0007)
        );
        assert_eq!(window_id(&WindowRef { id: 0, pid: 1 }), None);
        assert_eq!(
            window_id(&WindowRef {
                id: u64::from(u32::MAX) + 1,
                pid: 1
            }),
            None
        );
    }

    #[test]
    fn clipboard_errors_keep_only_redpen_s_own_words() {
        assert_eq!(
            clipboard_error(&arboard::Error::ClipboardOccupied),
            CaptureError::ClipboardBusy
        );
        let unknown = arboard::Error::Unknown {
            description: "the display went away".into(),
        };
        assert_eq!(clipboard_error(&unknown), CaptureError::system("clipboard"));
        assert_eq!(
            present::<String>(Err(arboard::Error::ContentNotAvailable)),
            Ok(None)
        );
        assert_eq!(present(Ok(7)), Ok(Some(7)));
        assert_eq!(
            present::<String>(Err(unknown)),
            Err(CaptureError::system("clipboard"))
        );
    }

    #[test]
    fn a_saved_clipboard_prints_sizes_only() {
        let saved = SavedClipboard {
            text: Some("a secret".into()),
            html: Some("<b>a secret</b>".into()),
            image: None,
        };
        let printed = format!("{saved:?}");
        assert!(!printed.contains("secret"), "{printed}");
        assert!(printed.contains("text_bytes: Some(8)"), "{printed}");
        assert!(!saved.is_empty());
        assert!(SavedClipboard::default().is_empty());
    }

    #[test]
    fn without_a_display_the_capture_says_so_and_holds_no_keys() {
        // Run only where there is no X server to connect to (the plain test run of CI).
        if std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) {
            return;
        }
        let capture = X11Capture::new();
        assert!(capture.can_type());
        assert!(!capture.modifiers_down());
        assert_eq!(capture.foreground(), Err(CaptureError::system("x11")));
        assert_eq!(capture.send_undo(), Err(CaptureError::system("x11")));
        assert_eq!(
            capture.inspect(&WindowRef { id: 0, pid: 0 }),
            Ok(None),
            "a window id of none is no window, with or without a display"
        );
    }
}
