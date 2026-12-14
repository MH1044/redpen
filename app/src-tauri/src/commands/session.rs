//! Session commands (docs/ARCHITECTURE.md §5): `session_get`, `apply_fix`, `rewrite` (with the
//! style preset the popup chose, or the default style of Settings), `accept`,
//! `copy_result`, `undo_last_replace` and `close_session`, each a thin wrapper over
//! [`redpen_core::flow::Sessions`], and what the check shortcut does ([`on_check_shortcut`]):
//! capture, Harper, then `popup://open`.
//!
//! Two errors carry what the popup needs to offer its way out, so the web view never asks for
//! it separately: `NeedsConsent` carries the consent view's strings (`consent`), and
//! `NeedsCredit` the claim state (`claim_state`) besides the 402's own fields (the plan offer of
//! module 11, or the one link). Neither carries a key.
//!
//! A rewrite's result reaches the popup with the use line and without what publik API charged:
//! no amount of money derived from publik appears in any window (module 11, Scope 10). The
//! charge still goes into `usage_daily`.

use std::sync::atomic::Ordering;

use redpen_core::flow::{Delivered, RewriteResult, Session, SessionError, Sessions, UndoOutcome};
use redpen_core::platform::WAYLAND_ON_CLIPBOARD;
use redpen_core::provider::{ClaimState, ProviderKind, ProviderResolver};
use redpen_core::rewrite::{Action, Style};
use redpen_core::store::Settings;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime, State};

use super::CommandError;
use crate::AppState;
use crate::publik::consent_info;
use crate::windows;

/// What `rewrite` returns: the result, and on publik API the use line after the call. The
/// charge is left out (`charge_micros` is always null here).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RewriteView {
    #[serde(flatten)]
    pub result: RewriteResult,
    pub use_line: Option<String>,
}

impl RewriteView {
    /// The view of `result` with `use_line`, without the charge.
    pub fn new(mut result: RewriteResult, use_line: Option<String>) -> Self {
        result.charge_micros = None;
        Self { result, use_line }
    }
}

/// What `accept` returns: what was done with the text, and on a desktop where Redpen cannot
/// type (Wayland) the sentence that says the text is on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AcceptView {
    pub delivered: Delivered,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<&'static str>,
}

impl From<Delivered> for AcceptView {
    fn from(delivered: Delivered) -> Self {
        Self {
            delivered,
            message: (delivered == Delivered::OnClipboard).then_some(WAYLAND_ON_CLIPBOARD),
        }
    }
}

/// The message of a press of the shortcut on a system where Redpen cannot read a selection:
/// one with no capture (Windows and Linux have theirs).
pub const CAPTURE_UNAVAILABLE: &str =
    "Redpen can't read a selection on this system yet. Checking selections works on Windows.";

/// A session error as the popup receives it: `{kind, message, ...}`, plus the consent view's
/// strings for `NeedsConsent` and the claim state for `NeedsCredit`.
pub fn session_error(e: &SessionError, claim_state: ClaimState) -> CommandError {
    let mut value = e.to_json();
    match e.kind() {
        "NeedsConsent" => {
            value["consent"] = serde_json::to_value(consent_info()).expect("consent serialises");
        }
        "NeedsCredit" => {
            value["claim_state"] = json!(claim_state);
        }
        _ => {}
    }
    CommandError(value)
}

fn error(state: &AppState, e: &SessionError) -> CommandError {
    session_error(e, state.resolver.tier_context().claim_state)
}

#[tauri::command(rename_all = "snake_case")]
pub fn session_get(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Session, CommandError> {
    state
        .sessions
        .get(&session_id)
        .map_err(|e| error(&state, &e))
}

#[tauri::command(rename_all = "snake_case")]
pub fn apply_fix(
    state: State<'_, AppState>,
    session_id: String,
    finding_id: String,
    suggestion_index: usize,
) -> Result<Session, CommandError> {
    let settings = state.settings.get();
    state
        .sessions
        .apply_fix(&session_id, &finding_id, suggestion_index, &settings)
        .map_err(|e| error(&state, &e))
}

/// One of the six actions on the session's text. `variant` counts presses of Another version
/// (0 when absent); `style` is the preset the popup's selector chose, and the default style of
/// Settings → General when absent.
#[tauri::command(rename_all = "snake_case")]
pub async fn rewrite(
    state: State<'_, AppState>,
    session_id: String,
    action: Action,
    instruction: Option<String>,
    style: Option<Style>,
    variant: Option<u32>,
) -> Result<RewriteView, CommandError> {
    let settings = state.settings.get();
    let result = state
        .sessions
        .rewrite_with_style(
            &session_id,
            action,
            instruction,
            variant.unwrap_or(0),
            style.unwrap_or(settings.rewrite.default_style),
            &settings,
        )
        .await
        .map_err(|e| error(&state, &e))?;
    let use_line = (result.provider == ProviderKind::Publik)
        .then(|| state.publik.status().current())
        .flatten()
        .and_then(|s| s.use_line());
    Ok(RewriteView::new(result, use_line))
}

/// Accept: the popup steps aside, the text is typed into the window the selection came from,
/// and the session closes. When Accept stops, the popup comes back with the message. Where
/// Redpen cannot type (Wayland) the text goes on the clipboard instead: the popup stays, with
/// the session open, and says so.
#[tauri::command(rename_all = "snake_case")]
pub async fn accept(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    result_id: Option<String>,
) -> Result<AcceptView, CommandError> {
    let settings = state.settings.get();
    if state.sessions.can_type() {
        windows::hide_popup(&app);
    }
    match state
        .sessions
        .accept(&session_id, result_id.as_deref(), &settings)
        .await
    {
        Ok(Delivered::Typed) => {
            state.sessions.close(&session_id);
            Ok(Delivered::Typed.into())
        }
        Ok(Delivered::OnClipboard) => {
            windows::reshow_popup(&app);
            Ok(Delivered::OnClipboard.into())
        }
        Err(e) => {
            windows::reshow_popup(&app);
            Err(error(&state, &e))
        }
    }
}

/// Copy: the result (or, without `result_id`, the session's text) on the clipboard.
#[tauri::command(rename_all = "snake_case")]
pub async fn copy_result(
    state: State<'_, AppState>,
    session_id: String,
    result_id: Option<String>,
) -> Result<(), CommandError> {
    state
        .sessions
        .copy_result(&session_id, result_id.as_deref())
        .await
        .map_err(|e| error(&state, &e))
}

/// Undo: the popup steps aside and the last Accept is taken back; the popup's session, if any,
/// closes with it. When the window could not take the text back and the original went on the
/// clipboard instead, the popup comes back to say so.
#[tauri::command]
pub async fn undo_last_replace(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<UndoOutcome, CommandError> {
    windows::hide_popup(&app);
    match state.sessions.undo().await {
        Ok(outcome) => {
            state.sessions.close_all();
            if outcome == UndoOutcome::OnClipboard {
                windows::reshow_popup(&app);
            }
            Ok(outcome)
        }
        Err(e) => {
            windows::reshow_popup(&app);
            Err(error(&state, &e))
        }
    }
}

/// Esc, or the popup closing: the text is dropped from memory and the popup hides.
#[tauri::command(rename_all = "snake_case")]
pub fn close_session(app: AppHandle, state: State<'_, AppState>, session_id: String) {
    state.sessions.close(&session_id);
    windows::hide_popup(&app);
}

/// The `popup://open` payload: the session to show, or the reason the capture stopped, and
/// whether the last Accept can still be undone.
pub fn popup_open_payload(result: &Result<Session, Value>, can_undo: bool) -> Value {
    match result {
        Ok(s) => json!({"session_id": s.id, "can_undo": can_undo}),
        Err(e) => json!({"session_id": null, "error": e, "can_undo": can_undo}),
    }
}

/// The capture and the check, from a press of the shortcut. One popup at a time: the session
/// it showed before is closed first.
pub async fn capture_and_check(state: &AppState) -> Result<Session, Value> {
    let can_capture = cfg!(any(windows, target_os = "linux"));
    open_on_shortcut(&state.sessions, &state.settings.get(), can_capture).await
}

/// What a press of the shortcut opens, without Tauri: every open session is closed, then the
/// selection is captured and checked. Where Redpen cannot read a selection (`can_capture`
/// false: a system with no capture) nothing is read and the answer is `CaptureUnavailable`.
pub async fn open_on_shortcut(
    sessions: &Sessions,
    settings: &Settings,
    can_capture: bool,
) -> Result<Session, Value> {
    sessions.close_all();
    if !can_capture {
        return Err(json!({"kind": "CaptureUnavailable", "message": CAPTURE_UNAVAILABLE}));
    }
    sessions.open(settings).await.map_err(|e| e.to_json())
}

/// What a press of the check shortcut does: nothing while the popup has the focus (its own keys
/// are for it) or while the last press is still capturing; otherwise capture and check, then the
/// popup shows the session (below the caret, else at the mouse) or the reason it stopped.
pub fn on_check_shortcut<R: Runtime>(app: &AppHandle<R>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    if windows::popup_in_front(app) || state.capturing.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let result = capture_and_check(&state).await;
        state.capturing.store(false, Ordering::SeqCst);
        let anchor = result
            .as_ref()
            .ok()
            .and_then(|s| state.sessions.anchor(&s.id));
        windows::emit_popup(&app, popup_open_payload(&result, state.sessions.can_undo()));
        match anchor {
            Some((caret, cursor)) => windows::show_popup(&app, caret, Some(cursor)),
            None => windows::show_popup(&app, None, None),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use redpen_core::platform::CaptureError;
    use redpen_core::provider::AiError;

    #[test]
    fn needs_consent_carries_the_consent_strings() {
        let e = session_error(
            &SessionError::from(AiError::NeedsConsent),
            ClaimState::Anonymous,
        );
        assert_eq!(e.kind(), Some("NeedsConsent"));
        assert_eq!(e.0["consent"]["title"], "Choose how Redpen uses AI");
        assert_eq!(e.0["consent"]["data_path"], crate::publik::DATA_PATH);
        assert_eq!(e.0["consent"]["disclosure"], crate::publik::DISCLOSURE);
    }

    #[test]
    fn needs_credit_carries_the_claim_state_and_its_offer() {
        let e = session_error(
            &SessionError::from(AiError::needs_credit(
                "Your plan is used up.",
                Some("https://publikhq.com/claim/abc".into()),
            )),
            ClaimState::Claimed,
        );
        assert_eq!(e.0["claim_state"], "claimed");
        assert_eq!(e.0["top_up_url"], "https://publikhq.com/claim/abc");
        assert!(e.0.get("plan_embed_url").is_none());
        let plan = session_error(
            &SessionError::from(AiError::NeedsCredit {
                message: "m".into(),
                top_up_url: None,
                plan_embed_url: Some("https://publikhq.com/embed/plan/a".into()),
                embed_url: None,
                why: Some("w".into()),
                features: vec!["f".into()],
            }),
            ClaimState::Claimed,
        );
        assert_eq!(
            plan.0["plan_embed_url"],
            "https://publikhq.com/embed/plan/a"
        );
        assert_eq!(plan.0["why"], "w");
        assert_eq!(plan.0["features"], json!(["f"]));
        let other = session_error(&SessionError::from(AiError::Offline), ClaimState::Claimed);
        assert!(other.0.get("claim_state").is_none());
        assert!(other.0.get("consent").is_none());
    }

    #[test]
    fn the_popup_opens_with_a_session_or_the_refusal() {
        let refused: Result<Session, Value> = Err(CaptureError::PasswordField.to_json());
        assert_eq!(
            popup_open_payload(&refused, false),
            json!({"session_id": null, "can_undo": false, "error": {"kind": "PasswordField",
                   "message": "Redpen doesn't read or type into password fields."}})
        );
    }

    #[test]
    fn a_rewrite_view_is_the_result_and_the_use_line_without_the_charge() {
        let view = RewriteView::new(
            RewriteResult {
                result_id: "r1".into(),
                text: "Hi.".into(),
                diff: Vec::new(),
                warnings: Vec::new(),
                accept_default: true,
                unchanged: false,
                from_cache: false,
                provider: ProviderKind::Publik,
                style: Style::Business,
                provider_line: "publik-fast".into(),
                charge_micros: Some(210),
            },
            Some("82% of your plan left".into()),
        );
        let v = serde_json::to_value(&view).unwrap();
        assert_eq!(v["result_id"], "r1");
        assert_eq!(v["provider_line"], "publik-fast");
        assert_eq!(v["style"], "business");
        assert_eq!(v["charge_micros"], Value::Null);
        assert_eq!(v["use_line"], "82% of your plan left");
        assert!(v.get("balance_line").is_none());
    }

    #[test]
    fn accept_answers_what_was_done_with_the_text() {
        assert_eq!(
            serde_json::to_value(AcceptView::from(Delivered::Typed)).unwrap(),
            json!({"delivered": "typed"})
        );
        assert_eq!(
            serde_json::to_value(AcceptView::from(Delivered::OnClipboard)).unwrap(),
            json!({"delivered": "on_clipboard",
                   "message": "On Wayland, Redpen can't type into other apps. The text is on your clipboard: press Ctrl+V."})
        );
    }

    #[test]
    fn the_capture_unavailable_message_is_the_spec_sentence() {
        assert_eq!(
            CAPTURE_UNAVAILABLE,
            "Redpen can't read a selection on this system yet. Checking selections works on Windows."
        );
    }
}
