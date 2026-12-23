//! One active leader among the nodes that run a job (the scheduler, the change
//! event relay): the node that holds a session-level PostgreSQL advisory lock
//! runs the job, the others try to take the lock every `retry`.
//!
//! The lock lives on a connection taken out of the pool for as long as the
//! node leads, so only the leader holds an extra connection. The leader checks
//! the connection before every pass; when it is gone (the database restarted,
//! the network dropped) the leadership is given up and the node competes
//! again. PostgreSQL releases the lock when the session ends, so a node that
//! dies or is killed hands over within `retry` of the database noticing.
//!
//! Exactly one node acts at a time as long as the database sees the leader's
//! session; a pass that was already running when the lock connection broke may
//! overlap with the first pass of the next leader. The jobs therefore keep
//! their own row locks (`SKIP LOCKED` claims), and leadership only removes the
//! duplicate work, never a correctness guarantee.

use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use contentera_connect::{Duty, PostgresConnector};

/// Whether this node leads a job right now (shared with `/ready` and `/metrics`).
#[derive(Debug, Clone, Default)]
pub struct LeaderFlag(Arc<AtomicBool>);

impl LeaderFlag {
    pub fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    fn set(&self, v: bool) {
        self.0.store(v, Ordering::Relaxed);
    }
}

/// Clears the flag however the leading loop ends (aborted included).
struct Leading(LeaderFlag);

impl Drop for Leading {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// Run `pass` every `every` while this node has the lead of `duty`;
/// try to take it every `retry` otherwise.
pub fn spawn<F, Fut>(
    db: PostgresConnector,
    duty: Duty,
    job: &'static str,
    every: Duration,
    retry: Duration,
    flag: LeaderFlag,
    mut pass: F,
) -> tokio::task::JoinHandle<()>
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send,
{
    tokio::spawn(async move {
        loop {
            match db.try_lead(duty).await {
                Ok(Some(mut lead)) => {
                    let _leading = Leading(flag.clone());
                    flag.set(true);
                    tracing::info!(job, "this node is the leader");
                    let mut tick = tokio::time::interval(every);
                    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    loop {
                        tick.tick().await;
                        if !lead.still_held().await {
                            tracing::warn!(job, "lost the leader lock connection; competing again");
                            break;
                        }
                        pass().await;
                    }
                }
                Ok(None) => {}
                Err(e) => tracing::debug!(job, error = %e, "could not try the leader lock"),
            }
            tokio::time::sleep(retry).await;
        }
    })
}
