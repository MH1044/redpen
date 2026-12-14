//! publik API's errors and the one message and way out each gets (docs/PUBLIK-CONTRACT.md §8,
//! docs/PUBLIK-INTEGRATION.md §9, docs/modules/03-publik.md, Interfaces).
//!
//! publik API answers an error with a JSON body, `{"error": {"message", "code", ...}}`, and a
//! 402 adds `error.top_up_url` and, optionally, `error.plan_embed_url`, `error.embed_url`,
//! `error.why` and `error.features` (docs/modules/11-publik-sign-in-and-usage.md, Scope 9): the
//! plan page **Get a plan** shows inside Redpen, and the app's reason for credit. Only `https`
//! addresses are kept. The messages publik writes
//! are shown as they are (trimmed, at most 500 characters, control characters dropped); when a
//! body has none, the fixed texts below stand in. [`map_publik_error`] is the one mapping, used
//! by [`super::AiClient`] for chat and by the app's `publik.rs` for `/wallet` and web search.

use serde_json::Value;

use super::errors::AiError;
use crate::net::url_host;

/// The message of [`AiError::NeedsConsent`]: the consent view's title, shown instead.
pub const NEEDS_CONSENT: &str = "Choose how Redpen uses AI.";
/// 401, or 403 `install_revoked`.
pub const DISCONNECTED: &str = "publik API disconnected this computer.";
/// 503.
pub const PUBLIK_BUSY: &str = "publik API is busy; try again in a moment";
/// A build without a `pat_` app token.
pub const NO_APP_TOKEN: &str = "This build has no publik API app token. Use your own key for now.";
/// `POST /installs` got no answer at all.
pub const UNREACHABLE: &str = "publik API is unreachable right now. Use your own key for now.";
/// The way out the interface puts after a 402's message and link.
pub const NEEDS_CREDIT_WAY_OUT: &str = "or use your own key or a local model in Settings";
/// A 402 whose body carries no message.
pub const NEEDS_CREDIT_FALLBACK: &str = "Your publik balance does not cover this request.";
/// A 429 whose body carries no message.
pub const RATE_LIMITED_FALLBACK: &str =
    "publik API says this computer is sending too many requests. Wait a moment and try again.";
/// A 429 on `POST /installs` whose body carries no message.
pub const PROVISION_BUSY_FALLBACK: &str =
    "publik API is busy setting up computers right now. Use your own key for now.";
/// Any other error whose body carries no message: "publik API 500: The request failed."
pub const HTTP_FALLBACK: &str = "The request failed.";

/// The error code publik sends when this computer's install was revoked.
pub const INSTALL_REVOKED: &str = "install_revoked";

/// The longest message from publik that is shown.
const MAX_MESSAGE_CHARS: usize = 500;
/// The most features of a 402's `error.features` that are kept.
const MAX_FEATURES: usize = 20;

/// "publik API could not set up this computer (500). Use your own key for now."
pub fn provision_failed_message(code: u16) -> String {
    format!("publik API could not set up this computer ({code}). Use your own key for now.")
}

/// What an error body says, each part only when present.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublikErrorBody {
    /// `error.message`, cleaned for display.
    pub message: Option<String>,
    /// `error.code` (or `error.type`), such as `install_revoked` or `invalid_api_key`.
    pub code: Option<String>,
    /// `error.top_up_url`, only when it is an `https` address with a host.
    pub top_up_url: Option<String>,
    /// `error.plan_embed_url` of a 402: the plan page shown inside Redpen, only `https`.
    pub plan_embed_url: Option<String>,
    /// `error.embed_url` of a 402: the sign-in page, used for a plan while there is no plan
    /// address; only `https`.
    pub embed_url: Option<String>,
    /// `error.why` of a 402: the app's reason for credit, cleaned for display.
    pub why: Option<String>,
    /// `error.features` of a 402: the features credit powers, each cleaned; empty without them.
    pub features: Vec<String>,
}

/// Reads an error body. Anything that is not the documented shape gives empty parts, never a
/// failure: the status code alone still decides the error.
pub fn parse_error_body(body: &[u8]) -> PublikErrorBody {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return PublikErrorBody::default();
    };
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    match value.get("error") {
        Some(Value::Object(error)) => {
            let link = |name: &str| {
                text(error.get(name))
                    .filter(|u| is_https_link(u))
                    .map(|u| u.trim().to_string())
            };
            PublikErrorBody {
                message: text(error.get("message")).and_then(|m| clean_message(&m)),
                code: text(error.get("code")).or_else(|| text(error.get("type"))),
                top_up_url: text(error.get("top_up_url")).filter(|u| is_https_link(u)),
                plan_embed_url: link("plan_embed_url"),
                embed_url: link("embed_url"),
                why: text(error.get("why")).and_then(|w| clean_message(&w)),
                features: error
                    .get("features")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .filter_map(clean_message)
                            .take(MAX_FEATURES)
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        }
        // The device-flow shape, `{"error": "code", "message": "..."}`.
        Some(Value::String(code)) => PublikErrorBody {
            message: text(value.get("message")).and_then(|m| clean_message(&m)),
            code: Some(code.clone()),
            ..PublikErrorBody::default()
        },
        _ => PublikErrorBody::default(),
    }
}

/// The one link of a 402: `error.top_up_url`, when it is an `https` address.
pub fn top_up_url_from_402(body: &[u8]) -> Option<String> {
    parse_error_body(body).top_up_url
}

/// The [`AiError`] for a publik API response that is not a 2xx (contract §8):
///
/// | Status | Error |
/// |---|---|
/// | 402 | `NeedsCredit {message, top_up_url, plan_embed_url, embed_url, why, features}` |
/// | 401, 403 `install_revoked` | `Disconnected` |
/// | 429 | `PublikRateLimited {message}` |
/// | 503 | `PublikBusy` |
/// | any other | `PublikHttp {code, message}` |
pub fn map_publik_error(status: u16, body: &[u8]) -> AiError {
    let parsed = parse_error_body(body);
    match status {
        402 => AiError::NeedsCredit {
            message: parsed
                .message
                .unwrap_or_else(|| NEEDS_CREDIT_FALLBACK.to_string()),
            top_up_url: parsed.top_up_url,
            plan_embed_url: parsed.plan_embed_url,
            embed_url: parsed.embed_url,
            why: parsed.why,
            features: parsed.features,
        },
        401 => AiError::Disconnected,
        403 if parsed.code.as_deref() == Some(INSTALL_REVOKED) => AiError::Disconnected,
        429 => AiError::PublikRateLimited {
            message: parsed
                .message
                .unwrap_or_else(|| RATE_LIMITED_FALLBACK.to_string()),
        },
        503 => AiError::PublikBusy,
        code => AiError::PublikHttp {
            code,
            message: parsed.message.unwrap_or_else(|| HTTP_FALLBACK.to_string()),
        },
    }
}

/// Whether `url` is an `https` address with a host: the only kind of link Redpen hands to the
/// system browser.
pub fn is_https_link(url: &str) -> bool {
    let url = url.trim();
    url.len() > "https://".len()
        && url[..8].eq_ignore_ascii_case("https://")
        && url_host(url).is_some()
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// A message as shown: each control character (a line break, an escape) becomes a space, then
/// trimmed, at most 500 characters; `None` when nothing is left.
fn clean_message(message: &str) -> Option<String> {
    let cleaned: String = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_MESSAGE_CHARS)
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body(v: Value) -> Vec<u8> {
        serde_json::to_vec(&v).unwrap()
    }

    #[test]
    fn a_402_gives_its_message_and_one_link() {
        for (message, url) in [
            (
                "Link this computer for $0.05 of free use.",
                "https://publikhq.com/claim/abc",
            ),
            (
                "Your publik balance is $0.00. Add a plan or pack.",
                "https://publikhq.com/wallet/add",
            ),
        ] {
            let b = body(
                json!({"error": {"type": "insufficient_balance", "message": message,
                                          "top_up_url": url}}),
            );
            assert_eq!(
                map_publik_error(402, &b),
                AiError::needs_credit(message, Some(url.into()))
            );
            assert_eq!(top_up_url_from_402(&b).as_deref(), Some(url));
        }
        assert_eq!(
            map_publik_error(402, b"not json"),
            AiError::needs_credit(NEEDS_CREDIT_FALLBACK, None)
        );
    }

    #[test]
    fn a_402_carries_the_plan_offer_when_publik_sends_one() {
        let b = body(json!({"error": {
            "message": "Your plan is used up.",
            "top_up_url": "https://publikhq.com/wallet",
            "plan_embed_url": "https://publikhq.com/embed/plan/ticket-a",
            "embed_url": "https://publikhq.com/embed/sign-in/ticket-b",
            "why": "  Redpen's rewrites\nrun on AI. ",
            "features": ["Fix grammar", "", 7, "Plagiarism check\u{1b}"]
        }}));
        assert_eq!(
            map_publik_error(402, &b),
            AiError::NeedsCredit {
                message: "Your plan is used up.".into(),
                top_up_url: Some("https://publikhq.com/wallet".into()),
                plan_embed_url: Some("https://publikhq.com/embed/plan/ticket-a".into()),
                embed_url: Some("https://publikhq.com/embed/sign-in/ticket-b".into()),
                why: Some("Redpen's rewrites run on AI.".into()),
                features: vec!["Fix grammar".into(), "Plagiarism check".into()],
            }
        );
        // Only https addresses are kept, and a body without the fields has none.
        let plain = body(json!({"error": {"message": "m",
            "plan_embed_url": "http://publikhq.com/embed/plan/x",
            "embed_url": "javascript:alert(1)"}}));
        let parsed = parse_error_body(&plain);
        assert_eq!((parsed.plan_embed_url, parsed.embed_url), (None, None));
        assert!(parsed.features.is_empty());
        assert_eq!(parsed.why, None);
    }

    #[test]
    fn a_link_must_be_https() {
        for bad in [
            "http://publikhq.com/claim",
            "javascript:alert(1)",
            "https://",
            "https://publikhq.com/a b",
            "file:///c/x",
        ] {
            let b = body(json!({"error": {"message": "m", "top_up_url": bad}}));
            assert_eq!(top_up_url_from_402(&b), None, "{bad}");
        }
        assert!(is_https_link("https://publikhq.com/wallet"));
        assert!(is_https_link("HTTPS://publikhq.com/wallet"));
    }

    #[test]
    fn disconnection_is_401_and_403_install_revoked() {
        for b in [
            json!({"error": {"code": "invalid_api_key", "message": "Invalid key"}}),
            json!({"error": {"code": "key_revoked", "message": "Revoked"}}),
            json!({}),
        ] {
            assert_eq!(map_publik_error(401, &body(b)), AiError::Disconnected);
        }
        let revoked = body(json!({"error": {"code": "install_revoked", "message": "Gone"}}));
        assert_eq!(map_publik_error(403, &revoked), AiError::Disconnected);
        let as_type = body(json!({"error": {"type": "install_revoked"}}));
        assert_eq!(map_publik_error(403, &as_type), AiError::Disconnected);
        let other = body(json!({"error": {"code": "forbidden", "message": "Not allowed."}}));
        assert_eq!(
            map_publik_error(403, &other),
            AiError::PublikHttp {
                code: 403,
                message: "Not allowed.".into()
            }
        );
    }

    #[test]
    fn rate_limits_busy_and_other_codes() {
        let slow = body(json!({"error": {"message": "Slow down."}}));
        assert_eq!(
            map_publik_error(429, &slow),
            AiError::PublikRateLimited {
                message: "Slow down.".into()
            }
        );
        assert_eq!(
            map_publik_error(429, b""),
            AiError::PublikRateLimited {
                message: RATE_LIMITED_FALLBACK.into()
            }
        );
        assert_eq!(map_publik_error(503, &slow), AiError::PublikBusy);
        let model = body(json!({"error": {"message": "The model returned an error."}}));
        assert_eq!(
            map_publik_error(500, &model).to_string(),
            "publik API 500: The model returned an error."
        );
        assert_eq!(
            map_publik_error(400, b"{}").to_string(),
            "publik API 400: The request failed."
        );
    }

    #[test]
    fn messages_are_cleaned_and_capped() {
        let long = "x".repeat(800);
        let b = body(json!({"error": {"message": format!("  a\u{1b}[31m{long}\n ")}}));
        let parsed = parse_error_body(&b);
        let message = parsed.message.unwrap();
        assert!(message.starts_with("a [31m"), "{message}");
        assert!(!message.contains('\u{1b}'));
        assert_eq!(message.chars().count(), 500);
        let blank = body(json!({"error": {"message": " \n "}}));
        assert_eq!(parse_error_body(&blank).message, None);
    }

    #[test]
    fn the_device_flow_shape_is_read_too() {
        let b = body(json!({"error": "install_revoked", "message": "This install was revoked."}));
        let parsed = parse_error_body(&b);
        assert_eq!(parsed.code.as_deref(), Some("install_revoked"));
        assert_eq!(parsed.message.as_deref(), Some("This install was revoked."));
        assert_eq!(map_publik_error(403, &b), AiError::Disconnected);
    }

    #[test]
    fn the_provision_message_names_the_code() {
        assert_eq!(
            provision_failed_message(500),
            "publik API could not set up this computer (500). Use your own key for now."
        );
    }
}
