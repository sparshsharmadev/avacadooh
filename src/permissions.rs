//! Permission policy for dangerous agent tools.
//!
//! Read-only tools run normally. Writes and shell commands are gated by a mode:
//! - `read-only`: block them
//! - `ask` (default): pause and wait for the user to approve each call
//! - `allow`: run them without asking
//!
//! The agent streams a `permission_request` event and then waits on a oneshot
//! channel. `POST /api/permissions/respond` resolves that channel. Requests are
//! removed on approval, denial, timeout, cancellation, or client disconnect so
//! ids cannot be reused accidentally.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::{RwLock, oneshot};

/// How long the agent waits for a permission answer before giving up.
pub const REQUEST_TIMEOUT_SECS: u64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionMode {
    ReadOnly,
    Ask,
    Allow,
}

impl PermissionMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "read-only" | "readonly" => Ok(Self::ReadOnly),
            "ask" | "prompt" => Ok(Self::Ask),
            "allow" | "auto" | "full" => Ok(Self::Allow),
            _ => Err(format!(
                "Unknown permission mode '{raw}'. Use read-only, ask, or allow."
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::Ask => "ask",
            Self::Allow => "allow",
        }
    }
}

/// Shared permission mode plus the requests currently waiting for an answer.
pub struct PermissionBroker {
    mode: RwLock<PermissionMode>,
    next_id: AtomicU64,
    pending: std::sync::Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

impl PermissionBroker {
    pub fn new(mode: PermissionMode) -> Self {
        Self {
            mode: RwLock::new(mode),
            next_id: AtomicU64::new(1),
            pending: std::sync::Mutex::new(HashMap::new()),
        }
    }

    pub async fn mode(&self) -> PermissionMode {
        *self.mode.read().await
    }

    pub async fn set_mode(&self, mode: PermissionMode) {
        *self.mode.write().await = mode;
    }

    /// Register a new request. The returned id goes to the UI in the stream.
    pub fn request(&self) -> (String, oneshot::Receiver<bool>) {
        let id = format!(
            "perm_{}",
            self.next_id.fetch_add(1, Ordering::Relaxed)
        );
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().unwrap().insert(id.clone(), sender);
        (id, receiver)
    }

    /// Answer a pending request. Returns false when the id is unknown or stale.
    pub fn resolve(&self, id: &str, approved: bool) -> bool {
        match self.pending.lock().unwrap().remove(id) {
            Some(sender) => sender.send(approved).is_ok(),
            None => false,
        }
    }

    /// Drop a pending request without answering (timeout or disconnect).
    pub fn cancel(&self, id: &str) {
        self.pending.lock().unwrap().remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_modes() {
        assert_eq!(PermissionMode::parse("read-only").unwrap(), PermissionMode::ReadOnly);
        assert_eq!(PermissionMode::parse(" READONLY ").unwrap(), PermissionMode::ReadOnly);
        assert_eq!(PermissionMode::parse("ask").unwrap(), PermissionMode::Ask);
        assert_eq!(PermissionMode::parse("allow").unwrap(), PermissionMode::Allow);
        assert!(PermissionMode::parse("everything").is_err());
        assert_eq!(PermissionMode::Ask.as_str(), "ask");
    }

    #[tokio::test]
    async fn resolves_each_request_once() {
        let broker = PermissionBroker::new(PermissionMode::Ask);
        let (id, receiver) = broker.request();
        assert!(broker.resolve(&id, true));
        assert_eq!(receiver.await.unwrap(), true);
        assert!(!broker.resolve(&id, true));
    }

    #[tokio::test]
    async fn cancelled_requests_do_not_wait_forever() {
        let broker = PermissionBroker::new(PermissionMode::Ask);
        let (id, receiver) = broker.request();
        broker.cancel(&id);
        assert!(receiver.await.is_err());
        assert!(!broker.resolve(&id, false));
    }

    #[tokio::test]
    async fn mode_can_be_changed() {
        let broker = PermissionBroker::new(PermissionMode::Ask);
        broker.set_mode(PermissionMode::Allow).await;
        assert_eq!(broker.mode().await, PermissionMode::Allow);
    }
}
