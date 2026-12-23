//! Built-in monitoring (ADR-033): every node writes what it measured to
//! PostgreSQL once per interval, together with its log lines, so that any
//! `api` node can show the whole cluster's health, history and logs without
//! Prometheus or a log collector. `/metrics` and the log on stdout stay as
//! they are for installations that have those.
//!
//! - [`http`]: request counts, durations, trace ids and request log lines.
//! - [`logs`]: the `tracing` layer and the writer behind `/monitoring/logs`.
//! - [`series`]: the metrics shown to people, computed from the samples.
//! - [`alerts`]: the rules and their evaluation.
//! - [`health`]: the verdict of the Health screen.

pub mod alerts;
pub mod health;
pub mod http;
pub mod logs;
pub mod series;

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use contentera_connect::{PostgresConnector, monitoring::Sample};
use contentera_core::{Error, Result};
use contentera_query::QueryError;
use serde_json::{Map, Value, json};

use crate::state::AppState;

/// The `node_id` (and role) of the rows about the database and the queues,
/// which belong to the cluster and not to a node.
pub const CLUSTER: &str = "$cluster";

/// How often waiting log lines are stored.
const LOG_FLUSH: Duration = Duration::from_secs(2);
/// A node takes its first sample this soon after it started.
const FIRST_SAMPLE: Duration = Duration::from_secs(5);
/// How often old rows are deleted and merged.
const CLEAN_EVERY: Duration = Duration::from_secs(600);
/// Most log lines kept, whatever their age.
const MAX_LOG_ROWS: i64 = 1_000_000;

/// `CONTENTERA_MONITORING*`.
#[derive(Debug, Clone)]
pub struct MonitoringOptions {
    /// `CONTENTERA_MONITORING=0` turns the samples, the stored logs and the
    /// alerts of this node off.
    pub enabled: bool,
    /// Time between samples (`CONTENTERA_MONITORING_INTERVAL_SECS`).
    pub interval: Duration,
    /// Days log lines are kept; samples are kept twice as long, so that a
    /// full period can be compared with the one before it
    /// (`CONTENTERA_MONITORING_RETENTION_DAYS`).
    pub retention_days: u32,
    /// The buffer the process's log layer fills; `None`: logs are not stored.
    pub logs: Option<logs::LogBuffer>,
    /// The process has the secret manager on.
    pub secret_manager: bool,
}

impl Default for MonitoringOptions {
    fn default() -> Self {
        MonitoringOptions {
            enabled: true,
            interval: Duration::from_secs(60),
            retention_days: 7,
            logs: None,
            secret_manager: false,
        }
    }
}

impl MonitoringOptions {
    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>) -> Result<Self> {
        let mut out = MonitoringOptions::default();
        let number = |key: &str, min: u64, max: u64| -> Result<Option<u64>> {
            match get(key).filter(|s| !s.trim().is_empty()) {
                None => Ok(None),
                Some(raw) => raw
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (min..=max).contains(n))
                    .map(Some)
                    .ok_or_else(|| {
                        Error::Config(format!(
                            "{key} must be a number between {min} and {max}, got '{raw}'"
                        ))
                    }),
            }
        };
        if let Some(raw) = get("CONTENTERA_MONITORING").filter(|s| !s.trim().is_empty()) {
            out.enabled = match raw.trim() {
                "1" | "true" => true,
                "0" | "false" => false,
                _ => {
                    return Err(Error::Config(format!(
                        "CONTENTERA_MONITORING must be 1 or 0, got '{raw}'"
                    )));
                }
            };
        }
        if let Some(n) = number("CONTENTERA_MONITORING_INTERVAL_SECS", 10, 300)? {
            out.interval = Duration::from_secs(n);
        }
        if let Some(n) = number("CONTENTERA_MONITORING_RETENTION_DAYS", 1, 90)? {
            out.retention_days = n as u32;
        }
        Ok(out)
    }
}

/// Start this node's monitoring; the handle ends it.
pub(crate) fn spawn(st: AppState) -> Option<tokio::task::JoinHandle<()>> {
    let opts = st.monitoring.clone();
    opts.enabled.then(|| {
        tokio::spawn(async move {
            let mut sampler = Sampler::new(&st);
            let mut flush = tokio::time::interval(LOG_FLUSH);
            flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let first = tokio::time::Instant::now() + opts.interval.min(FIRST_SAMPLE);
            let mut sample = tokio::time::interval_at(first, opts.interval);
            sample.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut cleaned = None::<Instant>;
            let mut logs_failing = false;
            loop {
                tokio::select! {
                    _ = flush.tick() => {
                        let failed = flush_logs(&st).await;
                        if let (Err(e), false) = (&failed, logs_failing) {
                            tracing::warn!(error = %e, "could not store the log; trying again");
                        }
                        logs_failing = failed.is_err();
                    }
                    _ = sample.tick() => {
                        if let Err(e) = sampler.store(&st).await {
                            tracing::warn!(error = %e, "could not store a monitoring sample");
                        }
                        if !st.role.runs_maintenance() {
                            continue;
                        }
                        if let Err(e) = cluster_pass(&st).await {
                            tracing::warn!(error = %e, "the monitoring pass failed");
                        }
                        if cleaned.is_none_or(|t| t.elapsed() >= CLEAN_EVERY) {
                            cleaned = Some(Instant::now());
                            if let Err(e) = clean(st.auth.db(), opts.retention_days).await {
                                tracing::warn!(error = %e, "cleaning up monitoring data failed");
                            }
                        }
                    }
                }
            }
        })
    })
}

/// Store the waiting log lines of this node.
pub(crate) async fn flush_logs(st: &AppState) -> std::result::Result<(), QueryError> {
    match &st.monitoring.logs {
        Some(b) => {
            b.flush(st.auth.db(), st.schema.node_id(), st.role.as_str())
                .await
        }
        None => Ok(()),
    }
}

/// Tell the others that this node stops on purpose, so it is not reported as
/// lost.
pub(crate) async fn farewell(st: &AppState) {
    if !st.monitoring.enabled {
        return;
    }
    let _ = flush_logs(st).await;
    let stopped = Sample {
        node_id: st.schema.node_id().to_string(),
        role: st.role.as_str().to_string(),
        secs: 0.0,
        metrics: json!({}),
        status: json!({ "stopped": true }),
    };
    let _ = st.auth.db().add_sample(&stopped).await;
}

/// Turns the node's counters into samples.
struct Sampler {
    before: HashMap<String, u64>,
    at: Instant,
}

impl Sampler {
    fn new(st: &AppState) -> Self {
        Sampler {
            before: Self::counters(st).into_iter().collect(),
            at: Instant::now(),
        }
    }

    fn counters(st: &AppState) -> Vec<(String, u64)> {
        let mut c = st.metrics.http.counters();
        c.push(("published".into(), st.metrics.items_published()));
        c
    }

    async fn store(&mut self, st: &AppState) -> std::result::Result<(), QueryError> {
        let secs = self.at.elapsed().as_secs_f32();
        let now = Self::counters(st);
        let mut m = Map::new();
        for (k, v) in &now {
            let n = v.saturating_sub(self.before.get(k).copied().unwrap_or(0));
            // Zeros are left out, except where a zero is worth showing.
            if n > 0 || k == "published" {
                m.insert(k.clone(), json!(n));
            }
        }
        let connections = st.auth.db().connections();
        m.insert("g_db_open".into(), json!(connections.open));
        m.insert("g_db_used".into(), json!(connections.used));
        m.insert("g_db_max".into(), json!(connections.max));
        let sample = Sample {
            node_id: st.schema.node_id().to_string(),
            role: st.role.as_str().to_string(),
            secs,
            metrics: Value::Object(m),
            status: status(st),
        };
        st.auth.db().add_sample(&sample).await?;
        // Only once it is stored: a failed sample is part of the next one.
        self.before = now.into_iter().collect();
        self.at = Instant::now();
        Ok(())
    }
}

/// What a node says about itself. A dependency that is not configured is
/// absent.
fn status(st: &AppState) -> Value {
    let up = |b: bool| if b { "up" } else { "down" };
    let mut s = json!({
        "draining": st.is_draining(),
        "schema_version": st.schema.handle().version(),
    });
    if let Some(e) = &st.events {
        s["nats"] = json!(up(e.is_connected()));
    }
    if let Some(v) = st.budgets.valkey_connection() {
        s["valkey"] = json!(up(v.is_connected()));
    }
    if let Some(f) = &st.flex {
        s["flex"] = json!(up(f.store().is_available()));
    }
    if st.monitoring.secret_manager {
        s["secrets"] = json!("up");
    }
    s
}

/// What concerns the cluster and not one node: the database, the queues and
/// the alerts. One node does it per interval.
async fn cluster_pass(st: &AppState) -> std::result::Result<(), QueryError> {
    let Some(mut pass) = st.auth.db().monitoring_pass().await? else {
        return Ok(());
    };
    // Another node did it moments ago.
    let since = pass.last_sample(CLUSTER).await?;
    let every = st.monitoring.interval.as_secs_f64();
    if since.is_some_and(|s| s < every * 0.8) {
        return Ok(());
    }
    let secs = since.unwrap_or(every);
    let db = pass.database_load().await?;
    let mut m = Map::new();
    m.insert("g_pg_size".into(), json!(db.size_bytes));
    m.insert("g_pg_used".into(), json!(db.connections));
    m.insert("g_pg_max".into(), json!(db.max_connections));
    m.insert("g_jobs".into(), json!(db.jobs));
    if let Some(p) = pass.publishing_load(secs).await? {
        m.insert("sent".into(), json!(p.sent));
        m.insert("unsent".into(), json!(p.failed));
        m.insert("g_waiting".into(), json!(p.waiting));
    }
    pass.add_sample(&Sample {
        node_id: CLUSTER.into(),
        role: CLUSTER.into(),
        secs: secs as f32,
        metrics: Value::Object(m),
        status: json!({}),
    })
    .await?;
    alerts::evaluate(&mut pass).await?;
    pass.commit().await
}

/// Delete what is past its retention and merge old samples.
async fn clean(db: &PostgresConnector, days: u32) -> std::result::Result<(), QueryError> {
    let Some(mut pass) = db.monitoring_pass().await? else {
        return Ok(());
    };
    pass.delete_old(days as i32, MAX_LOG_ROWS).await?;
    pass.merge_old_samples().await?;
    pass.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pairs: &[(&str, &str)]) -> Result<MonitoringOptions> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        MonitoringOptions::from_lookup(&|k: &str| map.get(k).cloned())
    }

    #[test]
    fn options_from_the_environment() {
        let o = read(&[]).unwrap();
        assert!(o.enabled);
        assert_eq!((o.interval.as_secs(), o.retention_days), (60, 7));
        let o = read(&[
            ("CONTENTERA_MONITORING", "0"),
            ("CONTENTERA_MONITORING_INTERVAL_SECS", "15"),
            ("CONTENTERA_MONITORING_RETENTION_DAYS", "30"),
        ])
        .unwrap();
        assert!(!o.enabled);
        assert_eq!((o.interval.as_secs(), o.retention_days), (15, 30));
        for bad in [
            ("CONTENTERA_MONITORING", "maybe"),
            ("CONTENTERA_MONITORING_INTERVAL_SECS", "1"),
            ("CONTENTERA_MONITORING_RETENTION_DAYS", "0"),
        ] {
            let e = read(&[bad]).unwrap_err().to_string();
            assert!(e.contains(bad.0), "{e}");
        }
    }
}
