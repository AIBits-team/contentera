//! `GET /metrics`: a few gauges and counters of this node in the Prometheus
//! text format (version 0.0.4), for the autoscaler of the `mcp` role
//! (in-flight MCP requests per pod) and for dashboards. The labels are the
//! node id and, for requests, the interface and the outcome; nothing in it
//! identifies a caller or a content item.

use std::sync::{
    Arc,
    atomic::{AtomicI64, AtomicU64, Ordering},
};

use axum::{
    extract::{Request, State},
    http::header,
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::state::AppState;

/// Counters shared by the handlers of one node.
#[derive(Debug, Default)]
pub struct Metrics {
    mcp_in_flight: AtomicI64,
    mcp_requests: AtomicU64,
    catalogue_invalidations: AtomicU64,
    /// This node leads the scheduler.
    pub(crate) scheduler_leader: crate::leader::LeaderFlag,
    scheduler_passes: AtomicU64,
    /// This node leads the change event relay.
    pub(crate) relay_leader: crate::leader::LeaderFlag,
    /// This node makes the backups.
    pub(crate) backup_leader: crate::leader::LeaderFlag,
    /// Requests and capability calls, with their durations.
    pub http: crate::monitor::http::HttpStats,
    items_published: AtomicU64,
}

impl Metrics {
    /// MCP requests being served right now.
    pub fn mcp_in_flight(&self) -> i64 {
        self.mcp_in_flight.load(Ordering::Relaxed)
    }

    /// MCP requests received since the node started.
    pub fn mcp_requests(&self) -> u64 {
        self.mcp_requests.load(Ordering::Relaxed)
    }

    /// Times the capability catalogue cache was dropped for a schema change.
    pub fn catalogue_invalidations(&self) -> u64 {
        self.catalogue_invalidations.load(Ordering::Relaxed)
    }

    /// Whether this node is the scheduler's leader right now.
    pub fn scheduler_leader(&self) -> bool {
        self.scheduler_leader.get()
    }

    /// Whether this node relays the change events right now.
    pub fn relay_leader(&self) -> bool {
        self.relay_leader.get()
    }

    /// Scheduler passes this node ran since it started.
    pub fn scheduler_passes(&self) -> u64 {
        self.scheduler_passes.load(Ordering::Relaxed)
    }

    /// Items this node published on schedule since it started.
    pub fn items_published(&self) -> u64 {
        self.items_published.load(Ordering::Relaxed)
    }

    pub(crate) fn published(&self, n: u64) {
        self.items_published.fetch_add(n, Ordering::Relaxed);
    }

    pub(crate) fn scheduler_pass(&self) {
        self.scheduler_passes.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn catalogue_invalidated(&self) {
        self.catalogue_invalidations.fetch_add(1, Ordering::Relaxed);
    }

    /// Count one MCP request as in flight until the guard is dropped.
    fn enter_mcp(self: &Arc<Self>) -> InFlight {
        self.mcp_requests.fetch_add(1, Ordering::Relaxed);
        self.mcp_in_flight.fetch_add(1, Ordering::Relaxed);
        InFlight(self.clone())
    }
}

struct InFlight(Arc<Metrics>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.mcp_in_flight.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Middleware of the `/mcp` routes: an MCP request is in flight from the
/// moment it is received until its response is produced (the responses are
/// whole JSON documents, not streams).
pub async fn track_mcp(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let _guard = st.metrics.enter_mcp();
    next.run(req).await
}

fn line(out: &mut String, name: &str, kind: &str, help: &str, node: &str, value: impl ToString) {
    out.push_str(&format!(
        "# HELP {name} {help}\n# TYPE {name} {kind}\n{name}{{node=\"{node}\"}} {}\n",
        value.to_string()
    ));
}

/// Escape a label value (backslash, double quote, new line).
fn label(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

pub async fn metrics(State(st): State<AppState>) -> Response {
    let m = &st.metrics;
    let node = label(st.schema.node_id());
    let connections = st.schema.db().connections();
    let mut out = String::new();
    line(
        &mut out,
        "contentera_mcp_requests_in_flight",
        "gauge",
        "MCP requests this node is serving right now.",
        &node,
        m.mcp_in_flight(),
    );
    line(
        &mut out,
        "contentera_mcp_requests_total",
        "counter",
        "MCP requests this node received since it started.",
        &node,
        m.mcp_requests(),
    );
    line(
        &mut out,
        "contentera_mcp_catalogue_invalidations_total",
        "counter",
        "Times the capability catalogue cache was dropped for a schema change.",
        &node,
        m.catalogue_invalidations(),
    );
    line(
        &mut out,
        "contentera_schema_version",
        "gauge",
        "Version of the schema snapshot this node serves.",
        &node,
        st.schema.handle().version(),
    );
    line(
        &mut out,
        "contentera_db_pool_connections",
        "gauge",
        "Open connections of this node's PostgreSQL pool.",
        &node,
        connections.open,
    );
    line(
        &mut out,
        "contentera_db_pool_idle_connections",
        "gauge",
        "Idle connections of this node's PostgreSQL pool.",
        &node,
        connections.open - connections.used,
    );
    line(
        &mut out,
        "contentera_scheduler_leader",
        "gauge",
        "1 while this node is the scheduler's leader.",
        &node,
        u8::from(m.scheduler_leader()),
    );
    line(
        &mut out,
        "contentera_scheduler_passes_total",
        "counter",
        "Scheduled publishing passes this node ran.",
        &node,
        m.scheduler_passes(),
    );
    if let Some(e) = &st.events {
        line(
            &mut out,
            "contentera_events_relay_leader",
            "gauge",
            "1 while this node relays the change event outbox to NATS.",
            &node,
            u8::from(m.relay_leader()),
        );
        line(
            &mut out,
            "contentera_events_published_total",
            "counter",
            "Change events this node published to NATS JetStream.",
            &node,
            e.relayed(),
        );
        line(
            &mut out,
            "contentera_events_nats_connected",
            "gauge",
            "1 while the NATS connection is up.",
            &node,
            u8::from(e.is_connected()),
        );
    }
    line(
        &mut out,
        "contentera_draining",
        "gauge",
        "1 while the node drains its requests before it stops.",
        &node,
        u8::from(st.is_draining()),
    );
    m.http.prometheus(&mut out, &node);
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        out,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_in_flight_gauge_follows_the_guards() {
        let m = Arc::new(Metrics::default());
        let a = m.enter_mcp();
        let b = m.enter_mcp();
        assert_eq!((m.mcp_in_flight(), m.mcp_requests()), (2, 2));
        drop(a);
        assert_eq!(m.mcp_in_flight(), 1);
        drop(b);
        assert_eq!((m.mcp_in_flight(), m.mcp_requests()), (0, 2));
    }

    #[test]
    fn labels_are_escaped() {
        assert_eq!(label(r#"a"b\c"#), r#"a\"b\\c"#);
        let mut out = String::new();
        line(&mut out, "x", "gauge", "Help.", "n", 3);
        assert_eq!(out, "# HELP x Help.\n# TYPE x gauge\nx{node=\"n\"} 3\n");
    }
}
