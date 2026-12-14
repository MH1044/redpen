//! The publik API commands (docs/ARCHITECTURE.md §5): `consent_info`, `publik_connect`,
//! `publik_disconnect` (Sign out of publik, module 11), `publik_refresh`, `provider_status`,
//! `open_account_link` and `set_providers`. Each wraps a [`PublikService`] method; none returns
//! a key, and none an amount of money (module 11).

use redpen_core::store::Settings;
use redpen_core::store::settings::{ChatChoice, RewriteQuality, SearchChoice};
use tauri::{AppHandle, State, WebviewWindow};

use super::CommandError;
use crate::AppState;
use crate::publik::{
    self, ConnectOutcome, ConsentInfo, LinkError, LinkKind, PlanTarget, ProviderStatus,
    ProvidersPatch, PublikService, PublikView,
};
use crate::windows;

/// The consent view's title, data-path sentence and disclosure.
#[tauri::command]
pub fn consent_info() -> ConsentInfo {
    publik::consent_info()
}

/// **Continue with publik API**: makes publik API the AI provider (setting up this computer only
/// when it has no credential), so the pending action runs.
#[tauri::command]
pub async fn publik_connect(state: State<'_, AppState>) -> Result<ConnectOutcome, CommandError> {
    Ok(state.publik.connect().await?)
}

/// **Sign out of publik**: revokes the key (best effort) and forgets it; in a build with the
/// sign-in gate, Redpen's windows close, the shortcut is let go of, the tray shows the
/// signed-out menu and the gate shows again (module 11, Scope 11).
#[tauri::command]
pub async fn publik_disconnect(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), CommandError> {
    state.publik.disconnect().await;
    if state.gated {
        crate::return_to_gate(&app);
    }
    Ok(())
}

/// Settings opening: `GET /wallet`, only while publik API is chosen and set up.
#[tauri::command]
pub async fn publik_refresh(state: State<'_, AppState>) -> Result<PublikView, CommandError> {
    Ok(PublikView::from(&state.publik.refresh().await?))
}

/// The chosen AI provider and the publik status.
#[tauri::command]
pub fn provider_status(state: State<'_, AppState>) -> ProviderStatus {
    state.publik.provider_status()
}

/// Opens the claim, add-credit or top-up link in the system browser, or, for `plan` (**Get a
/// plan**, module 11), the plan page in Redpen's sign-in window above the window that asked;
/// that call ends once the window has closed and `GET /wallet` was read again, so the window
/// that asked can offer Try again. The interface names the kind of link; it can never pass a
/// URL.
#[tauri::command]
pub async fn open_account_link(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    kind: LinkKind,
) -> Result<(), CommandError> {
    if kind == LinkKind::Plan {
        return Ok(open_plan(&app, &window, &state.publik).await?);
    }
    Ok(open_link(&state.publik, kind)?)
}

/// **Get a plan**: where [`PublikService::plan_target`] says; once a sign-in window it opened
/// has closed, `GET /wallet` again.
async fn open_plan(
    app: &AppHandle,
    window: &WebviewWindow,
    service: &PublikService,
) -> Result<(), LinkError> {
    let target = service.plan_target().await?;
    let closed = show_plan(
        target,
        &service.base_url(),
        &DesktopPlan {
            app,
            parent: window,
        },
    )?;
    if let Some(closed) = closed {
        let _ = tauri::async_runtime::spawn_blocking(move || closed.recv()).await;
        if let Err(e) = service.read_wallet().await {
            tracing::info!(error = e.kind(), "the wallet after the plan page failed");
        }
    }
    Ok(())
}

/// Where **Get a plan** shows its page: the system browser, or Redpen's sign-in window above the
/// window that asked. The shell's is the desktop ([`DesktopPlan`]); tests stand in for it.
pub trait PlanOpener {
    /// Hands `url` to the system browser.
    fn browser(&self, url: &str) -> std::io::Result<()>;
    /// Shows `url` in the sign-in window, which may visit what `base_url` allows
    /// ([`windows::open_sign_in`]); `on_closed` runs once it has gone. `Ok(false)` when it was
    /// open already: it is brought forward and `on_closed` is dropped.
    fn sign_in_window(
        &self,
        url: &str,
        base_url: &str,
        on_closed: Box<dyn FnOnce() + Send>,
    ) -> Result<bool, String>;
}

/// **Get a plan** up to its page being on screen, at `target`: `Some` of what hears the sign-in
/// window go when a new one was made (the caller then reads `GET /wallet` again), `None` when
/// there is nothing to wait for (the browser, or a window open already). A browser that cannot
/// be started is `CouldNotOpen`; a sign-in window that cannot be made is `CouldNotOpenWindow`,
/// the gate's sentence for that window, since the plan page never goes to the browser.
pub fn show_plan(
    target: PlanTarget,
    base_url: &str,
    opener: &dyn PlanOpener,
) -> Result<Option<std::sync::mpsc::Receiver<()>>, LinkError> {
    match target {
        PlanTarget::Browser(url) => opener.browser(&url).map(|()| None).map_err(|_| {
            tracing::warn!("the system browser could not be started");
            LinkError::CouldNotOpen
        }),
        PlanTarget::Window(url) => {
            let (closed, wait) = std::sync::mpsc::channel::<()>();
            let on_closed = Box::new(move || {
                let _ = closed.send(());
            });
            let opened = opener
                .sign_in_window(&url, base_url, on_closed)
                .map_err(|_| {
                    tracing::warn!("the plan window could not be opened");
                    LinkError::CouldNotOpenWindow
                })?;
            Ok(opened.then_some(wait))
        }
    }
}

/// The desktop for **Get a plan**: the system browser, and the sign-in window as a child of the
/// window that asked.
struct DesktopPlan<'a> {
    app: &'a AppHandle,
    parent: &'a WebviewWindow,
}

impl PlanOpener for DesktopPlan<'_> {
    fn browser(&self, url: &str) -> std::io::Result<()> {
        browser::open(url)
    }

    fn sign_in_window(
        &self,
        url: &str,
        base_url: &str,
        on_closed: Box<dyn FnOnce() + Send>,
    ) -> Result<bool, String> {
        windows::open_sign_in(self.app, url, base_url, Some(self.parent), on_closed)
    }
}

/// Settings → Providers: the AI provider, Rewrite quality and Web search.
#[tauri::command(rename_all = "snake_case")]
pub fn set_providers(
    state: State<'_, AppState>,
    chat: Option<ChatChoice>,
    rewrite_quality: Option<RewriteQuality>,
    search: Option<SearchChoice>,
) -> Result<Settings, CommandError> {
    let patch = ProvidersPatch {
        chat,
        rewrite_quality,
        search,
    };
    state
        .publik
        .set_providers(patch)
        .map_err(|e| CommandError::invalid(e.to_string()))
}

/// The link of `kind`, handed to the system browser. A plan page never is: it shows only in
/// the sign-in window.
pub fn open_link(service: &PublikService, kind: LinkKind) -> Result<(), LinkError> {
    if kind == LinkKind::Plan {
        return Err(LinkError::NoLink);
    }
    let url = service.account_link(kind)?;
    browser::open(&url).map_err(|_| {
        tracing::warn!("the system browser could not be started");
        LinkError::CouldNotOpen
    })
}

/// The system browser. The URL is an `https` address without spaces or control characters
/// (`PublikService::account_link` checks it), handed over as one argument, never through a shell.
pub(crate) mod browser {
    #[cfg(windows)]
    pub fn open(url: &str) -> std::io::Result<()> {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::{HSTRING, PCWSTR, w};
        let file = HSTRING::from(url);
        // SAFETY: every pointer is a valid null-terminated wide string for the call's duration.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &file,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW reports success with a value above 32.
        if result.0 as usize > 32 {
            Ok(())
        } else {
            Err(std::io::Error::other("ShellExecuteW failed"))
        }
    }

    #[cfg(not(windows))]
    pub fn open(url: &str) -> std::io::Result<()> {
        let mut child = std::process::Command::new("xdg-open")
            .arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::publik::{PublikOptions, SharedSettings};
    use crate::status::StatusStore;
    use redpen_core::clock::FakeClock;
    use redpen_core::net::FakeTransport;
    use std::sync::{Arc, RwLock};

    #[test]
    fn no_pending_402_means_no_link_and_nothing_opens() {
        let dir = tempfile::tempdir().unwrap();
        let settings: SharedSettings = Arc::new(RwLock::new(Settings::default()));
        let fake = Arc::new(FakeTransport::scripted(Vec::new()));
        let service = PublikService::new(
            fake.clone(),
            PublikOptions {
                credential_path: dir.path().join("redpen.json"),
                app_token: None,
                base_url: "https://publikhq.com/api/v1".into(),
                app_version: "0.1.0".into(),
                new_install_id: || "id".into(),
                env: |_| None,
            },
            dir.path().join("config"),
            settings,
            Arc::new(StatusStore::new(dir.path(), Arc::new(FakeClock::at(0)))),
        );
        for kind in [
            LinkKind::TopUp,
            LinkKind::Claim,
            LinkKind::AddCredit,
            LinkKind::Plan,
        ] {
            assert_eq!(open_link(&service, kind), Err(LinkError::NoLink));
        }
        assert!(fake.requests_seen().is_empty());
    }

    #[test]
    fn a_link_kind_is_one_of_four_names_never_a_url() {
        for (name, kind) in [
            ("claim", LinkKind::Claim),
            ("add_credit", LinkKind::AddCredit),
            ("top_up", LinkKind::TopUp),
            ("plan", LinkKind::Plan),
        ] {
            assert_eq!(
                serde_json::from_value::<LinkKind>(serde_json::json!(name)).unwrap(),
                kind
            );
        }
        assert!(
            serde_json::from_value::<LinkKind>(serde_json::json!("https://evil.example/")).is_err()
        );
        assert!(serde_json::from_value::<ChatChoice>(serde_json::json!("publik")).is_ok());
    }
}
