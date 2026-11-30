//! Redpen's platform code: the `Capture` implementations that read a selection from the app in
//! front and type a result back (docs/ARCHITECTURE.md §3). The trait, its refusals and its fake
//! are in `redpen_core::platform`.
//!
//! Windows ([`windows`], module 05) goes through the clipboard with UI Automation and token
//! checks first (ADR-0003). Linux ([`linux`], module 07) does the same on X11 with XTest and
//! AT-SPI, and on Wayland works on what the user copied, without sending a key. There is no
//! macOS build (ADR-0008).
//!
//! [`SystemEnv`] is the process environment behind `redpen_core::platform::Env`, so the core
//! can tell the platforms apart without reading the environment itself.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod windows;

#[cfg(windows)]
pub use crate::windows::WindowsCapture;

use redpen_core::platform::Env;

/// The environment of this process. A variable set to nothing counts as not set, and so does
/// one whose value is not Unicode.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemEnv;

impl Env for SystemEnv {
    fn var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|value| !value.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redpen_core::platform::{Platform, detect_platform};

    #[test]
    fn a_variable_that_is_not_set_is_none() {
        assert_eq!(SystemEnv.var("REDPEN_TEST_A_VARIABLE_NOBODY_SETS"), None);
    }

    #[test]
    fn a_variable_every_system_sets_is_read() {
        // PATH is set wherever the tests run, on Windows and on Linux.
        assert!(SystemEnv.var("PATH").is_some_and(|v| !v.is_empty()));
    }

    #[test]
    fn this_build_s_platform_is_one_of_its_operating_system() {
        let p = detect_platform(&SystemEnv);
        if cfg!(windows) {
            assert_eq!(p, Platform::Windows);
        } else {
            assert_ne!(p, Platform::Windows);
        }
    }
}
