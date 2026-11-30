//! What the Linux captures decide without touching the system
//! (docs/modules/07-capture-linux.md): the facts `redpen-os` collects about the window in front
//! become a [`Foreground`] here, so the refusals are the same code on every platform and are
//! tested with made-up facts on any operating system. The messages Linux adds are here too.

use super::capture::{Foreground, Point, WindowRef};

/// The processes capture refuses by default on Linux: what `/proc/<pid>/comm` holds for
/// 1Password, Bitwarden, KeePassXC and GNOME's Passwords and Keys.
pub const DEFAULT_BLOCKLIST_LINUX: [&str; 4] = ["1password", "bitwarden", "keepassxc", "seahorse"];

/// The check shortcut on Wayland with no text on the clipboard.
pub const WAYLAND_COPY_FIRST: &str =
    "On Wayland, copy the text first (Ctrl+C), then press the shortcut.";

/// Accept on Wayland: the result is on the clipboard instead of typed.
pub const WAYLAND_ON_CLIPBOARD: &str =
    "On Wayland, Redpen can't type into other apps. The text is on your clipboard: press Ctrl+V.";

/// Settings → Privacy on Linux X11 while the accessibility bus cannot be reached.
pub const LINUX_PASSWORD_NOTE: &str = "On Linux, Redpen can't always detect password fields. Keep your password manager in the blocklist.";

/// Settings → General on a Wayland desktop whose portal does not offer global shortcuts.
pub const PORTAL_UNAVAILABLE: &str =
    "This desktop doesn't offer global shortcuts to apps, so the check shortcut is off.";

/// The AT-SPI role name of a password field.
pub const PASSWORD_ROLE: &str = "password text";

/// What the accessibility bus says about the focused element of the app in front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accessibility {
    /// The focused element's role name, as AT-SPI gives it.
    Role(String),
    /// The bus answered, but no focused element was found in time.
    NoFocus,
    /// There is no accessibility bus.
    Unreachable,
}

/// The facts about the window in front on X11, as read from the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinuxFacts {
    /// The X11 window id of `_NET_ACTIVE_WINDOW`.
    pub window: u32,
    /// `_NET_WM_PID` of that window.
    pub pid: Option<u32>,
    /// The contents of `/proc/<pid>/comm`, as read.
    pub comm: Option<String>,
    pub accessibility: Accessibility,
    /// The mouse pointer.
    pub cursor: Point,
}

/// The process name the blocklist compares: `comm` without its trailing newline or other
/// surrounding white space, in lower case.
pub fn process_name(comm: &str) -> String {
    comm.trim().to_lowercase()
}

/// The [`Foreground`] of `f`: the window and its process id (0 when the window does not say),
/// the process name, and a password field exactly when the focused element's role is
/// [`PASSWORD_ROLE`]. Linux has no secure-input mode and no elevated windows as Windows knows
/// them, and X11 does not say where the text cursor is, so those are false and `None`.
pub fn foreground_from_facts(f: &LinuxFacts) -> Foreground {
    let is_password = match &f.accessibility {
        Accessibility::Role(role) => role.trim().to_lowercase() == PASSWORD_ROLE,
        Accessibility::NoFocus | Accessibility::Unreachable => false,
    };
    Foreground {
        window: WindowRef {
            id: u64::from(f.window),
            pid: f.pid.unwrap_or(0),
        },
        process: f.comm.as_deref().map(process_name).unwrap_or_default(),
        is_password,
        secure_input: false,
        elevated: false,
        caret: None,
        cursor: f.cursor,
    }
}

/// `hotkey` (`Ctrl+Alt+R`) as the desktop portal's GlobalShortcuts interface writes a trigger
/// (`CTRL+ALT+r`): the modifiers `CTRL`, `ALT`, `SHIFT` and `LOGO` (for Win, Super or Meta), in
/// that order, then the key: a letter in lower case, a digit, or `F1` to `F12` as written.
/// `None` for anything else, a combination with no key or with a modifier named twice.
pub fn portal_trigger(hotkey: &str) -> Option<String> {
    let tokens: Vec<&str> = hotkey.split('+').map(str::trim).collect();
    let (key, modifiers) = tokens.split_last()?;
    let (mut ctrl, mut alt, mut shift, mut logo) = (false, false, false, false);
    for m in modifiers {
        let flag = match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => &mut ctrl,
            "alt" => &mut alt,
            "shift" => &mut shift,
            "win" | "super" | "meta" | "logo" => &mut logo,
            _ => return None,
        };
        if *flag {
            return None;
        }
        *flag = true;
    }
    let key = portal_key(key)?;
    let mut parts: Vec<&str> = Vec::new();
    for (on, name) in [
        (ctrl, "CTRL"),
        (alt, "ALT"),
        (shift, "SHIFT"),
        (logo, "LOGO"),
    ] {
        if on {
            parts.push(name);
        }
    }
    parts.push(&key);
    Some(parts.join("+"))
}

fn portal_key(key: &str) -> Option<String> {
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => {
            return Some(c.to_ascii_lowercase().to_string());
        }
        (Some(c), None) if c.is_ascii_digit() => return Some(c.to_string()),
        _ => {}
    }
    let upper = key.to_ascii_uppercase();
    let digits = upper.strip_prefix('F')?;
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u8 = digits.parse().ok()?;
    (1..=12).contains(&n).then(|| format!("F{n}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{CaptureError, check_allowed};

    fn facts() -> LinuxFacts {
        LinuxFacts {
            window: 0x0460_0007,
            pid: Some(4242),
            comm: Some("gedit\n".into()),
            accessibility: Accessibility::Role("text".into()),
            cursor: Point { x: 640, y: 480 },
        }
    }

    fn linux_blocklist() -> Vec<String> {
        DEFAULT_BLOCKLIST_LINUX.map(String::from).to_vec()
    }

    #[test]
    fn messages_are_the_spec_strings() {
        assert_eq!(
            WAYLAND_COPY_FIRST,
            "On Wayland, copy the text first (Ctrl+C), then press the shortcut."
        );
        assert_eq!(
            WAYLAND_ON_CLIPBOARD,
            "On Wayland, Redpen can't type into other apps. The text is on your clipboard: press Ctrl+V."
        );
        assert_eq!(
            LINUX_PASSWORD_NOTE,
            "On Linux, Redpen can't always detect password fields. Keep your password manager in the blocklist."
        );
        assert_eq!(
            PORTAL_UNAVAILABLE,
            "This desktop doesn't offer global shortcuts to apps, so the check shortcut is off."
        );
    }

    #[test]
    fn the_process_name_is_comm_trimmed_and_lower_case() {
        assert_eq!(process_name("keepassxc\n"), "keepassxc");
        assert_eq!(process_name("  KeePassXC \r\n"), "keepassxc");
        assert_eq!(process_name(""), "");
    }

    #[test]
    fn facts_become_the_window_in_front() {
        let fg = foreground_from_facts(&facts());
        assert_eq!(
            fg,
            Foreground {
                window: WindowRef {
                    id: 0x0460_0007,
                    pid: 4242
                },
                process: "gedit".into(),
                is_password: false,
                secure_input: false,
                elevated: false,
                caret: None,
                cursor: Point { x: 640, y: 480 },
            }
        );
        assert_eq!(check_allowed(&fg, &linux_blocklist()), Ok(()));
    }

    #[test]
    fn a_window_without_a_process_has_pid_zero_and_no_name() {
        let fg = foreground_from_facts(&LinuxFacts {
            pid: None,
            comm: None,
            ..facts()
        });
        assert_eq!(fg.window.pid, 0);
        assert_eq!(fg.process, "");
        assert_eq!(check_allowed(&fg, &linux_blocklist()), Ok(()));
    }

    #[test]
    fn a_blocklisted_process_is_refused() {
        for name in DEFAULT_BLOCKLIST_LINUX {
            let fg = foreground_from_facts(&LinuxFacts {
                comm: Some(format!("{name}\n")),
                ..facts()
            });
            assert_eq!(
                check_allowed(&fg, &linux_blocklist()),
                Err(CaptureError::Blocklisted { app: name.into() }),
                "{name}"
            );
        }
    }

    #[test]
    fn only_the_password_role_is_a_password_field() {
        for (accessibility, expected) in [
            (Accessibility::Role("password text".into()), true),
            (Accessibility::Role(" Password Text ".into()), true),
            (Accessibility::Role("text".into()), false),
            (Accessibility::Role("entry".into()), false),
            (Accessibility::Role(String::new()), false),
            (Accessibility::NoFocus, false),
            (Accessibility::Unreachable, false),
        ] {
            let fg = foreground_from_facts(&LinuxFacts {
                accessibility: accessibility.clone(),
                ..facts()
            });
            assert_eq!(fg.is_password, expected, "{accessibility:?}");
            if expected {
                assert_eq!(
                    check_allowed(&fg, &linux_blocklist()),
                    Err(CaptureError::PasswordField)
                );
            }
        }
    }

    #[test]
    fn portal_triggers_are_written_as_the_portal_expects() {
        for (hotkey, trigger) in [
            ("Ctrl+Alt+R", "CTRL+ALT+r"),
            ("ctrl+alt+r", "CTRL+ALT+r"),
            ("Alt+Ctrl+R", "CTRL+ALT+r"),
            ("Ctrl+Shift+7", "CTRL+SHIFT+7"),
            ("Win+F5", "LOGO+F5"),
            ("Super+Shift+f12", "SHIFT+LOGO+F12"),
            ("Ctrl+Alt+Shift+Win+Q", "CTRL+ALT+SHIFT+LOGO+q"),
            (" Control + Meta + Z ", "CTRL+LOGO+z"),
        ] {
            assert_eq!(portal_trigger(hotkey).as_deref(), Some(trigger), "{hotkey}");
        }
    }

    #[test]
    fn other_keys_have_no_portal_trigger() {
        for hotkey in [
            "",
            "Ctrl+",
            "Ctrl+Alt+Space",
            "Ctrl+F13",
            "Ctrl+F0",
            "Ctrl+F01",
            "Ctrl+Ctrl+R",
            "Hyper+R",
            "Ctrl+Alt+RR",
            "Ctrl+Alt+é",
        ] {
            assert_eq!(portal_trigger(hotkey), None, "{hotkey:?}");
        }
    }
}
