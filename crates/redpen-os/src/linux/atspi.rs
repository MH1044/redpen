//! Password fields on Linux (docs/modules/07-capture-linux.md): the role of the focused element
//! of the app in front, asked on the accessibility bus (AT-SPI). A password field has the role
//! `password text`; `redpen_core::platform::foreground_from_facts` turns that into the refusal.
//!
//! The answer has to come quickly, because it is asked before every capture and every Accept:
//! [`focused_role`] gives up after [`ROLE_LIMIT`]. It first asks the app itself for its focused
//! element (one call, where the toolkit answers it) and otherwise walks the app's elements that
//! are on screen. Nothing read here is kept or logged: only the role's name leaves this file.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use ::atspi::connection::AccessibilityConnection;
use ::atspi::proxy::accessible::ObjectRefExt;
use ::atspi::proxy::collection::CollectionProxy;
use ::atspi::zbus;
use ::atspi::{MatchType, ObjectMatchRule, ObjectRefOwned, SortOrder, State};
use redpen_core::platform::Accessibility;

use super::{spawn_on_bus, wait_on_bus};

/// How long [`focused_role`] may take.
pub const ROLE_LIMIT: Duration = Duration::from_millis(150);

/// How long [`reachable`] waits for the accessibility bus the first time.
pub const CONNECT_LIMIT: Duration = Duration::from_secs(1);

/// The most elements one search looks at.
const MAX_ELEMENTS: usize = 2_000;

/// The connection to the accessibility bus, kept once made.
static BUS: Mutex<Option<Arc<AccessibilityConnection>>> = Mutex::new(None);

fn bus() -> MutexGuard<'static, Option<Arc<AccessibilityConnection>>> {
    BUS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The connection, made on first use. `None` when there is no accessibility bus.
async fn connect() -> Option<Arc<AccessibilityConnection>> {
    if let Some(existing) = bus().clone() {
        return Some(existing);
    }
    let made = Arc::new(AccessibilityConnection::new().await.ok()?);
    *bus() = Some(made.clone());
    Some(made)
}

/// Forgets the connection, so the next call makes a new one (the bus went away).
fn forget() {
    *bus() = None;
}

/// Connects to the accessibility bus in the background, so the first capture does not spend its
/// time limit on connecting.
pub fn warm() {
    let _ = spawn_on_bus(async {
        let _ = connect().await;
    });
}

/// Whether the accessibility bus answers.
pub fn reachable() -> bool {
    let answered = wait_on_bus(
        async {
            let Some(a11y) = connect().await else {
                return false;
            };
            let alive = match a11y.root_accessible_on_registry().await {
                Ok(root) => root.get_children().await.is_ok(),
                Err(_) => false,
            };
            if !alive {
                forget();
            }
            alive
        },
        CONNECT_LIMIT,
    );
    answered.unwrap_or(false)
}

/// The role of the focused element of the application with process id `pid`.
///
/// [`Accessibility::Role`] with the role's name (`password text` for a password field);
/// [`Accessibility::NoFocus`] when no focused element was found within [`ROLE_LIMIT`];
/// [`Accessibility::Unreachable`] when there is no accessibility bus.
pub fn focused_role(pid: u32) -> Accessibility {
    let search = async move {
        tokio::time::timeout(ROLE_LIMIT, search(pid))
            .await
            .unwrap_or(Accessibility::NoFocus)
    };
    // A little longer than the search's own limit, so its answer is not lost at the line.
    wait_on_bus(search, ROLE_LIMIT + Duration::from_millis(50)).unwrap_or(Accessibility::NoFocus)
}

async fn search(pid: u32) -> Accessibility {
    let Some(a11y) = connect().await else {
        return Accessibility::Unreachable;
    };
    let conn = a11y.connection();
    let apps = match a11y.root_accessible_on_registry().await {
        Ok(root) => root.get_children().await,
        Err(_) => {
            forget();
            return Accessibility::Unreachable;
        }
    };
    let Ok(apps) = apps else {
        forget();
        return Accessibility::Unreachable;
    };
    let Ok(dbus) = zbus::fdo::DBusProxy::new(conn).await else {
        return Accessibility::NoFocus;
    };
    for app in apps {
        let Some(name) = app.name().cloned() else {
            continue;
        };
        let owner = dbus
            .get_connection_unix_process_id(zbus::names::BusName::from(name))
            .await;
        if owner.ok() != Some(pid) {
            continue;
        }
        if let Some(role) = focused_in(conn, app).await {
            return Accessibility::Role(role);
        }
    }
    Accessibility::NoFocus
}

/// The role name of the focused element under `app`, if one is found.
async fn focused_in(conn: &zbus::Connection, app: ObjectRefOwned) -> Option<String> {
    if let Some(found) = ask_for_focused(conn, &app).await {
        return role_name(conn, &found).await;
    }
    walk_for_focused(conn, app).await
}

/// Asks the app for its focused element in one call (the Collection interface). `None` when
/// the toolkit does not answer it or names no element.
async fn ask_for_focused(conn: &zbus::Connection, app: &ObjectRefOwned) -> Option<ObjectRefOwned> {
    let name = zbus::names::BusName::from(app.name()?.clone());
    let collection = CollectionProxy::builder(conn)
        .destination(name)
        .ok()?
        .path(app.path().clone())
        .ok()?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .ok()?;
    let rule = ObjectMatchRule::builder()
        .states([State::Focused], MatchType::All)
        .build();
    let matches = collection
        .get_matches(rule, SortOrder::Canonical, 1, true)
        .await
        .ok()?;
    matches.into_iter().find(|m| !m.is_null())
}

/// Walks the elements under `app`, nearest first, skipping what is not on screen, until one
/// says it has the focus.
async fn walk_for_focused(conn: &zbus::Connection, app: ObjectRefOwned) -> Option<String> {
    let mut queue: VecDeque<(ObjectRefOwned, bool)> = VecDeque::from([(app, true)]);
    let mut seen = 0;
    while let Some((element, is_app)) = queue.pop_front() {
        seen += 1;
        if seen > MAX_ELEMENTS {
            return None;
        }
        if element.is_null() {
            continue;
        }
        let Ok(proxy) = element.as_accessible_proxy(conn).await else {
            continue;
        };
        let Ok(state) = proxy.get_state().await else {
            continue;
        };
        if state.contains(State::Focused) {
            return proxy.get_role_name().await.ok();
        }
        // The focus is on screen: a hidden tab or a closed menu is not searched. The
        // application itself has no such state, so it is always looked into.
        if !is_app && !state.contains(State::Showing) {
            continue;
        }
        if let Ok(children) = proxy.get_children().await {
            queue.extend(children.into_iter().map(|child| (child, false)));
        }
    }
    None
}

async fn role_name(conn: &zbus::Connection, element: &ObjectRefOwned) -> Option<String> {
    let proxy = element.as_accessible_proxy(conn).await.ok()?;
    proxy.get_role_name().await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_process_with_no_accessible_app_has_no_role_and_answers_in_time() {
        // Process id 0 owns no connection, with or without an accessibility bus.
        let started = Instant::now();
        let answer = focused_role(0);
        assert!(
            matches!(answer, Accessibility::NoFocus | Accessibility::Unreachable),
            "{answer:?}"
        );
        assert!(started.elapsed() < ROLE_LIMIT + Duration::from_millis(500));
    }

    #[test]
    fn asking_whether_the_bus_answers_ends_within_its_limit() {
        let started = Instant::now();
        let _ = reachable();
        assert!(started.elapsed() < CONNECT_LIMIT + Duration::from_millis(500));
    }
}
