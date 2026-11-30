# 07: Capture on Linux

## Goal

Checking and rewriting work on Linux X11 with the same privacy rules as on Windows, and on Wayland
as far as the desktop allows, with the limits stated in the app rather than hidden. Redpen does not
ship a macOS build (docs/PRODUCT.md §2).

## Depends on

05, 06.

## Scope

- **Linux X11 `Capture`**: foreground window by `_NET_ACTIVE_WINDOW`, process by `_NET_WM_PID` and
  `/proc/<pid>/comm`; Ctrl+C and Ctrl+V through XTest (`x11rb`); CLIPBOARD save and restore of text,
  HTML and images through `arboard`, with Redpen keeping ownership until the restored contents are
  served; password fields refused through AT-SPI (role `password text`) when the accessibility bus
  is reachable; otherwise Settings → Privacy says "On Linux, Redpen can't always detect password
  fields. Keep your password manager in the blocklist."
- **Linux Wayland** (detected from `XDG_SESSION_TYPE` or `WAYLAND_DISPLAY`): global shortcuts
  through the desktop portal's GlobalShortcuts interface where offered; no synthetic input. The check
  hotkey works on the clipboard: "On Wayland, copy the text first (Ctrl+C), then press the
  shortcut." Results go to the clipboard with "On Wayland, Redpen can't type into other apps. The
  text is on your clipboard: press Ctrl+V."
- The default Linux blocklist (`1password`, `bitwarden`, `keepassxc`, `seahorse`), verified here
  against each app's process name.
- The manual checklists for X11 and one Wayland desktop (docs/TESTING.md §8). CI already runs
  `verify` on `ubuntu-latest` from module 00.

## Files

- `crates/redpen-os/src/{linux/mod.rs, linux/x11.rs, linux/atspi.rs, linux/wayland.rs}`
- `crates/redpen-core/src/store/settings.rs` (defaults per platform)
- `docs/TESTING.md` §8 (the two new lists)
- `THIRD_PARTY.md` (`x11rb`, `arboard`, the AT-SPI and portal crates chosen, each licence verified)
- Tests: `crates/redpen-core/tests/07_platforms.rs` (fakes), `crates/redpen-os/tests/07_linux.rs`

## Interfaces

The `Capture` trait is unchanged (module 05). Added:

```rust
pub enum Platform { Windows, LinuxX11, LinuxWayland }
pub fn detect_platform(env: &dyn Env) -> Platform;
pub fn default_hotkeys(p: Platform) -> Hotkeys;
pub trait Capture { /* … */ fn can_type(&self) -> bool; }          // false on Wayland
```

Messages: the two Wayland messages and the Linux password note above.

## Out of scope

- A macOS build: GSpot already covers macOS (docs/PRODUCT.md §2).
- Installers: module 10.
- Wayland synthetic input through the RemoteDesktop portal: later.

## Design notes

- Decided: on Wayland Redpen cannot see the focused field, so it never sends a key there; the only
  text it reads is text the user copied. On X11 it refuses a password field whenever the
  accessibility bus can tell it; without the bus it relies on the blocklist and says so in
  Settings → Privacy.
- Decided before implementation, so the core, the Linux code, the shell and their tests agree:
  - **Dependencies**, Linux-only in `redpen-os` (`[target.'cfg(target_os = "linux")'.dependencies]`),
    each checked against `deny.toml` on 2026-11-26: `x11rb` 0.14 with `xtest` and `xfixes` (MIT OR
    Apache-2.0), `arboard` 3.7 (MIT OR Apache-2.0), `atspi` 0.30 (Apache-2.0 OR MIT), `ashpd` 0.14
    without default features, with `tokio` and `global_shortcuts` (MIT); the last two speak D-Bus
    through `zbus` (MIT). They compile only on Linux, so the Ubuntu runner is where they build and
    run; nothing of them is compiled on Windows. Every item under `redpen_os::linux` is behind
    `#[cfg(target_os = "linux")]`.
  - **Logic apart from system calls.** What to refuse and what to say is decided by pure code in
    `redpen_core::platform` (new files `env.rs` and `linux.rs`, re-exported from
    `redpen_core::platform`), tested with fake facts on every operating system; `redpen-os` only
    collects the facts and sends the keys.
    ```rust
    // redpen_core::platform
    pub trait Env: Send + Sync { fn var(&self, name: &str) -> Option<String>; }
    pub struct FakeEnv;          // FakeEnv::new(), .with(name, value) -> Self (builder)
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]   // "windows" | "linux_x11" | "linux_wayland"
    pub enum Platform { Windows, LinuxX11, LinuxWayland }
    pub fn platform_for(os: &str, env: &dyn Env) -> Platform;
    pub fn detect_platform(env: &dyn Env) -> Platform;        // platform_for(std::env::consts::OS, env)
    pub fn default_hotkeys(p: Platform) -> Hotkeys;           // Ctrl+Alt+R on every platform
    pub fn default_blocklist(p: Platform) -> Vec<String>;
    pub fn privacy_note(p: Platform, accessibility_reachable: bool) -> Option<&'static str>;

    // redpen_core::platform::linux
    pub const DEFAULT_BLOCKLIST_LINUX: [&str; 4] = ["1password", "bitwarden", "keepassxc", "seahorse"];
    pub const WAYLAND_COPY_FIRST: &str = "On Wayland, copy the text first (Ctrl+C), then press the shortcut.";
    pub const WAYLAND_ON_CLIPBOARD: &str =
        "On Wayland, Redpen can't type into other apps. The text is on your clipboard: press Ctrl+V.";
    pub const LINUX_PASSWORD_NOTE: &str =
        "On Linux, Redpen can't always detect password fields. Keep your password manager in the blocklist.";
    pub const PORTAL_UNAVAILABLE: &str =
        "This desktop doesn't offer global shortcuts to apps, so the check shortcut is off.";
    pub const PASSWORD_ROLE: &str = "password text";
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Accessibility { Role(String), NoFocus, Unreachable }
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct LinuxFacts {
        pub window: u32,            // the X11 window id of _NET_ACTIVE_WINDOW
        pub pid: Option<u32>,       // _NET_WM_PID
        pub comm: Option<String>,   // the contents of /proc/<pid>/comm, as read
        pub accessibility: Accessibility,
        pub cursor: Point,
    }
    pub fn process_name(comm: &str) -> String;                 // trimmed (the trailing newline), lower-case
    pub fn foreground_from_facts(f: &LinuxFacts) -> Foreground;
    pub fn portal_trigger(hotkey: &str) -> Option<String>;     // "Ctrl+Alt+R" -> "CTRL+ALT+r"
    ```
    `SystemEnv` (reads the process environment; an empty value counts as unset) is in `redpen-os`,
    not in the core, which never reads the environment itself (invariant 10).
  - **`platform_for`**: `os` equal to `"windows"` gives `Windows`. Otherwise `XDG_SESSION_TYPE`
    (trimmed, any case) decides when it is `wayland` or `x11`; with any other value or none, a
    non-empty `WAYLAND_DISPLAY` gives `LinuxWayland`; everything else is `LinuxX11`. So
    `XDG_SESSION_TYPE=x11` wins over a `WAYLAND_DISPLAY` that is also set.
  - **`foreground_from_facts`**: `window` is `WindowRef { id: window as u64, pid: pid or 0 }`;
    `process` is `process_name(comm)` or empty when there is none; `is_password` is true exactly
    when `accessibility` is `Role(r)` and `r`, trimmed and lower-cased, equals `PASSWORD_ROLE`;
    `secure_input` and `elevated` are false, `caret` is `None`, `cursor` is copied. `NoFocus` and
    `Unreachable` both give `is_password` false. The existing `check_allowed` then decides, with
    the user's blocklist, exactly as on Windows.
  - **Defaults per platform.** `default_blocklist(Windows)` is the existing `DEFAULT_BLOCKLIST`;
    both Linux platforms get `DEFAULT_BLOCKLIST_LINUX` (the names are what `/proc/<pid>/comm` holds
    for each app: `1password`, `bitwarden`, `keepassxc`, `seahorse`). `Settings::default()` and
    `Settings::for_locale` are unchanged. New: `Settings::for_platform(p: Platform, locale:
    Option<&str>) -> Settings` (as `for_locale`, with `hotkeys` and `privacy.blocklist` from the
    platform) and `Settings::load_for_platform(config_dir, p, locale)`, which the app uses; a
    settings file that has no `privacy.blocklist` gets the platform's list.
  - **`Capture::can_type(&self) -> bool`** is a required method: true for Windows and X11, false
    for Wayland. `FakeCapture` answers true until `set_can_type(&self, can: bool)`; `can_type` is a
    plain question and is **not** recorded among the fake's calls, so the call sequences of
    earlier modules stay as they are.
  - **Accept reports what it did.** `redpen_core::flow::deliver::Delivered { Typed, OnClipboard }`
    (serialised `"typed"` / `"on_clipboard"`); `deliver` returns `Result<Delivered, CaptureError>`
    and `Sessions::accept` returns `Result<Delivered, SessionError>`. When `can_type()` is false,
    `deliver` makes exactly one capture call, `set_clipboard_text(text)`, and returns
    `OnClipboard`: no `inspect`, `focus`, `foreground`, `paste` or `send_undo`, and nothing is
    remembered for Undo. Otherwise it behaves as before and returns `Typed`.
  - **The `accept` command** returns `{"delivered": "typed"}` or `{"delivered": "on_clipboard",
    "message": WAYLAND_ON_CLIPBOARD}`. On `on_clipboard` the shell shows the popup again and the
    popup shows the message on its notice line (where "Copied" appears); the text stays open until
    the user closes the popup. In `app/src/ipc.ts`: `type AcceptOutcome = { delivered: 'typed' |
    'on_clipboard'; message?: string }` and `accept(...): Promise<AcceptOutcome>`.
  - **Two new errors** in `CaptureError`, neither a refusal: `CopyFirst` (kind `CopyFirst`, the
    message is `WAYLAND_COPY_FIRST`), which the Wayland capture returns from `read_selection` when
    the clipboard holds no text; and `System(String)` (kind `System`, serialised with `code`, the
    message is "The desktop refused the request ({code})."), which the Linux captures use where
    Windows uses `Os`. Its code is one of Redpen's own short words (`x11`, `xtest`, `clipboard`,
    `portal`, `wayland`), never text from the system. `Os` and its message are unchanged.
  - **The password note.** `privacy_note` gives `Some(LINUX_PASSWORD_NOTE)` exactly for `LinuxX11`
    with the accessibility bus unreachable, otherwise `None`. `settings_get` carries it as
    `privacy_note`, left out when there is none, and Settings → Privacy shows it above the
    blocklist.
  - **The Linux captures** (`redpen_os::linux`): `X11Capture` and `WaylandCapture` implement
    `Capture`; `capture_for(p: Platform) -> Arc<dyn Capture>` picks one; `accessibility_reachable()
    -> bool` says whether the accessibility bus answers. The app's `system_capture()` calls
    `capture_for(detect_platform(&SystemEnv))` on Linux. The shortcut's "can't read a selection on
    this system yet" path of module 06 stays for a system with no capture and is no longer used
    on Linux.
  - **X11** (`linux/x11.rs`): the window in front is the root's `_NET_ACTIVE_WINDOW`; none gives
    `NothingCopied`. `inspect(w)` gives the facts when the window still exists and its
    `_NET_WM_PID` equals `w.pid`, otherwise `None`. `modifiers_down` reads the pointer query's
    mask (Shift, Control, Mod1, Mod4). Ctrl+C, Ctrl+V and Ctrl+Z are XTest key presses with
    keycodes found from the keysyms. A copy is seen as a change of the CLIPBOARD owner (XFixes)
    after the Ctrl+C, within `copy_timeout_ms`. `focus(w)` sends `_NET_ACTIVE_WINDOW` to the root
    and reports whether `w` is then in front. One clipboard object lives as long as the capture,
    so Redpen still owns the selection when another app asks for the restored contents.
    ```rust
    // redpen_os::linux::x11
    pub struct X11Clipboard;    // new() -> Result<Self, CaptureError>
    pub struct SavedClipboard;  // text, HTML and image, each when present
    impl X11Clipboard {
        pub fn save(&self) -> Result<SavedClipboard, CaptureError>;
        pub fn restore(&self, saved: &SavedClipboard) -> Result<(), CaptureError>;
        pub fn text(&self) -> Result<Option<String>, CaptureError>;
        pub fn html(&self) -> Result<Option<String>, CaptureError>;
        pub fn set_text(&self, text: &str) -> Result<(), CaptureError>;
        pub fn set_html(&self, html: &str, alt_text: &str) -> Result<(), CaptureError>;
    }
    ```
  - **AT-SPI** (`linux/atspi.rs`): `focused_role(pid: u32) -> Accessibility` finds the focused
    element of the application with that process id and gives its role name; it answers within
    150 ms (`NoFocus` when it cannot find one in time) and `Unreachable` when there is no
    accessibility bus.
  - **Wayland** (`linux/wayland.rs`): `WaylandCapture` sends no key. `foreground` gives a default
    `Foreground` (window 0, no process); `modifiers_down` is false; `read_selection` returns the
    clipboard's text or `CopyFirst`; `focus` is false; `paste` and `send_undo` are never reached and
    return `System("wayland")`. The check shortcut is bound through the desktop portal's
    GlobalShortcuts interface (shortcut id `check`, description "Check the copied text", preferred
    trigger `portal_trigger` of the setting); where the portal does not offer the interface,
    `settings_get` carries `PORTAL_UNAVAILABLE` as `hotkey_problem`. `portal_trigger` writes
    modifiers as `CTRL`, `ALT`, `SHIFT`, `LOGO` (for Win or Super), in that order, joined with `+`,
    then the key: a letter in lower case, a digit or `F1` to `F12` as written; anything else is
    `None`.
  - **The real X11 tests** (`crates/redpen-os/tests/07_linux.rs`, `#![cfg(target_os = "linux")]`)
    replace the clipboard, so they run only with `REDPEN_DESKTOP_TESTS=1` and otherwise print a
    skip line and pass, as the Windows desktop tests do. CI runs them on `ubuntu-latest` in a step
    after `verify`: `dbus-run-session -- xvfb-run -a cargo test -p redpen-os --test 07_linux --
    --test-threads=1`. They use `X11Clipboard` only (no window manager runs there, so there is no
    active window): put HTML with its plain text on the clipboard, save, replace it with other
    text, restore, and read both back.
- Decided during implementation:
  - **Dependencies as built.** `atspi` is built with its `zbus` feature, which only re-exports the
    `zbus` it already uses (for the bus's own "which process owns this name" call). `futures-util`
    0.3 (MIT OR Apache-2.0, already in the build through reqwest and Tauri) is a direct
    dependency of `redpen-os` on Linux, to read the portal's stream of presses, and `tokio` is
    one there too, with `sync`. `atspi` speaks D-Bus through `zbus` 5 and `ashpd` through
    `zbus` 6, so both versions are in the Linux build. `arboard` keeps its default features: on
    Wayland the clipboard is reached through XWayland; its `wayland-data-control` feature
    (`wl-clipboard-rs`) is left for later, with the licences it would bring still to verify.
  - **One background thread for D-Bus.** The accessibility and portal calls run on a
    one-worker runtime of `redpen-os`'s own and are waited for with a limit, so a capture call
    made from the app's async code never waits on the runtime it runs on.
  - **`focused_role` in 150 ms.** It finds the applications on the accessibility bus whose
    connection belongs to the process id, asks each for its focused element in one call (the
    Collection interface, state `focused`), and where the toolkit does not answer that, walks
    the application's elements nearest first, skipping what is not `showing`, up to 2,000
    elements. The connection is made when the X11 capture is created, so the first capture does
    not spend its limit on connecting, and made again after the bus goes away. The role is asked
    only for the window in front, and never for Redpen's own process. `accessibility_reachable`
    waits up to one second and is asked each time Settings is read, on X11 only.
  - **`inspect` on X11** follows the `Capture` trait: the password flag is known only for the
    window in front; for a window behind another it is false, and Accept checks again once the
    window is in front (Acceptance test 4).
  - **`focus` on X11** sends `_NET_ACTIVE_WINDOW` with source 2 (a pager) and the current time,
    then looks for up to 300 ms, every 5 ms, whether the window manager made the window the
    active one. A window that no longer exists is `WindowGone`.
  - **Keycodes** are looked up at every key press from the keyboard mapping in use: the key
    whose first symbol is the wanted one, else the first key that has it in any place, so a
    keyboard whose first layout is not Latin still gets Ctrl+C, Ctrl+V and Ctrl+Z.
  - **A copy that changes nothing.** When the CLIPBOARD's owner does not change within the
    timeout, the clipboard was never touched: nothing is restored and the answer is
    `NothingCopied`. The listener for owner changes is on only while a capture waits.
  - **What the X11 clipboard puts back.** The clipboard takes one entry at a time: the text with
    its HTML when there was text; otherwise the image; otherwise the HTML alone; and it is
    emptied when it held none of the three. Files and other targets are not put back. The
    temporary text of a paste carries the hint clipboard managers read to leave an entry out of
    their history. A text that is not valid Unicode counts as no text.
  - **Process ids in sandboxes.** `_NET_WM_PID` of a Flatpak or Snap app can be a number from
    inside its sandbox, so `/proc/<pid>/comm` names nothing or another process and the blocklist
    does not match. The HANDBOOK says so; the manual checklist records it for KeePassXC's
    Flatpak. Asking the X server itself for the client's process id (the X-Resource extension)
    is left for later.
  - **The X11 connection** is made on first use and again after a call that failed with
    `System("x11")`, so the capture can be created before the display is known to be there.
  - **The portal shortcut.** `redpen_os::linux::bind_check_shortcut(trigger, on_press) ->
    Result<PortalShortcut, CaptureError>` returns once the portal has opened a session (within
    2 s, else `System("portal")`); the desktop's own confirmation dialog, where it shows one,
    is answered afterwards, and presses arrive from then on. Dropping the `PortalShortcut`
    closes the session. A user who declines in that dialog gets no shortcut and no message
    from Redpen: the desktop told them. In the app, `hotkeys::PortalRegistrar` implements the
    same `HotkeyRegistrar` as the plugin's registrar over that call, so pausing, resuming and
    changing the shortcut are the rules of module 06 unchanged; a combination with no portal
    spelling (Space, F13 and above) is bound without a preferred trigger. On Wayland a refused
    registration is shown as `PORTAL_UNAVAILABLE` in `hotkey_problem` and as the message of
    `settings_update`'s `HotkeyInUse`.
  - **`settings_get` also carries `platform`** (`"windows"`, `"linux_x11"` or `"linux_wayland"`),
    so Settings → Privacy takes a program name as the desktop writes it: on Linux the name is
    kept as typed, where on Windows `.exe` is added to a name without an extension.
  - **Accept on Wayland does not hide the popup** first (there is no window to give way to); the
    session stays open and no Undo is offered, since nothing was typed.
  - **A system with no capture** (neither Windows nor Linux) keeps module 06's "can't read a
    selection on this system yet" answer; its stand-in capture answers `can_type` false.
  - **Not built here:** the X11 capture's own steps (active window, XTest keys, the copy wait)
    have no automated test on a real desktop, because no window manager runs under `xvfb-run`;
    they are in the manual X11 list. The Linux-only lines of the app shell (choosing the
    capture and the registrar) compile only on the Ubuntu runner.

## Acceptance tests

Fake tests in `crates/redpen-core/tests/07_platforms.rs`; real-API tests in
`crates/redpen-os/tests/07_linux.rs` (`ubuntu-latest` under `xvfb-run`); the rest in the manual
checklists.

1. X11 real (`xvfb-run`): CLIPBOARD text and HTML are identical after a save and restore cycle.
2. X11 fake: `_NET_WM_PID` 4242 with `/proc/4242/comm` `keepassxc` → the process is `keepassxc`,
   capture is refused with `Blocklisted` (the default list) and no Ctrl+C is sent.
3. X11 fake: the AT-SPI role of the focused element is `password text` → `PasswordField`; no Ctrl+C
   sent.
4. X11 fake: the focused element turns into a password field between capture and Accept → nothing
   pasted, Copy offered.
5. Wayland fake (`XDG_SESSION_TYPE=wayland`): `can_type()` is false; Accept puts the result on the
   clipboard and shows the Wayland message; no synthetic-input call.
6. Linux fake with no AT-SPI bus → the password note is shown in Settings → Privacy.
7. `default_hotkeys(LinuxX11)` → Ctrl+Alt+R, as on Windows; `detect_platform` with
   `WAYLAND_DISPLAY` set → `LinuxWayland`.
8. `verify` passes on `ubuntu-latest` with the Linux capture compiled in.

## Status

Done (2026-11-30)
