//! The metrics people see, computed from the stored samples.
//!
//! A window is cut into equal buckets that end now. Counters are added up over
//! the nodes, latency percentiles come from the merged histograms (never from
//! an average of percentiles), and a bucket nobody measured is `null`, not
//! zero.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;
use sqlx::{PgConnection, Row};

use super::{
    CLUSTER,
    http::{BUCKETS_MS, Interface},
};

/// The periods the screens offer: name, seconds, number of buckets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub name: &'static str,
    pub secs: i64,
    pub buckets: usize,
}

pub const RANGES: [Range; 3] = [
    Range {
        name: "1h",
        secs: 3600,
        buckets: 30,
    },
    Range {
        name: "24h",
        secs: 86_400,
        buckets: 48,
    },
    Range {
        name: "7d",
        secs: 604_800,
        buckets: 42,
    },
];

impl Range {
    pub fn parse(raw: &str) -> Option<Range> {
        RANGES.into_iter().find(|r| r.name == raw)
    }
}

/// How a metric is computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Counter `{interface}{suffix}`, per minute.
    PerMinute(&'static str),
    /// 95th percentile of `{interface}_b*`.
    P95,
    /// Counters `{interface}{suffix}` as a share of `{interface}_n`.
    Percent(&'static [&'static str]),
    /// A plain counter, added up.
    Count(&'static str),
    /// A gauge, added up over the nodes.
    Gauge(&'static str),
    /// Database connections in use as a share of what the nodes may open.
    PoolUse,
}

/// One metric of the catalogue.
#[derive(Debug, Clone, Copy)]
pub struct Metric {
    pub id: &'static str,
    /// `speed`, `agents`, `data` or `publishing`.
    pub area: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// `per_minute`, `ms`, `percent`, `count` or `bytes`.
    pub unit: &'static str,
    kind: Kind,
    /// The interfaces it is about (none for plain counters and gauges).
    of: &'static [Interface],
}

const TOOL: &[Interface] = &[Interface::Tool];
const HTTP: &[Interface] = &Interface::HTTP;

pub const METRICS: [Metric; 15] = [
    Metric {
        id: "requests",
        area: "speed",
        label: "Requests",
        description: "Requests answered per minute",
        unit: "per_minute",
        kind: Kind::PerMinute("_n"),
        of: HTTP,
    },
    Metric {
        id: "latency_p95",
        area: "speed",
        label: "Response time",
        description: "95 of 100 requests were answered at least this fast",
        unit: "ms",
        kind: Kind::P95,
        of: HTTP,
    },
    Metric {
        id: "error_rate",
        area: "speed",
        label: "Error rate",
        description: "Share of requests the server failed to answer (5xx)",
        unit: "percent",
        kind: Kind::Percent(&["_5xx"]),
        of: HTTP,
    },
    Metric {
        id: "refused",
        area: "speed",
        label: "Refused requests",
        description: "Requests turned down per minute: not signed in, not allowed or not valid (4xx)",
        unit: "per_minute",
        kind: Kind::PerMinute("_4xx"),
        of: HTTP,
    },
    Metric {
        id: "tool_calls",
        area: "agents",
        label: "Tool calls",
        description: "Calls of an MCP tool per minute",
        unit: "per_minute",
        kind: Kind::PerMinute("_n"),
        of: TOOL,
    },
    Metric {
        id: "tool_latency_p95",
        area: "agents",
        label: "Tool response time",
        description: "95 of 100 tool calls finished at least this fast",
        unit: "ms",
        kind: Kind::P95,
        of: TOOL,
    },
    Metric {
        id: "tool_failures",
        area: "agents",
        label: "Tool calls that did not work",
        description: "Share of tool calls that were refused or failed",
        unit: "percent",
        kind: Kind::Percent(&["_4xx", "_5xx"]),
        of: TOOL,
    },
    Metric {
        id: "db_pool",
        area: "data",
        label: "Connection use",
        description: "Database connections in use, as a share of what the nodes may open",
        unit: "percent",
        kind: Kind::PoolUse,
        of: &[],
    },
    Metric {
        id: "db_connections",
        area: "data",
        label: "Database connections",
        description: "Connections open on the PostgreSQL server, from anything that uses it",
        unit: "count",
        kind: Kind::Gauge("g_pg_used"),
        of: &[],
    },
    Metric {
        id: "db_size",
        area: "data",
        label: "Database size",
        description: "Size of the main database on disk",
        unit: "bytes",
        kind: Kind::Gauge("g_pg_size"),
        of: &[],
    },
    Metric {
        id: "jobs",
        area: "data",
        label: "Open jobs",
        description: "Long jobs waiting for a worker or running",
        unit: "count",
        kind: Kind::Gauge("g_jobs"),
        of: &[],
    },
    Metric {
        id: "published",
        area: "publishing",
        label: "Published on schedule",
        description: "Items the scheduler published",
        unit: "count",
        kind: Kind::Count("published"),
        of: &[],
    },
    Metric {
        id: "deliveries_sent",
        area: "publishing",
        label: "Posts sent",
        description: "Posts a channel accepted",
        unit: "count",
        kind: Kind::Count("sent"),
        of: &[],
    },
    Metric {
        id: "deliveries_failed",
        area: "publishing",
        label: "Posts that failed",
        description: "Posts given up on after an error",
        unit: "count",
        kind: Kind::Count("unsent"),
        of: &[],
    },
    Metric {
        id: "deliveries_waiting",
        area: "publishing",
        label: "Posts waiting",
        description: "Posts waiting to be sent to a channel",
        unit: "count",
        kind: Kind::Gauge("g_waiting"),
        of: &[],
    },
];

pub fn find(id: &str) -> Option<&'static Metric> {
    METRICS.iter().find(|m| m.id == id)
}

/// A share or a percentile of fewer calls than this says nothing.
const ENOUGH_CALLS: f64 = 10.0;

/// What one node measured in one bucket.
#[derive(Debug, Clone, Default)]
struct Cell {
    secs: f64,
    numbers: HashMap<String, f64>,
}

/// One bucket (or several put together): the cells of its nodes.
#[derive(Debug, Clone, Default)]
pub struct Bucket(BTreeMap<String, Cell>);

impl Bucket {
    fn sum(&self, key: &str) -> f64 {
        self.0.values().filter_map(|c| c.numbers.get(key)).sum()
    }

    fn has(&self, key: &str) -> bool {
        self.0.values().any(|c| c.numbers.contains_key(key))
    }

    /// Whether a node (not the cluster pass) measured anything.
    fn measured(&self) -> bool {
        self.0.keys().any(|n| n != CLUSTER)
    }

    /// How many seconds were measured: the node that was there longest.
    fn secs(&self) -> f64 {
        self.0
            .iter()
            .filter(|(n, _)| *n != CLUSTER)
            .map(|(_, c)| c.secs)
            .fold(0.0, f64::max)
    }

    /// Several buckets as one. Counters add up; gauges keep the latest value.
    fn merge(all: &[Bucket]) -> Bucket {
        let mut out = Bucket::default();
        for (node, c) in all.iter().flat_map(|b| &b.0) {
            let o = out.0.entry(node.clone()).or_default();
            o.secs += c.secs;
            for (k, v) in &c.numbers {
                if k.starts_with("g_") {
                    o.numbers.insert(k.clone(), *v);
                } else {
                    *o.numbers.entry(k.clone()).or_default() += v;
                }
            }
        }
        out
    }

    fn calls(&self, of: &[Interface]) -> f64 {
        of.iter()
            .map(|i| self.sum(&format!("{}_n", i.as_str())))
            .sum()
    }

    fn value(&self, kind: Kind, of: &[Interface]) -> Option<f64> {
        let sum = |suffix: &str| -> f64 {
            of.iter()
                .map(|i| self.sum(&format!("{}{suffix}", i.as_str())))
                .sum()
        };
        match kind {
            Kind::PerMinute(suffix) => {
                let secs = self.secs();
                (secs > 0.0).then(|| sum(suffix) * 60.0 / secs)
            }
            Kind::Percent(suffixes) => {
                let calls = self.calls(of);
                (calls > 0.0).then(|| suffixes.iter().map(|s| sum(s)).sum::<f64>() * 100.0 / calls)
            }
            Kind::P95 => {
                let counts: Vec<f64> = (0..=BUCKETS_MS.len())
                    .map(|b| sum(&format!("_b{b}")))
                    .collect();
                quantile(&counts, 0.95)
            }
            Kind::Count(key) | Kind::Gauge(key) => self.has(key).then(|| self.sum(key)),
            Kind::PoolUse => {
                let max = self.sum("g_db_max");
                (max > 0.0).then(|| self.sum("g_db_used") * 100.0 / max)
            }
        }
    }
}

/// The `q` quantile in milliseconds of a histogram over [`BUCKETS_MS`],
/// interpolated inside its bucket. The open last bucket answers its lower
/// bound.
fn quantile(counts: &[f64], q: f64) -> Option<f64> {
    let total: f64 = counts.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let rank = total * q;
    let mut seen = 0.0;
    for (i, n) in counts.iter().enumerate() {
        if *n > 0.0 && seen + n >= rank {
            let low = if i == 0 { 0.0 } else { BUCKETS_MS[i - 1] };
            let Some(high) = BUCKETS_MS.get(i) else {
                return Some(low);
            };
            return Some(low + (high - low) * ((rank - seen) / n));
        }
        seen += n;
    }
    BUCKETS_MS.last().copied()
}

/// The last `secs` seconds in `buckets` equal parts, oldest first. `role`:
/// only the nodes of that role.
pub async fn load(
    conn: &mut PgConnection,
    secs: i64,
    buckets: usize,
    role: Option<&str>,
) -> Result<Vec<Bucket>, sqlx::Error> {
    let step = secs as f64 / buckets as f64;
    let mut out = vec![Bucket::default(); buckets];
    // The bucket of a sample, counted back from now.
    const ROWS: &str = "SELECT at, node_id, secs, metrics, \
             floor(extract(epoch FROM now() - at)::float8 / $2)::int AS back \
         FROM ochna_monitor_samples \
         WHERE at > now() - make_interval(secs => $1) AND at <= now() \
           AND ($3::text IS NULL OR role = $3)";
    let covered = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT back, node_id, sum(secs)::float8 AS secs FROM ({ROWS}) s GROUP BY 1, 2"
    )))
    .bind(secs as f64)
    .bind(step)
    .bind(role)
    .fetch_all(&mut *conn)
    .await?;
    let place = |back: i32| buckets.checked_sub(1 + back.max(0) as usize);
    for r in covered {
        if let Some(b) = place(r.get("back")) {
            out[b].0.entry(r.get("node_id")).or_default().secs = r.get("secs");
        }
    }
    let numbers = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT back, node_id, e.key AS key, \
                CASE WHEN e.key LIKE 'g\\_%' THEN (array_agg(e.value::float8 ORDER BY at DESC))[1] \
                     ELSE sum(e.value::float8) END AS n \
         FROM ({ROWS}) s, jsonb_each_text(metrics) e GROUP BY 1, 2, 3"
    )))
    .bind(secs as f64)
    .bind(step)
    .bind(role)
    .fetch_all(&mut *conn)
    .await?;
    for r in numbers {
        if let Some(b) = place(r.get("back")) {
            out[b]
                .0
                .entry(r.get("node_id"))
                .or_default()
                .numbers
                .insert(r.get("key"), r.get("n"));
        }
    }
    Ok(out)
}

/// One line of a chart.
#[derive(Debug, Serialize)]
pub struct Line {
    pub key: &'static str,
    pub label: &'static str,
    pub now: Option<f64>,
    pub points: Vec<Option<f64>>,
}

/// A metric over a period, next to the period before it.
#[derive(Debug, Serialize)]
pub struct Series {
    pub id: &'static str,
    pub area: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub unit: &'static str,
    /// Over the whole period (a gauge: its latest value).
    pub now: Option<f64>,
    pub before: Option<f64>,
    pub points: Vec<Option<f64>>,
    pub previous: Vec<Option<f64>>,
    /// The same per interface, for those that had traffic.
    pub lines: Vec<Line>,
}

fn round(v: f64) -> f64 {
    // An empty sum is -0.0; adding zero makes it 0.
    (v * 100.0).round() / 100.0 + 0.0
}

impl Metric {
    /// `buckets` holds the period and, before it, one of the same length.
    pub fn series(&self, buckets: &[Bucket]) -> Series {
        let (before, now) = buckets.split_at(buckets.len() / 2);
        let points = |part: &[Bucket], of: &[Interface]| -> Vec<Option<f64>> {
            part.iter()
                .map(|b| b.value(self.kind, of).map(round))
                .collect()
        };
        let (all_now, all_before) = (Bucket::merge(now), Bucket::merge(before));
        let mut lines = Vec::new();
        if self.of.len() > 1 {
            for i in self.of {
                let one = std::slice::from_ref(i);
                if all_now.calls(one) > 0.0 {
                    lines.push(Line {
                        key: i.as_str(),
                        label: i.label(),
                        now: all_now.value(self.kind, one).map(round),
                        points: points(now, one),
                    });
                }
            }
        }
        Series {
            id: self.id,
            area: self.area,
            label: self.label,
            description: self.description,
            unit: self.unit,
            now: all_now.value(self.kind, self.of).map(round),
            before: all_before.value(self.kind, self.of).map(round),
            points: points(now, self.of),
            previous: points(before, self.of),
            lines,
        }
    }

    /// The value over everything in `buckets`.
    pub fn over(&self, buckets: &[Bucket]) -> Option<f64> {
        Bucket::merge(buckets).value(self.kind, self.of).map(round)
    }

    /// The value an alert compares over `window`. `Err(())`: nothing was
    /// measured, so nothing can be said; `Ok(None)`: too few calls to judge.
    pub(super) fn judge(&self, window: &Bucket) -> Result<Option<f64>, ()> {
        if !window.measured() {
            return Err(());
        }
        if matches!(self.kind, Kind::P95 | Kind::Percent(_)) && window.calls(self.of) < ENOUGH_CALLS
        {
            return Ok(None);
        }
        Ok(window.value(self.kind, self.of).map(round))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node, the seconds it measured and its counters.
    type Node<'a> = (&'a str, f64, &'a [(&'a str, f64)]);

    fn bucket(nodes: &[Node]) -> Bucket {
        Bucket(
            nodes
                .iter()
                .map(|(n, secs, numbers)| {
                    (
                        n.to_string(),
                        Cell {
                            secs: *secs,
                            numbers: numbers.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
                        },
                    )
                })
                .collect(),
        )
    }

    #[test]
    fn percentiles_are_interpolated_inside_their_bucket() {
        assert_eq!(quantile(&[0.0; 12], 0.95), None);
        // 100 calls of up to 5 ms: the 95th is at 4.75 ms
        let mut c = [0.0; 12];
        c[0] = 100.0;
        assert_eq!(quantile(&c, 0.95), Some(4.75));
        // 10 slow ones move it into 250-500 ms
        c[0] = 90.0;
        c[6] = 10.0;
        assert_eq!(quantile(&c, 0.95), Some(375.0));
        let mut c = [0.0; 12];
        c[11] = 1.0;
        assert_eq!(quantile(&c, 0.95), Some(10_000.0));
    }

    #[test]
    fn nodes_add_up_and_gaps_stay_gaps() {
        let requests = find("requests").unwrap();
        let errors = find("error_rate").unwrap();
        let now = bucket(&[
            ("a", 120.0, &[("rest_n", 100.0), ("rest_5xx", 5.0)]),
            ("b", 60.0, &[("mcp_n", 20.0), ("tool_n", 50.0)]),
        ]);
        let s = requests.series(&[Bucket::default(), now.clone()]);
        // 120 requests in the two minutes node a was there; tool calls are
        // inside the MCP requests and not counted again
        assert_eq!((s.now, s.before), (Some(60.0), None));
        assert_eq!(
            (&s.points[..], &s.previous[..]),
            (&[Some(60.0)][..], &[None][..])
        );
        assert_eq!(
            s.lines.iter().map(|l| (l.key, l.now)).collect::<Vec<_>>(),
            [("rest", Some(50.0)), ("mcp", Some(10.0))]
        );
        assert_eq!(errors.over(&[now]), Some(4.17));
    }

    #[test]
    fn gauges_show_the_latest_value() {
        let size = find("db_size").unwrap();
        let at = |n: f64| bucket(&[(CLUSTER, 60.0, &[("g_pg_size", n)])]);
        let s = size.series(&[at(1.0), at(2.0), at(3.0), Bucket::default()]);
        assert_eq!((s.before, s.now), (Some(2.0), Some(3.0)));
        assert_eq!(s.points, [Some(3.0), None]);
    }

    #[test]
    fn nothing_is_not_minus_nothing() {
        assert!(round(-0.0).is_sign_positive());
    }

    #[test]
    fn a_handful_of_calls_is_not_judged() {
        let errors = find("error_rate").unwrap();
        assert_eq!(errors.judge(&bucket(&[(CLUSTER, 60.0, &[])])), Err(()));
        let one = bucket(&[("a", 60.0, &[("rest_n", 1.0), ("rest_5xx", 1.0)])]);
        assert_eq!(errors.judge(&one), Ok(None));
        let many = bucket(&[("a", 60.0, &[("rest_n", 10.0), ("rest_5xx", 1.0)])]);
        assert_eq!(errors.judge(&many), Ok(Some(10.0)));
    }

    #[test]
    fn metric_ids_are_unique() {
        let ids: std::collections::BTreeSet<_> = METRICS.iter().map(|m| m.id).collect();
        assert_eq!(ids.len(), METRICS.len());
    }
}
