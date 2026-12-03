//! The update check (docs/modules/10-packaging-and-release.md): one `GET` of the public
//! releases feed at start and every 24 hours, so the tray can say "Redpen 0.5.0 is available".
//! Nothing is downloaded and nothing is installed; the tray item opens the release page in the
//! browser.
//!
//! The request carries exactly two headers, `User-Agent: Redpen/<version>` and `Accept:
//! application/vnd.github+json`, no body and no query. It is not made in a development build,
//! nor while Settings → General → "Check for updates" is off. Every failure is silent: the
//! result is `None` and one log line holds the kind of failure, never an address or a body.

use std::time::Duration;

use redpen_core::clock::Sleeper;
use redpen_core::net::{HeaderValue, HttpRequest, HttpTransport, TransportError, url_host};
use semver::Version;

/// How long the app waits between two checks.
pub const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// How long one check waits for an answer.
const UPDATE_TIMEOUT: Duration = Duration::from_secs(15);

/// Where Redpen's source and releases live: the crate's `repository` field, so the owner is
/// written in one place.
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The version of this build.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The tray item's id.
pub const UPDATE_ID: &str = "update";

/// A newer release: its version, and the release page the tray item opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: Version,
    pub url: String,
}

/// The version of this build, parsed.
pub fn current_version() -> Version {
    Version::parse(CURRENT_VERSION).unwrap_or_else(|_| Version::new(0, 0, 0))
}

/// The address of the newest release of the repository at `repository`:
/// `https://github.com/<owner>/<name>` gives
/// `https://api.github.com/repos/<owner>/<name>/releases/latest`. A trailing `/` or `.git` is
/// left out; anything that is not such an address is `None`.
pub fn latest_release_url(repository: &str) -> Option<String> {
    let path = repository.trim().strip_prefix("https://github.com/")?;
    let path = path.strip_suffix('/').unwrap_or(path);
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let plain = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if !plain(owner) || !plain(name) {
        return None;
    }
    Some(format!(
        "https://api.github.com/repos/{owner}/{name}/releases/latest"
    ))
}

/// The tray item for a newer version: "Redpen 0.5.0 is available".
pub fn tray_label(v: &Version) -> String {
    format!("Redpen {v} is available")
}

/// The one request of a check, for a build of version `current`.
pub fn update_request(current: &Version) -> Option<HttpRequest> {
    let url = latest_release_url(REPOSITORY)?;
    Some(
        HttpRequest::get(url)
            .header(
                "User-Agent",
                HeaderValue::plain(format!("Redpen/{current}")),
            )
            .header("Accept", HeaderValue::plain("application/vnd.github+json"))
            .timeout(UPDATE_TIMEOUT),
    )
}

/// Whether `url` is a release page the tray may open: an `https` address on `github.com`,
/// without spaces or control characters.
fn is_release_page(url: &str) -> bool {
    url.starts_with("https://github.com/")
        && url_host(url).as_deref() == Some("github.com")
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// The newer release an answer names, or why there is none to offer: `Ok(None)` when the
/// newest release is not newer than `current` or is a pre-release, `Err(kind)` when the answer
/// is not the shape the feed gives.
fn newer_release(
    body: &serde_json::Value,
    current: &Version,
) -> Result<Option<UpdateInfo>, &'static str> {
    let tag = body
        .get("tag_name")
        .and_then(serde_json::Value::as_str)
        .ok_or("body")?;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).map_err(|_| "tag")?;
    if !version.pre.is_empty() || version.cmp_precedence(current).is_le() {
        return Ok(None);
    }
    let url = body
        .get("html_url")
        .and_then(serde_json::Value::as_str)
        .ok_or("body")?;
    if !is_release_page(url) {
        return Err("link");
    }
    Ok(Some(UpdateInfo {
        version,
        url: url.to_string(),
    }))
}

/// One update check. `None` without a request when `enabled` (the setting `ui.update_check`)
/// is off or this is a development build; otherwise one `GET`, and `Some` only when the newest
/// release is a full version greater than `current` with a release page on `github.com`. No
/// failure is shown: a connection that fails, another status or another body is `None`.
pub async fn check_for_update(
    t: &dyn HttpTransport,
    current: &Version,
    enabled: bool,
    dev_build: bool,
) -> Option<UpdateInfo> {
    if !enabled || dev_build {
        return None;
    }
    let request = update_request(current)?;
    let outcome = match t.send(request).await {
        Err(TransportError::Timeout) => Err("timeout"),
        Err(TransportError::Offline) => Err("offline"),
        Err(TransportError::Tls(_)) => Err("tls"),
        Err(TransportError::Unrecorded { .. }) => Err("unrecorded"),
        Ok(response) if response.status != 200 => Err("status"),
        Ok(response) => match response.json() {
            Some(body) => newer_release(&body, current),
            None => Err("body"),
        },
    };
    match outcome {
        Ok(found) => found,
        Err(kind) => {
            tracing::info!(kind, "update_check_failed");
            None
        }
    }
}

/// Checks at start and then every [`UPDATE_INTERVAL`], for as long as the app runs: `enabled`
/// is asked before each check, so the setting takes effect at the next one, and `on_update`
/// hears of each newer release found. A development build returns at once, having sent
/// nothing. Spawn it once after start-up.
pub async fn keep_checking(
    t: &dyn HttpTransport,
    sleeper: &dyn Sleeper,
    current: &Version,
    dev_build: bool,
    enabled: impl Fn() -> bool + Send + Sync,
    on_update: impl Fn(UpdateInfo) + Send + Sync,
) {
    if dev_build {
        return;
    }
    loop {
        if let Some(update) = check_for_update(t, current, enabled(), dev_build).await {
            on_update(update);
        }
        sleeper.sleep(UPDATE_INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redpen_core::net::{Body, FakeEntry, FakeTransport, Method};
    use serde_json::json;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    /// A feed whose newest release is `body`, for a build of version `current`.
    fn feed(current: &Version, status: u16, body: serde_json::Value) -> FakeTransport {
        let request = update_request(current).unwrap();
        FakeTransport::scripted(vec![FakeEntry::reply(&request, status, body)])
    }

    fn release(tag: &str) -> serde_json::Value {
        json!({"tag_name": tag,
               "html_url": format!("https://github.com/example/redpen/releases/tag/{tag}")})
    }

    #[test]
    fn the_feed_address_comes_from_the_repository() {
        assert_eq!(
            latest_release_url("https://github.com/example/redpen").as_deref(),
            Some("https://api.github.com/repos/example/redpen/releases/latest")
        );
        for same in [
            "https://github.com/example/redpen/",
            "https://github.com/example/redpen.git",
        ] {
            assert_eq!(
                latest_release_url(same),
                latest_release_url("https://github.com/example/redpen")
            );
        }
        for not_one in [
            "",
            "https://github.com/example",
            "https://github.com/example/redpen/issues",
            "https://example.com/example/redpen",
            "http://github.com/example/redpen",
            "https://github.com/exa mple/redpen",
            "https://github.com/example/redpen?tab=readme",
        ] {
            assert_eq!(latest_release_url(not_one), None, "{not_one}");
        }
        // This build's own feed.
        let own = latest_release_url(REPOSITORY).unwrap();
        assert!(own.starts_with("https://api.github.com/repos/"));
        assert!(own.ends_with("/redpen/releases/latest"));
    }

    #[test]
    fn the_tray_says_which_version_is_available() {
        assert_eq!(tray_label(&v("0.5.0")), "Redpen 0.5.0 is available");
        assert_eq!(tray_label(&v("1.12.3")), "Redpen 1.12.3 is available");
    }

    #[test]
    fn the_request_is_a_get_with_two_headers_and_nothing_else() {
        let request = update_request(&v("0.4.0")).unwrap();
        assert_eq!(request.method, Method::Get);
        assert_eq!(request.body, Body::Empty);
        assert!(!request.url.contains('?') && !request.url.contains('#'));
        let headers: Vec<(&str, &str)> = request
            .headers
            .iter()
            .map(|(n, v)| (n.as_str(), v.expose()))
            .collect();
        assert_eq!(
            headers,
            [
                ("User-Agent", "Redpen/0.4.0"),
                ("Accept", "application/vnd.github+json")
            ]
        );
        assert!(request.headers.iter().all(|(_, v)| !v.is_secret()));
    }

    #[tokio::test]
    async fn a_newer_release_is_offered_with_its_page() {
        let current = v("0.4.0");
        let t = feed(&current, 200, release("v0.5.0"));
        assert_eq!(
            check_for_update(&t, &current, true, false).await,
            Some(UpdateInfo {
                version: v("0.5.0"),
                url: "https://github.com/example/redpen/releases/tag/v0.5.0".into()
            })
        );
        assert_eq!(t.requests_seen().len(), 1);
        // A tag without the leading v reads the same.
        let t = feed(&current, 200, release("0.5.0"));
        let found = check_for_update(&t, &current, true, false).await.unwrap();
        assert_eq!(found.version, v("0.5.0"));
    }

    #[tokio::test]
    async fn the_same_an_older_or_a_pre_release_is_not_offered() {
        let current = v("0.4.0");
        for tag in [
            "v0.4.0",
            "v0.3.9",
            "v0.4.0-beta.1",
            "v0.5.0-rc.1",
            "v0.4.0+build.7",
        ] {
            let t = feed(&current, 200, release(tag));
            assert_eq!(
                check_for_update(&t, &current, true, false).await,
                None,
                "{tag}"
            );
            assert_eq!(t.requests_seen().len(), 1);
        }
    }

    #[tokio::test]
    async fn every_failure_is_silent() {
        let current = v("0.4.0");
        let page = "https://github.com/example/redpen/releases/tag/v0.5.0";
        for (status, body) in [
            (200, json!("not an object")),
            (200, json!({"html_url": page})),
            (200, json!({"tag_name": 5, "html_url": page})),
            (200, json!({"tag_name": "latest", "html_url": page})),
            (200, json!({"tag_name": "v0.5.0"})),
            // A release page anywhere but on github.com over https is never opened.
            (
                200,
                json!({"tag_name": "v0.5.0", "html_url": "https://evil.example/redpen"}),
            ),
            (
                200,
                json!({"tag_name": "v0.5.0", "html_url": "http://github.com/example/redpen"}),
            ),
            (
                200,
                json!({"tag_name": "v0.5.0", "html_url": "https://github.com.evil.example/x"}),
            ),
            (
                200,
                json!({"tag_name": "v0.5.0", "html_url": "https://github.com/a b"}),
            ),
            (404, json!({"message": "Not Found"})),
            (403, release("v0.5.0")),
            (500, release("v0.5.0")),
        ] {
            let t = feed(&current, status, body.clone());
            assert_eq!(
                check_for_update(&t, &current, true, false).await,
                None,
                "{status} {body}"
            );
        }
        // No connection, a timeout, and a feed the fake does not know.
        let request = update_request(&current).unwrap();
        for error in [TransportError::Offline, TransportError::Timeout] {
            let t = FakeTransport::scripted(vec![FakeEntry::failing(&request, error)]);
            assert_eq!(check_for_update(&t, &current, true, false).await, None);
        }
        let t = FakeTransport::scripted(Vec::new());
        assert_eq!(check_for_update(&t, &current, true, false).await, None);
    }

    #[tokio::test]
    async fn switched_off_or_in_development_nothing_is_sent() {
        let current = v("0.4.0");
        for (enabled, dev_build) in [(false, false), (true, true), (false, true)] {
            let t = feed(&current, 200, release("v0.5.0"));
            assert_eq!(
                check_for_update(&t, &current, enabled, dev_build).await,
                None
            );
            assert!(t.requests_seen().is_empty(), "{enabled} {dev_build}");
        }
    }

    /// Returns from the first `limit` sleeps at once, then never.
    struct CountingSleeper {
        count: AtomicUsize,
        limit: usize,
        asked: Mutex<Vec<Duration>>,
    }

    impl CountingSleeper {
        fn new(limit: usize) -> Self {
            Self {
                count: AtomicUsize::new(0),
                limit,
                asked: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait::async_trait]
    impl Sleeper for CountingSleeper {
        async fn sleep(&self, d: Duration) {
            self.asked.lock().unwrap().push(d);
            if self.count.fetch_add(1, Ordering::SeqCst) >= self.limit {
                std::future::pending::<()>().await;
            }
        }
    }

    #[tokio::test]
    async fn the_app_checks_at_start_and_then_once_a_day() {
        let current = v("0.4.0");
        let t = feed(&current, 200, release("v0.5.0"));
        let sleeper = CountingSleeper::new(2);
        let found = Mutex::new(Vec::new());
        let _ = tokio::time::timeout(
            Duration::from_millis(200),
            keep_checking(
                &t,
                &sleeper,
                &current,
                false,
                || true,
                |u| found.lock().unwrap().push(u.version),
            ),
        )
        .await;
        // At start, and after each of the two sleeps that ended.
        assert_eq!(t.requests_seen().len(), 3);
        assert_eq!(*found.lock().unwrap(), [v("0.5.0"), v("0.5.0"), v("0.5.0")]);
        assert_eq!(*sleeper.asked.lock().unwrap(), [UPDATE_INTERVAL; 3]);
        assert_eq!(UPDATE_INTERVAL, Duration::from_secs(86_400));
    }

    #[tokio::test]
    async fn the_setting_is_read_before_each_check() {
        let current = v("0.4.0");
        let t = feed(&current, 200, release("v0.5.0"));
        let sleeper = CountingSleeper::new(1);
        let on = AtomicBool::new(false);
        let rounds = AtomicUsize::new(0);
        let _ = tokio::time::timeout(
            Duration::from_millis(200),
            keep_checking(
                &t,
                &sleeper,
                &current,
                false,
                // Off at start, on a day later.
                || on.swap(true, Ordering::SeqCst),
                |_| {
                    rounds.fetch_add(1, Ordering::SeqCst);
                },
            ),
        )
        .await;
        assert_eq!(t.requests_seen().len(), 1);
        assert_eq!(rounds.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_development_build_never_checks() {
        let current = v("0.4.0");
        let t = feed(&current, 200, release("v0.5.0"));
        let sleeper = CountingSleeper::new(0);
        keep_checking(
            &t,
            &sleeper,
            &current,
            true,
            || true,
            |_| panic!("nothing is offered"),
        )
        .await;
        assert!(t.requests_seen().is_empty());
        assert!(sleeper.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn this_build_has_a_version() {
        assert_eq!(current_version().to_string(), CURRENT_VERSION);
    }
}
