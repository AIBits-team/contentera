//! Cross-node schema propagation.
//!
//! Two cooperating tasks per node:
//!
//! * **listener** — hears `ochna_schema` ([`Signals`](crate::Signals)). Every
//!   signal pokes a `Notify`; it also answers after a lost connection, because
//!   what was sent meanwhile is gone.
//! * **refresher** — wakes on a poke (after a debounce so bursts coalesce into
//!   one reload) or on a fixed poll interval (the safety net when LISTEN/NOTIFY
//!   is unavailable, e.g. behind a transaction-pooling proxy), compares the
//!   database version with the live snapshot and reloads only if behind.

use std::{sync::Arc, time::Duration};

use tokio::{sync::Notify, task::JoinHandle, time};
use tracing::{error, info, warn};

use super::{NOTIFY_CHANNEL, SchemaService};
use crate::Database;

#[derive(Debug, Clone, Copy)]
pub struct SyncConfig {
    pub debounce: Duration,
    pub poll_interval: Duration,
    /// Longest a node serves requests without comparing its schema version
    /// with the database's ([`SchemaService::ensure_fresh`]); zero: never.
    pub lease: Duration,
}

impl Default for SyncConfig {
    fn default() -> Self {
        SyncConfig {
            debounce: Duration::from_millis(100),
            poll_interval: Duration::from_secs(5),
            lease: Duration::from_secs(1),
        }
    }
}

/// Handle to the background sync tasks; they are aborted on drop.
pub struct SyncTasks {
    tasks: Vec<JoinHandle<()>>,
}

impl SyncTasks {
    pub fn abort(&self) {
        for t in &self.tasks {
            t.abort();
        }
    }

    /// Stop the tasks and wait until they are gone, so the connections they
    /// held are back in the pool.
    pub async fn shutdown(mut self) {
        self.abort();
        for t in std::mem::take(&mut self.tasks) {
            let _ = t.await;
        }
    }
}

impl Drop for SyncTasks {
    fn drop(&mut self) {
        self.abort();
    }
}

/// Start the listener and refresher for `service`.
pub fn spawn(service: SchemaService, cfg: SyncConfig) -> SyncTasks {
    let wake = Arc::new(Notify::new());
    let listener = tokio::spawn(listen_loop(service.db(), Arc::clone(&wake)));
    let refresher = tokio::spawn(refresh_loop(service, cfg, wake));
    SyncTasks {
        tasks: vec![listener, refresher],
    }
}

async fn listen_loop(db: Database, wake: Arc<Notify>) {
    let mut backoff = Duration::from_millis(250);
    loop {
        match db.signals(NOTIFY_CHANNEL).await {
            Ok(mut signals) => {
                info!(channel = NOTIFY_CHANNEL, "schema listener connected");
                // Catch up on anything missed while we were not listening.
                wake.notify_one();
                while signals.next().await {
                    wake.notify_one();
                }
                // The server is stopping.
                return;
            }
            Err(_) if db.is_closed() => return,
            Err(e) => {
                error!(error = %e, "cannot start schema listener; retrying (polling continues)");
            }
        }
        time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(10));
    }
}

async fn refresh_loop(service: SchemaService, cfg: SyncConfig, wake: Arc<Notify>) {
    let mut poll = time::interval(cfg.poll_interval);
    poll.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    poll.tick().await; // first tick fires immediately; the snapshot is fresh at start
    loop {
        tokio::select! {
            _ = wake.notified() => {
                // Debounce: let a burst of changes settle, then reload once.
                time::sleep(cfg.debounce).await;
            }
            _ = poll.tick() => {}
        }
        if let Err(e) = service.refresh_if_stale().await {
            warn!(error = %e, "schema refresh failed; will retry");
        }
    }
}
