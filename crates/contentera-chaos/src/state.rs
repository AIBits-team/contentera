//! State shared by the load generator, the fault controller and the checkers.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicI64, AtomicU64},
    },
    time::Instant,
};

use crate::{api::Api, ledger::Ledger};

#[derive(Debug, Clone)]
pub struct Violation {
    pub t_ms: u64,
    pub kind: String,
    pub detail: String,
}

/// One request of the load, for the availability statistics.
#[derive(Debug, Clone, Copy)]
pub struct Sample {
    /// When the request was sent (ms since the start of the run).
    pub t_ms: u64,
    pub node: usize,
    pub coll: &'static str,
    pub write: bool,
    pub error: bool,
    pub latency_ms: u64,
}

/// What the retrying client did (ADR-021): the load retries a share of its
/// writes, with an `Idempotency-Key`, until their outcome is known.
#[derive(Default)]
pub struct RetryStats {
    /// Writes sent by the retrying client.
    pub writes: AtomicU64,
    /// Of those, writes that needed more than one attempt.
    pub retried: AtomicU64,
    /// Attempts beyond the first.
    pub attempts: AtomicU64,
    /// Retried writes whose first answer was not definitive (connection lost,
    /// timeout, 5xx, in flight) and whose last one was a success.
    pub recovered: AtomicU64,
    /// Retried writes that still had no definitive answer when the client
    /// gave up (budget spent, or the run stopped).
    pub gave_up: AtomicU64,
    /// Writes whose first attempt hung up on purpose (see `load::hang_up`).
    pub hung_up: AtomicU64,
}

/// The node label of a load sample sent through the gateway: which node
/// served it is the gateway's business, so it counts against every window.
pub const VIA_GATEWAY: usize = 1000;

pub struct Shared {
    /// Direct access to every node (setup, schema changes, verification).
    pub api: Api,
    /// With `--gateway`, the load goes through it instead of to random nodes.
    pub load_via: Option<Api>,
    pub retry: RetryStats,
    pub ledger: Ledger,
    pub t0: Instant,
    pub stop: AtomicBool,
    /// Highest schema version a schema change was acknowledged with.
    pub max_acked_version: AtomicI64,
    violations: Mutex<Vec<Violation>>,
    samples: Mutex<Vec<Sample>>,
}

const MAX_VIOLATIONS: usize = 400;

impl Shared {
    pub fn new(api: Api) -> Self {
        Shared {
            api,
            load_via: None,
            retry: RetryStats::default(),
            ledger: Ledger::default(),
            t0: Instant::now(),
            stop: AtomicBool::new(false),
            max_acked_version: AtomicI64::new(0),
            violations: Mutex::new(Vec::new()),
            samples: Mutex::new(Vec::new()),
        }
    }

    /// Where the load goes: the gateway, or the nodes themselves.
    pub fn load_api(&self) -> &Api {
        self.load_via.as_ref().unwrap_or(&self.api)
    }

    pub fn now_ms(&self) -> u64 {
        self.t0.elapsed().as_millis() as u64
    }

    pub fn violation(&self, kind: &str, detail: impl Into<String>) {
        let detail = detail.into();
        let t_ms = self.now_ms();
        eprintln!(
            "[{:>7.1}s] VIOLATION {kind}: {detail}",
            t_ms as f64 / 1000.0
        );
        let mut g = self.violations.lock().unwrap_or_else(|p| p.into_inner());
        if g.len() < MAX_VIOLATIONS {
            g.push(Violation {
                t_ms,
                kind: kind.to_string(),
                detail,
            });
        }
    }

    pub fn violations(&self) -> Vec<Violation> {
        self.violations
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn sample(&self, s: Sample) {
        self.samples
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(s);
    }

    pub fn samples(&self) -> Vec<Sample> {
        self.samples
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Record a write the harness itself made outside the load (setup,
    /// probes), so that the verifier knows the row.
    pub fn record_probe(
        &self,
        coll: &str,
        tok: &str,
        n: i64,
        node: usize,
        outcome: crate::ledger::Outcome,
    ) {
        self.ledger.record(crate::ledger::Event {
            seq: 0,
            t_ms: self.now_ms(),
            coll: coll.to_string(),
            tok: tok.to_string(),
            op: crate::ledger::Op::Create { n },
            outcome,
            proto: "rest",
            node,
            detail: "harness probe".into(),
        });
    }

    pub fn log(&self, msg: impl AsRef<str>) {
        eprintln!("[{:>7.1}s] {}", self.now_ms() as f64 / 1000.0, msg.as_ref());
    }
}
