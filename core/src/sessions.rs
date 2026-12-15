//! The registry of open sessions, kept in the order they joined.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// What an adapter sends when its session starts.
#[derive(Deserialize, Debug, Clone)]
pub struct Registration {
    pub harness: String,
    pub harness_version: Option<String>,
    pub cwd: Option<String>,
}

/// One open session, as the core knows it.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Session {
    pub id: String,
    pub harness: String,
    pub harness_version: Option<String>,
    pub cwd: Option<String>,
    /// Unix seconds.
    pub registered_at: u64,
}

/// Open sessions, front to back. The core is shared by every session; the front one owns it.
/// Cloning is cheap: clones share the same list.
#[derive(Clone)]
pub struct Registry {
    sessions: Arc<Mutex<Vec<Session>>>,
    /// Broadcasts the number of open sessions to whoever watches it (the idle exit).
    count: Arc<watch::Sender<usize>>,
}

impl Registry {
    pub fn new() -> Registry {
        Registry {
            sessions: Arc::new(Mutex::new(Vec::new())),
            count: Arc::new(watch::Sender::new(0)),
        }
    }

    /// Adds a session at the back, or refreshes one already present without moving it
    /// (it keeps its queue position and original `registered_at`).
    /// Returns the session and whether it was newly created.
    pub fn register(&self, id: &str, registration: Registration) -> (Session, bool) {
        let mut sessions = self.lock();
        let found = sessions.iter_mut().find(|session| session.id == id);

        if let Some(existing) = found {
            existing.harness = registration.harness;
            existing.harness_version = registration.harness_version;
            existing.cwd = registration.cwd;
            return (existing.clone(), false);
        }

        let session = Session {
            id: id.to_string(),
            harness: registration.harness,
            harness_version: registration.harness_version,
            cwd: registration.cwd,
            registered_at: unix_now(),
        };
        sessions.push(session.clone());
        self.publish_count(sessions.len());
        (session, true)
    }

    /// Removes a session, keeping the others in order; returns whether it was present.
    pub fn unregister(&self, id: &str) -> bool {
        let mut sessions = self.lock();
        let Some(position) = sessions.iter().position(|session| session.id == id) else {
            return false;
        };
        sessions.remove(position);
        self.publish_count(sessions.len());
        true
    }

    /// Open sessions, front to back.
    pub fn list(&self) -> Vec<Session> {
        self.lock().clone()
    }

    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// True when no session is open. Clippy expects this next to `len`.
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// Watches the number of open sessions.
    pub fn subscribe(&self) -> watch::Receiver<usize> {
        self.count.subscribe()
    }

    /// Locks the session list. Callers keep the guard only briefly and never across an `.await`.
    ///
    /// Panics if the lock is poisoned, which only happens if another thread panicked
    /// while holding it.
    fn lock(&self) -> MutexGuard<'_, Vec<Session>> {
        self.sessions.lock().expect("registry lock poisoned")
    }

    /// Tells watchers the new count. Called while the list lock is held, so two
    /// racing changes cannot publish their counts out of order.
    ///
    /// `send_replace` (unlike `send`) works even when nobody is subscribed yet.
    fn publish_count(&self, count: usize) {
        self.count.send_replace(count);
    }
}

impl Default for Registry {
    fn default() -> Self {
        Registry::new()
    }
}

/// 1 to 128 characters from `A-Z a-z 0-9 - _`. Session ids end up in URLs and logs,
/// so only a small safe alphabet is allowed. (`len()` counts bytes, which equals
/// characters here because only ASCII passes.)
pub fn is_valid_session_id(id: &str) -> bool {
    let length_ok = (1..=128).contains(&id.len());
    length_ok
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Now, in Unix seconds; 0 if the clock is set before 1970, which isn't worth
/// failing a registration over.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registration(harness: &str) -> Registration {
        Registration {
            harness: harness.to_string(),
            harness_version: None,
            cwd: None,
        }
    }

    fn ids(registry: &Registry) -> Vec<String> {
        registry.list().into_iter().map(|s| s.id).collect()
    }

    #[test]
    fn register_adds_at_the_back_and_reports_created() {
        let registry = Registry::new();
        let (first, first_created) = registry.register("a", registration("claude-code"));
        let (second, second_created) = registry.register("b", registration("claude-code"));

        assert!(first_created);
        assert!(second_created);
        assert_eq!(first.id, "a");
        assert_eq!(second.id, "b");
        assert!(first.registered_at > 0);
        assert_eq!(ids(&registry), ["a", "b"]);
    }

    #[test]
    fn register_twice_keeps_queue_position_and_updates_details() {
        let registry = Registry::new();
        let (original, _) = registry.register("a", registration("claude-code"));
        registry.register("b", registration("claude-code"));

        let refreshed = Registration {
            harness: "other".to_string(),
            harness_version: Some("2.0".to_string()),
            cwd: Some("C:\\work".to_string()),
        };
        let (session, created) = registry.register("a", refreshed);

        assert!(!created);
        assert_eq!(ids(&registry), ["a", "b"]);
        assert_eq!(session.registered_at, original.registered_at);
        assert_eq!(session.harness, "other");
        assert_eq!(session.harness_version.as_deref(), Some("2.0"));
        assert_eq!(session.cwd.as_deref(), Some("C:\\work"));
        assert_eq!(registry.list()[0], session);
    }

    #[test]
    fn unregister_removes_and_keeps_order_of_the_rest() {
        let registry = Registry::new();
        for id in ["a", "b", "c"] {
            registry.register(id, registration("claude-code"));
        }

        assert!(registry.unregister("b"));
        assert_eq!(ids(&registry), ["a", "c"]);
    }

    #[test]
    fn unregister_unknown_id_returns_false() {
        let registry = Registry::new();
        registry.register("a", registration("claude-code"));

        assert!(!registry.unregister("missing"));
        assert_eq!(registry.len(), 1);
    }

    #[test]
    fn len_and_list_agree() {
        let registry = Registry::new();
        assert_eq!(registry.len(), 0);
        assert!(registry.is_empty());
        assert!(registry.list().is_empty());

        registry.register("a", registration("claude-code"));
        registry.register("b", registration("claude-code"));
        assert_eq!(registry.len(), 2);
        assert_eq!(registry.list().len(), 2);

        registry.unregister("a");
        assert_eq!(registry.len(), 1);
        assert_eq!(registry.list().len(), 1);
    }

    #[test]
    fn clones_share_the_same_sessions() {
        let registry = Registry::new();
        let clone = registry.clone();
        clone.register("a", registration("claude-code"));

        assert_eq!(registry.len(), 1);
    }

    #[test]
    fn subscribe_sees_the_count_change() {
        let registry = Registry::new();
        let count = registry.subscribe();
        assert_eq!(*count.borrow(), 0);

        registry.register("a", registration("claude-code"));
        registry.register("b", registration("claude-code"));
        assert_eq!(*count.borrow(), 2);

        registry.register("a", registration("claude-code"));
        assert_eq!(*count.borrow(), 2);

        registry.unregister("a");
        assert_eq!(*count.borrow(), 1);
        registry.unregister("b");
        assert_eq!(*count.borrow(), 0);
    }

    #[test]
    fn a_late_subscriber_sees_the_current_count() {
        let registry = Registry::new();
        registry.register("a", registration("claude-code"));

        assert_eq!(*registry.subscribe().borrow(), 1);
    }

    #[test]
    fn session_id_accepts_a_uuid_and_the_allowed_characters() {
        assert!(is_valid_session_id("3f2b8c1e-9d4a-4e7b-8a1c-5d6e7f809a1b"));
        assert!(is_valid_session_id("Abc_123-xyz"));
        assert!(is_valid_session_id("a"));
        assert!(is_valid_session_id(&"a".repeat(128)));
    }

    #[test]
    fn session_id_rejects_bad_ids() {
        assert!(!is_valid_session_id(""));
        assert!(!is_valid_session_id(&"a".repeat(129)));
        assert!(!is_valid_session_id("has space"));
        assert!(!is_valid_session_id("a/b"));
        assert!(!is_valid_session_id("a\\b"));
        assert!(!is_valid_session_id("a.b"));
        assert!(!is_valid_session_id(".."));
        assert!(!is_valid_session_id("caf\u{e9}"));
        assert!(!is_valid_session_id("id\n"));
    }
}
