//! Which desktop Redpen runs on, and what differs between them
//! (docs/modules/07-capture-linux.md): Windows, Linux with X11, or Linux with Wayland. The
//! environment is read through [`Env`], so the core never reads it itself (invariant 10); the
//! real one, `SystemEnv`, is in `redpen-os`.

use std::collections::BTreeMap;

use serde::Serialize;

use super::linux::{DEFAULT_BLOCKLIST_LINUX, LINUX_PASSWORD_NOTE};
use crate::store::settings::{DEFAULT_BLOCKLIST, Hotkeys};

/// The process environment, as far as Redpen asks about it.
pub trait Env: Send + Sync {
    /// The value of the variable `name`; `None` when it is not set.
    fn var(&self, name: &str) -> Option<String>;
}

/// An [`Env`] for tests: only the variables given to it are set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FakeEnv {
    vars: BTreeMap<String, String>,
}

impl FakeEnv {
    /// An environment with no variable set.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same environment with `name` set to `value`.
    pub fn with(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.vars.insert(name.into(), value.into());
        self
    }
}

impl Env for FakeEnv {
    fn var(&self, name: &str) -> Option<String> {
        self.vars.get(name).cloned()
    }
}

/// The desktop Redpen runs on. Serialised as `"windows"`, `"linux_x11"` or `"linux_wayland"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Platform {
    #[serde(rename = "windows")]
    Windows,
    #[serde(rename = "linux_x11")]
    LinuxX11,
    #[serde(rename = "linux_wayland")]
    LinuxWayland,
}

/// The platform for the operating system named `os` (as `std::env::consts::OS` names it) with
/// the environment `env`.
///
/// `"windows"` is [`Platform::Windows`]. Otherwise `XDG_SESSION_TYPE`, trimmed and in any case,
/// decides when it is `wayland` or `x11`; with any other value or none, a non-empty
/// `WAYLAND_DISPLAY` gives [`Platform::LinuxWayland`]; everything else is [`Platform::LinuxX11`].
/// So `XDG_SESSION_TYPE=x11` wins over a `WAYLAND_DISPLAY` that is also set.
pub fn platform_for(os: &str, env: &dyn Env) -> Platform {
    if os == "windows" {
        return Platform::Windows;
    }
    let session = env
        .var("XDG_SESSION_TYPE")
        .map(|v| v.trim().to_lowercase())
        .unwrap_or_default();
    match session.as_str() {
        "wayland" => Platform::LinuxWayland,
        "x11" => Platform::LinuxX11,
        _ => {
            let wayland_display = env
                .var("WAYLAND_DISPLAY")
                .is_some_and(|v| !v.trim().is_empty());
            if wayland_display {
                Platform::LinuxWayland
            } else {
                Platform::LinuxX11
            }
        }
    }
}

/// The platform of this build's operating system with the environment `env`.
pub fn detect_platform(env: &dyn Env) -> Platform {
    platform_for(std::env::consts::OS, env)
}

/// The default hotkeys: Ctrl+Alt+R checks, on every platform.
pub fn default_hotkeys(p: Platform) -> Hotkeys {
    match p {
        Platform::Windows | Platform::LinuxX11 | Platform::LinuxWayland => Hotkeys::default(),
    }
}

/// The processes capture refuses by default (password managers), as each platform names them:
/// executable names on Windows, the contents of `/proc/<pid>/comm` on Linux.
pub fn default_blocklist(p: Platform) -> Vec<String> {
    let names: &[&str] = match p {
        Platform::Windows => &DEFAULT_BLOCKLIST,
        Platform::LinuxX11 | Platform::LinuxWayland => &DEFAULT_BLOCKLIST_LINUX,
    };
    names.iter().map(|s| s.to_string()).collect()
}

/// What Settings → Privacy says above the blocklist: [`LINUX_PASSWORD_NOTE`] on Linux X11 while
/// the accessibility bus cannot be reached, so password fields cannot be told apart; nothing
/// anywhere else.
pub fn privacy_note(p: Platform, accessibility_reachable: bool) -> Option<&'static str> {
    (p == Platform::LinuxX11 && !accessibility_reachable).then_some(LINUX_PASSWORD_NOTE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_ignores_the_environment() {
        let env = FakeEnv::new()
            .with("XDG_SESSION_TYPE", "wayland")
            .with("WAYLAND_DISPLAY", "wayland-0");
        assert_eq!(platform_for("windows", &env), Platform::Windows);
    }

    #[test]
    fn the_session_type_decides_first() {
        for (value, expected) in [
            ("wayland", Platform::LinuxWayland),
            (" Wayland\n", Platform::LinuxWayland),
            ("x11", Platform::LinuxX11),
            ("X11", Platform::LinuxX11),
        ] {
            let env = FakeEnv::new().with("XDG_SESSION_TYPE", value);
            assert_eq!(platform_for("linux", &env), expected, "{value:?}");
        }
        // x11 wins over a Wayland display that is also set.
        let both = FakeEnv::new()
            .with("XDG_SESSION_TYPE", "x11")
            .with("WAYLAND_DISPLAY", "wayland-0");
        assert_eq!(platform_for("linux", &both), Platform::LinuxX11);
    }

    #[test]
    fn a_wayland_display_decides_when_the_session_type_does_not() {
        let display = FakeEnv::new().with("WAYLAND_DISPLAY", "wayland-0");
        assert_eq!(platform_for("linux", &display), Platform::LinuxWayland);
        let tty = FakeEnv::new()
            .with("XDG_SESSION_TYPE", "tty")
            .with("WAYLAND_DISPLAY", "wayland-1");
        assert_eq!(platform_for("linux", &tty), Platform::LinuxWayland);
        let empty = FakeEnv::new().with("WAYLAND_DISPLAY", "");
        assert_eq!(platform_for("linux", &empty), Platform::LinuxX11);
        assert_eq!(platform_for("linux", &FakeEnv::new()), Platform::LinuxX11);
    }

    #[test]
    fn detect_uses_this_build_s_operating_system() {
        let env = FakeEnv::new().with("WAYLAND_DISPLAY", "wayland-0");
        let expected = if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::LinuxWayland
        };
        assert_eq!(detect_platform(&env), expected);
    }

    #[test]
    fn the_check_shortcut_is_the_same_everywhere() {
        for p in [
            Platform::Windows,
            Platform::LinuxX11,
            Platform::LinuxWayland,
        ] {
            assert_eq!(default_hotkeys(p).check, "Ctrl+Alt+R");
        }
    }

    #[test]
    fn each_platform_has_its_blocklist() {
        assert_eq!(
            default_blocklist(Platform::Windows),
            DEFAULT_BLOCKLIST.map(String::from).to_vec()
        );
        let linux = vec!["1password", "bitwarden", "keepassxc", "seahorse"];
        assert_eq!(default_blocklist(Platform::LinuxX11), linux);
        assert_eq!(default_blocklist(Platform::LinuxWayland), linux);
    }

    #[test]
    fn the_password_note_is_for_x11_without_the_accessibility_bus() {
        assert_eq!(
            privacy_note(Platform::LinuxX11, false),
            Some(
                "On Linux, Redpen can't always detect password fields. Keep your password manager in the blocklist."
            )
        );
        assert_eq!(privacy_note(Platform::LinuxX11, true), None);
        assert_eq!(privacy_note(Platform::LinuxWayland, false), None);
        assert_eq!(privacy_note(Platform::Windows, false), None);
    }

    #[test]
    fn platforms_serialise_in_snake_case() {
        assert_eq!(
            serde_json::to_value([
                Platform::Windows,
                Platform::LinuxX11,
                Platform::LinuxWayland
            ])
            .unwrap(),
            serde_json::json!(["windows", "linux_x11", "linux_wayland"])
        );
    }
}
