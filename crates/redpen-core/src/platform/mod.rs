//! The platform boundary (docs/ARCHITECTURE.md §3): the [`Capture`] trait that reads a selection
//! and types text back, the refusals of [`check_allowed`], and [`FakeCapture`] for tests. The
//! Windows implementation is in `redpen-os` (module 05), the Linux ones too (module 07).
//! [`placement`] decides where the popup goes (module 06). [`env`] tells the platforms apart
//! and holds what differs between them; [`linux`] turns the facts the Linux capture reads into
//! the window the refusals judge (module 07).

pub mod capture;
pub mod env;
pub mod fake;
pub mod linux;
pub mod placement;

pub use capture::{Capture, CaptureError, Foreground, Point, Rect, WindowRef, check_allowed};
pub use env::{
    Env, FakeEnv, Platform, default_blocklist, default_hotkeys, detect_platform, platform_for,
    privacy_note,
};
pub use fake::{CaptureCall, FakeCapture};
pub use linux::{
    Accessibility, DEFAULT_BLOCKLIST_LINUX, LINUX_PASSWORD_NOTE, LinuxFacts, PASSWORD_ROLE,
    PORTAL_UNAVAILABLE, WAYLAND_COPY_FIRST, WAYLAND_ON_CLIPBOARD, foreground_from_facts,
    portal_trigger, process_name,
};
pub use placement::place;
