//! The gate window's commands (docs/modules/11-publik-sign-in-and-usage.md, Interfaces):
//! `gate_view`, `gate_sign_in`, `gate_retry` and `quit_app`. The screen changes reach the window
//! as `gate://view` events too. None of them takes an address: the sign-in address is the one
//! publik sent, checked by the shell.

use tauri::{AppHandle, State};

use crate::AppState;
use crate::gate::GateView;

/// The gate's screen now.
#[tauri::command]
pub fn gate_view(state: State<'_, AppState>) -> GateView {
    state.gate.view()
}

/// **Sign in with publik**: publik's sign-in page in Redpen's sign-in window. Async because it
/// makes a window: on Windows, a window made in a synchronous command never loads its page
/// (WebView2 waits for the main thread the command holds), so it stays blank.
#[tauri::command]
pub async fn gate_sign_in(app: AppHandle) {
    crate::open_gate_sign_in(&app);
}

/// **Retry**: the gate again from step 1.
#[tauri::command]
pub fn gate_retry(app: AppHandle) {
    crate::spawn_gate(&app);
}

/// **Quit Redpen**.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}
