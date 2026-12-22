//! What a request leaves behind: its count and duration per interface, a
//! trace id (`X-Trace-Id`) and, when it failed or was slow, one log line that
//! says where the time went.

use std::{
    cell::RefCell,
    future::Future,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use axum::{
    extract::{MatchedPath, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue},
    middleware::Next,
    response::Response,
};
use serde_json::{Map, Value, json};
use tracing::Instrument;

use crate::state::AppState;

/// The trace id of a request, on every response.
pub const TRACE_HEADER: &str = "x-trace-id";

/// Upper bounds of the duration buckets in milliseconds; one more bucket
/// holds everything slower.
pub const BUCKETS_MS: [f64; 11] = [
    5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0, 2500.0, 5000.0, 10_000.0,
];
const BUCKETS: usize = BUCKETS_MS.len() + 1;

/// Requests slower than this are logged as a warning.
const SLOW: Duration = Duration::from_secs(1);

/// What was called. `Tool` counts capability calls, which arrive inside `Mcp`
/// requests and are therefore never added to the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interface {
    Rest,
    Graphql,
    Soap,
    Mcp,
    Omni,
    Tool,
}

impl Interface {
    pub const ALL: [Interface; 6] = [
        Interface::Rest,
        Interface::Graphql,
        Interface::Soap,
        Interface::Mcp,
        Interface::Omni,
        Interface::Tool,
    ];

    /// The interfaces an HTTP request can arrive on.
    pub const HTTP: [Interface; 5] = [
        Interface::Rest,
        Interface::Graphql,
        Interface::Soap,
        Interface::Mcp,
        Interface::Omni,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Interface::Rest => "rest",
            Interface::Graphql => "graphql",
            Interface::Soap => "soap",
            Interface::Mcp => "mcp",
            Interface::Omni => "omni",
            Interface::Tool => "tool",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Interface::Rest => "REST",
            Interface::Graphql => "GraphQL",
            Interface::Soap => "SOAP",
            Interface::Mcp => "MCP",
            Interface::Omni => "Publishing",
            Interface::Tool => "Agent tools",
        }
    }

    /// `None`: a request that is not counted (probes, and the monitoring
    /// screens, whose polling would otherwise be most of a quiet site).
    fn of(path: &str) -> Option<Interface> {
        let first = path.trim_start_matches('/').split('/').next().unwrap_or("");
        match first {
            "health" | "ready" | "metrics" | "monitoring" => None,
            "graphql" => Some(Interface::Graphql),
            "soap" => Some(Interface::Soap),
            "mcp" => Some(Interface::Mcp),
            "omni" => Some(Interface::Omni),
            _ => Some(Interface::Rest),
        }
    }
}

/// How a call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    /// The caller's fault (4xx).
    Refused,
    /// The server's fault (5xx).
    Failed,
}

#[derive(Debug, Default)]
struct Series {
    count: AtomicU64,
    refused: AtomicU64,
    failed: AtomicU64,
    /// Sum of the durations in microseconds.
    micros: AtomicU64,
    buckets: [AtomicU64; BUCKETS],
}

/// Counts and durations per interface since the node started.
#[derive(Debug, Default)]
pub struct HttpStats([Series; Interface::ALL.len()]);

impl HttpStats {
    pub fn record(&self, i: Interface, outcome: Outcome, took: Duration) {
        let s = &self.0[i as usize];
        let ms = took.as_secs_f64() * 1000.0;
        let bucket = BUCKETS_MS.iter().position(|b| ms <= *b);
        s.count.fetch_add(1, Ordering::Relaxed);
        s.micros
            .fetch_add(took.as_micros() as u64, Ordering::Relaxed);
        s.buckets[bucket.unwrap_or(BUCKETS - 1)].fetch_add(1, Ordering::Relaxed);
        match outcome {
            Outcome::Ok => {}
            Outcome::Refused => {
                s.refused.fetch_add(1, Ordering::Relaxed);
            }
            Outcome::Failed => {
                s.failed.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Every counter under its sample key (`rest_n`, `rest_4xx`, `rest_5xx`,
    /// `rest_b0`...).
    pub(super) fn counters(&self) -> Vec<(String, u64)> {
        let mut out = Vec::new();
        for i in Interface::ALL {
            let (s, name) = (&self.0[i as usize], i.as_str());
            out.push((format!("{name}_n"), s.count.load(Ordering::Relaxed)));
            out.push((format!("{name}_4xx"), s.refused.load(Ordering::Relaxed)));
            out.push((format!("{name}_5xx"), s.failed.load(Ordering::Relaxed)));
            for (b, n) in s.buckets.iter().enumerate() {
                out.push((format!("{name}_b{b}"), n.load(Ordering::Relaxed)));
            }
        }
        out
    }

    /// The Prometheus series: `contentera_http_requests_total` and
    /// `contentera_http_request_duration_seconds` by interface, and the same
    /// pair for capability calls.
    pub fn prometheus(&self, out: &mut String, node: &str) {
        use std::fmt::Write;
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);
        for (prefix, noun, list) in [
            (
                "contentera_http_request",
                "HTTP requests",
                &Interface::HTTP[..],
            ),
            (
                "contentera_tool_call",
                "Capability calls",
                &[Interface::Tool][..],
            ),
        ] {
            let _ = write!(
                out,
                "# HELP {prefix}s_total {noun} this node answered, by outcome.\n# TYPE {prefix}s_total counter\n"
            );
            for i in list {
                let s = &self.0[*i as usize];
                let (n, refused, failed) = (get(&s.count), get(&s.refused), get(&s.failed));
                for (outcome, n) in [
                    ("ok", n.saturating_sub(refused + failed)),
                    ("refused", refused),
                    ("failed", failed),
                ] {
                    let _ = writeln!(
                        out,
                        "{prefix}s_total{{node=\"{node}\",interface=\"{}\",outcome=\"{outcome}\"}} {n}",
                        i.as_str()
                    );
                }
            }
            let name = format!("{prefix}_duration_seconds");
            let _ = write!(
                out,
                "# HELP {name} How long they took.\n# TYPE {name} histogram\n"
            );
            for i in list {
                let s = &self.0[*i as usize];
                let labels = format!("node=\"{node}\",interface=\"{}\"", i.as_str());
                let mut sum = 0;
                for (b, n) in s.buckets.iter().enumerate() {
                    sum += get(n);
                    let le = BUCKETS_MS
                        .get(b)
                        .map_or("+Inf".to_string(), |ms| (ms / 1000.0).to_string());
                    let _ = writeln!(out, "{name}_bucket{{{labels},le=\"{le}\"}} {sum}");
                }
                let _ = writeln!(
                    out,
                    "{name}_sum{{{labels}}} {}",
                    get(&s.micros) as f64 / 1e6
                );
                let _ = writeln!(out, "{name}_count{{{labels}}} {sum}");
            }
        }
    }
}

/// The error code of an [`crate::error::ApiError`] response, for the log line.
#[derive(Debug, Clone)]
pub struct ErrorCode(pub String);

tokio::task_local! {
    static PHASES: RefCell<Vec<(&'static str, Duration)>>;
}

/// Measure `fut` as the phase `name` of the request being served (just runs
/// it outside of one).
pub async fn phase<T>(name: &'static str, fut: impl Future<Output = T>) -> T {
    let started = Instant::now();
    let out = fut.await;
    let took = started.elapsed();
    let _ = PHASES.try_with(|p| {
        let mut p = p.borrow_mut();
        match p.iter_mut().find(|(n, _)| *n == name) {
            Some((_, d)) => *d += took,
            None => p.push((name, took)),
        }
    });
    out
}

/// The trace id of a W3C `traceparent` header (`00-<32 hex>-<16 hex>-<2 hex>`).
fn incoming_trace(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get("traceparent")?.to_str().ok()?;
    let id = raw.split('-').nth(1)?;
    let valid = id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && id.bytes().any(|b| b != b'0');
    valid.then(|| id.to_string())
}

fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 10_000.0).round() / 10.0
}

/// Middleware around everything else: gives the request its trace id, counts
/// it and logs it if it failed or was slow.
pub async fn observe(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let trace =
        incoming_trace(req.headers()).unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
    // The route, not the address: ids and query strings stay out of the log.
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map_or("(no such route)", |p| p.as_str());
    let route = route
        .strip_prefix("/api/")
        .map_or_else(|| route.to_string(), |rest| format!("/{rest}"));
    let method = req.method().clone();
    let interface = Interface::of(&route);
    let span = tracing::info_span!("request", trace_id = %trace);
    let started = Instant::now();
    let (mut resp, phases) = PHASES
        .scope(RefCell::default(), async move {
            let resp = next.run(req).await;
            (resp, PHASES.with(|p| p.take()))
        })
        .instrument(span.clone())
        .await;
    let took = started.elapsed();
    let status = resp.status();
    let code = resp
        .extensions()
        .get::<ErrorCode>()
        .map_or(String::new(), |c| c.0.to_string());
    let outcome = match status.as_u16() {
        // A feature that is not set up answers 503; that is no failure.
        500.. if code.ends_with("_disabled") => Outcome::Refused,
        500.. => Outcome::Failed,
        400.. => Outcome::Refused,
        _ => Outcome::Ok,
    };
    if let Some(i) = interface {
        st.metrics.http.record(i, outcome, took);
    }
    if route != "/ready" && (outcome != Outcome::Ok || took >= SLOW) {
        let mut spent = Map::new();
        for (name, d) in &phases {
            spent.insert((*name).into(), json!(ms(*d)));
        }
        let known: Duration = phases.iter().map(|(_, d)| *d).sum();
        spent.insert("work".into(), json!(ms(took.saturating_sub(known))));
        let (status, duration_ms) = (status.as_u16(), ms(took));
        let phases = Value::Object(spent);
        span.in_scope(|| match outcome {
            Outcome::Failed => {
                tracing::error!(%method, route, status, code, duration_ms, %phases, "request failed")
            }
            _ if took >= SLOW => {
                tracing::warn!(%method, route, status, code, duration_ms, %phases, "slow request")
            }
            _ => {
                tracing::info!(%method, route, status, code, duration_ms, %phases, "request refused")
            }
        });
    }
    if let Ok(v) = HeaderValue::from_str(&trace) {
        resp.headers_mut()
            .insert(HeaderName::from_static(TRACE_HEADER), v);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trace_id_is_taken_from_a_valid_traceparent_only() {
        let of = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert("traceparent", HeaderValue::from_str(v).unwrap());
            incoming_trace(&h)
        };
        let id = "4bf92f3577b34da6a3ce929d0e0e4736";
        assert_eq!(
            of(&format!("00-{id}-00f067aa0ba902b7-01")).as_deref(),
            Some(id)
        );
        for bad in [
            "",
            "00-short-00f067aa0ba902b7-01",
            "00-00000000000000000000000000000000-00f067aa0ba902b7-01",
            "00-4BF92F3577B34DA6A3CE929D0E0E4736-00f067aa0ba902b7-01",
        ] {
            assert_eq!(of(bad), None, "{bad}");
        }
    }

    #[test]
    fn requests_are_counted_by_interface_and_probes_are_not() {
        assert_eq!(Interface::of("/items/{collection}"), Some(Interface::Rest));
        assert_eq!(Interface::of("/mcp/d/{domain}"), Some(Interface::Mcp));
        assert_eq!(Interface::of("/metrics"), None);
        assert_eq!(Interface::of("/monitoring/health"), None);

        let s = HttpStats::default();
        s.record(Interface::Rest, Outcome::Ok, Duration::from_millis(3));
        s.record(Interface::Rest, Outcome::Failed, Duration::from_secs(60));
        let c: std::collections::HashMap<_, _> = s.counters().into_iter().collect();
        assert_eq!((c["rest_n"], c["rest_5xx"], c["rest_4xx"]), (2, 1, 0));
        assert_eq!((c["rest_b0"], c["rest_b11"]), (1, 1));
        let mut out = String::new();
        s.prometheus(&mut out, "n");
        for line in [
            r#"contentera_http_requests_total{node="n",interface="rest",outcome="ok"} 1"#,
            r#"contentera_http_request_duration_seconds_bucket{node="n",interface="rest",le="0.005"} 1"#,
            r#"contentera_http_request_duration_seconds_bucket{node="n",interface="rest",le="+Inf"} 2"#,
            r#"contentera_http_request_duration_seconds_count{node="n",interface="rest"} 2"#,
        ] {
            assert!(out.contains(line), "{line}\n{out}");
        }
    }

    #[tokio::test]
    async fn phases_add_up_inside_a_request_and_are_ignored_outside() {
        assert_eq!(phase("auth", async { 1 }).await, 1);
        let got = PHASES
            .scope(RefCell::default(), async {
                phase("auth", async {}).await;
                phase("auth", async {}).await;
                phase("schema", async {}).await;
                PHASES.with(|p| p.borrow().iter().map(|(n, _)| *n).collect::<Vec<_>>())
            })
            .await;
        assert_eq!(got, ["auth", "schema"]);
    }
}
