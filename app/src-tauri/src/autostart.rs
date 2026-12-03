//! Start with the system (docs/modules/10-packaging-and-release.md): Settings → General →
//! "Start Redpen when I sign in", off until the user turns it on. The setting is
//! `ui.start_with_os`; the work is the autostart plugin's, called from Rust only, so the window
//! needs no permission for it: a per-user registry entry on Windows, a desktop entry in the
//! user's autostart folder on Linux.
//!
//! [`Autostart`] is the plugin as Redpen uses it, so tests pass a fake; [`apply`] makes the
//! system agree with the setting and does nothing when it already does.

use tauri::{AppHandle, Runtime};
use tauri_plugin_autostart::ManagerExt;

/// `settings_update` when the system refuses to change how Redpen starts.
pub const AUTOSTART_FAILED: &str =
    "Redpen could not change whether it starts when you sign in. Try again.";

/// What starts Redpen when the user signs in.
pub trait Autostart: Send + Sync {
    /// Starts Redpen at sign-in from now on.
    fn enable(&self) -> Result<(), String>;
    /// Stops starting Redpen at sign-in.
    fn disable(&self) -> Result<(), String>;
    /// Whether Redpen starts at sign-in now.
    fn is_enabled(&self) -> bool;
}

/// Makes the system agree with the setting: one call of `enable` when `on` and Redpen does not
/// start at sign-in yet, one call of `disable` when it does and should not, and nothing when
/// the state is already as asked.
pub fn apply(a: &dyn Autostart, on: bool) -> Result<(), String> {
    match (on, a.is_enabled()) {
        (true, false) => a.enable(),
        (false, true) => a.disable(),
        _ => Ok(()),
    }
}

/// The autostart plugin of the running app.
pub struct PluginAutostart<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> PluginAutostart<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self { app }
    }
}

impl<R: Runtime> Autostart for PluginAutostart<R> {
    fn enable(&self) -> Result<(), String> {
        // The error's text may hold a path, so only the fact is kept.
        self.app
            .autolaunch()
            .enable()
            .map_err(|_| "enable".to_string())
    }

    fn disable(&self) -> Result<(), String> {
        self.app
            .autolaunch()
            .disable()
            .map_err(|_| "disable".to_string())
    }

    fn is_enabled(&self) -> bool {
        self.app.autolaunch().is_enabled().unwrap_or(false)
    }
}

/// A fake for tests: it remembers the state and counts the calls.
#[derive(Debug, Default)]
pub struct FakeAutostart {
    enabled: std::sync::atomic::AtomicBool,
    enables: std::sync::atomic::AtomicUsize,
    disables: std::sync::atomic::AtomicUsize,
    refuse: std::sync::atomic::AtomicBool,
}

impl FakeAutostart {
    pub fn new() -> Self {
        Self::default()
    }

    /// A fake on which Redpen already starts at sign-in.
    pub fn enabled() -> Self {
        let fake = Self::default();
        fake.enabled
            .store(true, std::sync::atomic::Ordering::SeqCst);
        fake
    }

    /// From now on `enable` and `disable` fail (or work again).
    pub fn refuse(&self, refuse: bool) {
        self.refuse
            .store(refuse, std::sync::atomic::Ordering::SeqCst);
    }

    /// How many times `enable` was called.
    pub fn enables(&self) -> usize {
        self.enables.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// How many times `disable` was called.
    pub fn disables(&self) -> usize {
        self.disables.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn change(&self, to: bool) -> Result<(), String> {
        if self.refuse.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("refused".into());
        }
        self.enabled.store(to, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
}

impl Autostart for FakeAutostart {
    fn enable(&self) -> Result<(), String> {
        self.enables
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.change(true)
    }

    fn disable(&self) -> Result<(), String> {
        self.disables
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.change(false)
    }

    fn is_enabled(&self) -> bool {
        self.enabled.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_toggle_calls_enable_and_disable_once_each() {
        let fake = FakeAutostart::new();
        assert!(!fake.is_enabled());
        apply(&fake, true).unwrap();
        assert!(fake.is_enabled());
        assert_eq!((fake.enables(), fake.disables()), (1, 0));
        apply(&fake, false).unwrap();
        assert!(!fake.is_enabled());
        assert_eq!((fake.enables(), fake.disables()), (1, 1));
    }

    #[test]
    fn nothing_is_called_when_the_state_is_already_as_asked() {
        let off = FakeAutostart::new();
        apply(&off, false).unwrap();
        assert_eq!((off.enables(), off.disables()), (0, 0));
        let on = FakeAutostart::enabled();
        apply(&on, true).unwrap();
        apply(&on, true).unwrap();
        assert_eq!((on.enables(), on.disables()), (0, 0));
    }

    #[test]
    fn a_refusal_is_passed_on_and_changes_nothing() {
        let fake = FakeAutostart::new();
        fake.refuse(true);
        assert!(apply(&fake, true).is_err());
        assert!(!fake.is_enabled());
        assert_eq!(fake.enables(), 1);
    }
}
