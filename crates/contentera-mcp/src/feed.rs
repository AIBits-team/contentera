//! What a `subscriptions/listen` stream is fed from (MCP 2026-07-28,
//! ADR-031).
//!
//! The host bumps a counter whenever something a caller's catalogue depends
//! on may have changed (a newer schema snapshot, whichever path brought it,
//! NATS schema events included; a permission change; a periodic recheck for
//! capability scopes) and flips `closing` when the node starts to drain. A
//! listening client is sent `notifications/tools/list_changed` only when its
//! own catalogue really changed, and `notifications/resources/list_changed`
//! when the collections it may read changed.

use tokio::sync::watch;

/// The change signal and the drain signal of one node.
#[derive(Clone)]
pub struct ChangeFeed {
    changes: watch::Receiver<u64>,
    closing: watch::Receiver<bool>,
}

impl ChangeFeed {
    pub fn new(changes: watch::Receiver<u64>, closing: watch::Receiver<bool>) -> Self {
        ChangeFeed { changes, closing }
    }

    pub(crate) fn changes(&self) -> watch::Receiver<u64> {
        self.changes.clone()
    }

    pub(crate) fn closing(&self) -> watch::Receiver<bool> {
        self.closing.clone()
    }
}

/// A short, order-independent digest of a list of strings.
pub(crate) fn digest<'a>(items: impl Iterator<Item = &'a str>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut v: Vec<&str> = items.collect();
    v.sort_unstable();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}
