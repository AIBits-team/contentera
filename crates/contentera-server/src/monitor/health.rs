//! The Health screen: which nodes are there, whether their dependencies
//! answer, and one verdict over all of it.

use std::{collections::BTreeMap, time::Duration};

use chrono::{DateTime, Utc};
use contentera_connect::{
    PostgresConnector,
    monitoring::{AlertEventRow, NodeRow},
};
use contentera_query::QueryError;
use serde::Serialize;
use serde_json::{Value, json};

use super::{CLUSTER, series};

/// A node that stopped without saying so is listed this long.
const LOST_FOR: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, Serialize)]
pub struct NodeState {
    pub node_id: String,
    pub role: String,
    pub seen_at: DateTime<Utc>,
    /// It sent a sample recently.
    pub alive: bool,
    #[serde(skip)]
    pub status: Value,
}

impl From<NodeRow> for NodeState {
    fn from(n: NodeRow) -> Self {
        NodeState {
            node_id: n.node_id,
            role: n.role,
            seen_at: n.seen_at,
            alive: n.alive,
            status: n.status,
        }
    }
}

/// The nodes that run, and those that vanished within the last hour.
pub async fn nodes(
    db: &PostgresConnector,
    interval: Duration,
) -> Result<Vec<NodeState>, QueryError> {
    // Two samples missed, and time to write them.
    let alive_for = interval * 2 + Duration::from_secs(30);
    Ok(db
        .nodes(CLUSTER, alive_for, LOST_FOR)
        .await?
        .into_iter()
        .filter(|n| n.status["stopped"] != json!(true))
        .map(NodeState::from)
        .collect())
}

/// One service: the nodes of a role.
#[derive(Debug, Serialize)]
pub struct Service {
    pub role: String,
    /// `ok`, `warn` (some nodes are missing) or `down` (all are).
    pub state: &'static str,
    pub nodes: Vec<NodeState>,
    pub requests: Option<f64>,
    pub latency_p95: Option<f64>,
    pub error_rate: Option<f64>,
}

pub async fn services(
    db: &PostgresConnector,
    nodes: &[NodeState],
    secs: i64,
) -> Result<Vec<Service>, QueryError> {
    let mut by_role: BTreeMap<&str, Vec<NodeState>> = BTreeMap::new();
    for n in nodes {
        by_role.entry(&n.role).or_default().push(n.clone());
    }
    let mut out = Vec::new();
    for (role, nodes) in by_role {
        let measured = series::load(db, secs, 1, Some(role)).await?;
        let of = |id: &str| series::find(id).and_then(|m| m.over(&measured));
        let alive = nodes.iter().filter(|n| n.alive).count();
        out.push(Service {
            role: role.to_string(),
            state: match alive {
                0 => "down",
                n if n < nodes.len() => "warn",
                _ => "ok",
            },
            nodes,
            requests: of("requests"),
            latency_p95: of("latency_p95"),
            error_rate: of("error_rate"),
        });
    }
    Ok(out)
}

/// `up`, `down` (a running node cannot reach it) or `off` (no node is
/// configured with it), by dependency.
pub fn dependencies(nodes: &[NodeState]) -> BTreeMap<&'static str, &'static str> {
    ["valkey", "nats", "flex", "secrets"]
        .into_iter()
        .map(|dep| {
            let said: Vec<&str> = nodes
                .iter()
                .filter(|n| n.alive)
                .filter_map(|n| n.status[dep].as_str())
                .collect();
            let state = match said[..] {
                [] => "off",
                _ if said.contains(&"down") => "down",
                _ => "up",
            };
            (dep, state)
        })
        .collect()
}

/// Something that needs a look: `code` says what, `subject` which one.
#[derive(Debug, Serialize, PartialEq)]
pub struct Issue {
    /// `warn` or `down`.
    pub severity: &'static str,
    pub code: &'static str,
    pub subject: String,
}

/// `collecting` (nothing measured yet), `ok`, `warn` or `down`, and why.
pub fn verdict(
    services: &[Service],
    dependencies: &BTreeMap<&'static str, &'static str>,
    open_alerts: &[&AlertEventRow],
    backups: Option<&'static str>,
) -> (&'static str, Vec<Issue>) {
    let mut issues = Vec::new();
    for s in services {
        if s.state == "down" {
            issues.push(Issue {
                severity: "down",
                code: "service_down",
                subject: s.role.clone(),
            });
        } else {
            for n in s.nodes.iter().filter(|n| !n.alive) {
                issues.push(Issue {
                    severity: "warn",
                    code: "node_lost",
                    subject: n.node_id.clone(),
                });
            }
        }
    }
    for (dep, _) in dependencies.iter().filter(|(_, s)| **s == "down") {
        issues.push(Issue {
            severity: "warn",
            code: "dependency_down",
            subject: dep.to_string(),
        });
    }
    for a in open_alerts {
        issues.push(Issue {
            severity: "warn",
            code: "alert",
            subject: a.metric.clone(),
        });
    }
    if let Some(code) = backups {
        issues.push(Issue {
            severity: "warn",
            code,
            subject: String::new(),
        });
    }
    issues.sort_by_key(|i| i.severity != "down");
    let status = if services.is_empty() {
        "collecting"
    } else {
        issues.first().map_or("ok", |i| i.severity)
    };
    (status, issues)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, alive: bool, status: Value) -> NodeState {
        NodeState {
            node_id: id.into(),
            role: "api".into(),
            seen_at: Utc::now(),
            alive,
            status,
        }
    }

    fn service(state: &'static str, nodes: Vec<NodeState>) -> Service {
        Service {
            role: "api".into(),
            state,
            nodes,
            requests: None,
            latency_p95: None,
            error_rate: None,
        }
    }

    #[test]
    fn dependencies_are_what_running_nodes_say() {
        let d = dependencies(&[
            node("a", true, json!({"valkey": "up", "nats": "up"})),
            node("b", true, json!({"valkey": "down"})),
            node("c", false, json!({"nats": "down"})),
        ]);
        assert_eq!((d["valkey"], d["nats"], d["flex"]), ("down", "up", "off"));
    }

    #[test]
    fn the_worst_finding_is_the_verdict() {
        let none = BTreeMap::new();
        assert_eq!(verdict(&[], &none, &[], None).0, "collecting");
        let fine = service("ok", vec![node("a", true, json!({}))]);
        assert_eq!(verdict(&[fine], &none, &[], None), ("ok", vec![]));
        let half = service(
            "warn",
            vec![node("a", true, json!({})), node("b", false, json!({}))],
        );
        let gone = service("down", vec![node("c", false, json!({}))]);
        let (status, issues) = verdict(
            &[half, gone],
            &BTreeMap::from([("nats", "down")]),
            &[],
            Some("backup_late"),
        );
        assert_eq!(status, "down");
        assert_eq!(
            issues.iter().map(|i| i.code).collect::<Vec<_>>(),
            [
                "service_down",
                "node_lost",
                "dependency_down",
                "backup_late"
            ]
        );
    }
}
