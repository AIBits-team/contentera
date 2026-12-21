//! The engine-independent gateway: everything a proxy engine asks while it
//! forwards a request. The engine (Pingora today, see `engine_pingora`) owns
//! sockets and bytes; this owns the decisions.

use std::{
    collections::BTreeMap,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use http::{HeaderMap, Method};
use serde_json::json;

use crate::{
    balancer::{Balancer, Candidate, P2c, RequestInfo, SCHEMA_VERSION_HEADER},
    config::GatewayConfig,
    pinning,
    retry::{Attempt, Failure, RetryPolicy},
    routing::RouteTable,
    upstream::{Health, Upstream},
};

/// The response header naming the node that served a request (only with
/// `expose_upstream`).
pub const UPSTREAM_HEADER: &str = "x-contentera-upstream";

/// A response the gateway gives itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    /// `Retry-After` seconds.
    pub retry_after: Option<u32>,
}

impl LocalResponse {
    fn json(status: u16, v: serde_json::Value) -> LocalResponse {
        LocalResponse {
            status,
            content_type: "application/json",
            body: v.to_string().into_bytes(),
            retry_after: None,
        }
    }

    /// The error format of the API: `{"error": {"code", "message"}}`.
    pub fn error(status: u16, code: &str, message: &str) -> LocalResponse {
        LocalResponse::json(status, json!({"error": {"code": code, "message": message}}))
    }
}

/// The node chosen for an attempt.
#[derive(Debug, Clone)]
pub struct Selected {
    pub upstream: Arc<Upstream>,
    pub addr: SocketAddr,
}

#[derive(Debug, Default)]
struct PoolCounters {
    /// Responses by status class 1xx..5xx; index 0: attempts without one.
    by_class: [AtomicU64; 6],
    retries: AtomicU64,
    no_upstream: AtomicU64,
}

pub struct Gateway {
    config: GatewayConfig,
    routes: RouteTable,
    pools: BTreeMap<String, Vec<Arc<Upstream>>>,
    balancer: Arc<dyn Balancer>,
    retry: RetryPolicy,
    counters: BTreeMap<String, PoolCounters>,
    draining: AtomicBool,
}

impl std::fmt::Debug for Gateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gateway")
            .field("pools", &self.pools)
            .finish_non_exhaustive()
    }
}

impl Gateway {
    pub fn new(config: GatewayConfig) -> Gateway {
        Gateway::with_balancer(config, Arc::new(P2c::default()))
    }

    pub fn with_balancer(config: GatewayConfig, balancer: Arc<dyn Balancer>) -> Gateway {
        let pools: BTreeMap<String, Vec<Arc<Upstream>>> = config
            .pools
            .iter()
            .map(|(pool, ups)| {
                let list = ups
                    .iter()
                    .map(|u| Arc::new(Upstream::new(&u.name, pool, &u.address)))
                    .collect();
                (pool.clone(), list)
            })
            .collect();
        let counters = pools
            .keys()
            .map(|k| (k.clone(), PoolCounters::default()))
            .collect();
        Gateway {
            routes: RouteTable::new(&config.routes, &config.default_pools),
            retry: RetryPolicy {
                max_attempts: config.max_attempts,
            },
            pools,
            balancer,
            counters,
            config,
            draining: AtomicBool::new(false),
        }
    }

    /// SIGTERM: `/ready` answers `503 draining` from now on; requests are
    /// still served.
    pub fn start_draining(&self) {
        self.draining.store(true, Ordering::Relaxed);
    }

    pub fn is_draining(&self) -> bool {
        self.draining.load(Ordering::Relaxed)
    }

    /// Attempts in flight on every node, open streams included.
    pub fn in_flight(&self) -> u64 {
        self.pools.values().flatten().map(|u| u.in_flight()).sum()
    }

    pub fn config(&self) -> &GatewayConfig {
        &self.config
    }

    /// Every node of every pool (the health poller's list).
    pub fn upstreams(&self) -> Vec<Arc<Upstream>> {
        self.pools.values().flatten().cloned().collect()
    }

    pub fn upstream(&self, name: &str) -> Option<&Arc<Upstream>> {
        self.pools.values().flatten().find(|u| u.name == name)
    }

    /// The gateway's own routes: `/health` (alive), `/ready` (some node is in
    /// rotation) and `/metrics`. They shadow the nodes' routes of the same
    /// name, which load balancers and scrapers reach on the nodes directly.
    pub fn local(&self, method: &Method, path: &str) -> Option<LocalResponse> {
        let path = path.split('?').next().unwrap_or(path);
        if !matches!(path, "/health" | "/ready" | "/metrics") {
            return None;
        }
        if !matches!(*method, Method::GET | Method::HEAD) {
            return Some(LocalResponse::error(
                405,
                "method_not_allowed",
                "only GET is allowed here",
            ));
        }
        Some(match path {
            "/health" => LocalResponse::json(200, json!({"status": "ok"})),
            "/ready" => self.ready(),
            _ => LocalResponse {
                status: 200,
                content_type: "text/plain; version=0.0.4",
                body: self.metrics().into_bytes(),
                retry_after: None,
            },
        })
    }

    fn ready(&self) -> LocalResponse {
        if self.is_draining() {
            return LocalResponse::json(503, json!({"status": "draining"}));
        }
        let mut pools = serde_json::Map::new();
        let mut any = false;
        for (name, ups) in &self.pools {
            let ready = ups.iter().filter(|u| u.ready_addr().is_some()).count();
            any |= ready > 0;
            pools.insert(name.clone(), json!({"ready": ready, "total": ups.len()}));
        }
        let status = if any { "ready" } else { "unavailable" };
        LocalResponse::json(
            if any { 200 } else { 503 },
            json!({"status": status, "pools": pools}),
        )
    }

    /// Choose the node for an attempt: the first pool of the route with a
    /// ready node, then the schema pin, then the balancer. Nodes in `tried`
    /// are avoided while another one is available. `Err` is the answer to
    /// give: `503 no_upstream`.
    pub fn select(&self, req: &RequestInfo, tried: &[String]) -> Result<Selected, LocalResponse> {
        let route = self.routes.pools_for(&req.path);
        for pool in route {
            let Some(ups) = self.pools.get(pool) else {
                continue;
            };
            let ready: Vec<(&Arc<Upstream>, SocketAddr, i64)> = ups
                .iter()
                .filter_map(|u| {
                    let addr = u.ready_addr()?;
                    Some((u, addr, u.version().unwrap_or_default()))
                })
                .collect();
            if ready.is_empty() {
                continue;
            }
            let fresh: Vec<_> = ready
                .iter()
                .filter(|(u, ..)| !tried.contains(&u.name))
                .copied()
                .collect();
            let pool_nodes = if fresh.is_empty() { ready } else { fresh };
            let versions: Vec<i64> = pool_nodes.iter().map(|(_, _, v)| *v).collect();
            let allowed =
                pinning::eligible(&versions, req.min_schema_version, self.config.pin_newest);
            let picked: Vec<_> = allowed.iter().map(|&i| pool_nodes[i]).collect();
            let cands: Vec<Candidate<'_>> = picked
                .iter()
                .map(|(u, _, v)| Candidate {
                    upstream: u,
                    in_flight: u.in_flight(),
                    version: *v,
                })
                .collect();
            if let Some(i) = self.balancer.pick(&cands, req) {
                let (u, addr, _) = picked[i];
                return Ok(Selected {
                    upstream: Arc::clone(u),
                    addr,
                });
            }
        }
        if let Some(c) = route.first().and_then(|p| self.counters.get(p)) {
            c.no_upstream.fetch_add(1, Ordering::Relaxed);
        }
        let mut r = LocalResponse::error(
            503,
            "no_upstream",
            &format!(
                "no node is ready to serve this route (pools: {})",
                route.join(", ")
            ),
        );
        r.retry_after = Some(1);
        Err(r)
    }

    /// An attempt is being sent: it counts as in flight until the returned
    /// guard is finished or dropped (at the end of the response body, so an
    /// open stream counts for as long as it is open).
    pub fn start(&self, sel: &Selected) -> InFlight {
        sel.upstream.inc();
        self.balancer.on_start(&sel.upstream);
        InFlight {
            upstream: Arc::clone(&sel.upstream),
            balancer: Arc::clone(&self.balancer),
            started: Instant::now(),
            done: false,
        }
    }

    /// No connection could be made: out of rotation until a probe brings it
    /// back.
    pub fn connect_failed(&self, up: &Upstream, why: &str) {
        up.connect_failures.fetch_add(1, Ordering::Relaxed);
        up.set_health(Health::Down(format!("proxy connect: {why}")));
    }

    /// Learn from a node's response headers (its schema version).
    pub fn observe_response(&self, up: &Upstream, headers: &HeaderMap) {
        if let Some(v) = headers
            .get(SCHEMA_VERSION_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok())
        {
            up.observe_version(v);
        }
    }

    pub fn should_retry(&self, req: &RequestInfo, failure: Failure, attempt: Attempt) -> bool {
        let yes = self.retry.should_retry(req, failure, attempt);
        if yes
            && let Some(c) = self
                .routes
                .pools_for(&req.path)
                .first()
                .and_then(|p| self.counters.get(p))
        {
            c.retries.fetch_add(1, Ordering::Relaxed);
        }
        yes
    }

    /// Count a finished request against the pool of the node that served it.
    pub fn record(&self, up: &Upstream, status: Option<u16>) {
        if let Some(c) = self.counters.get(&up.pool) {
            let i = status.map(|s| (s / 100).clamp(1, 5) as usize).unwrap_or(0);
            c.by_class[i].fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Prometheus text format.
    pub fn metrics(&self) -> String {
        use std::fmt::Write;
        let mut s = String::new();
        let esc = |v: &str| v.replace('\\', "\\\\").replace('"', "\\\"");
        let _ = writeln!(
            s,
            "# HELP contentera_gateway_upstream_ready Whether the node is in rotation.\n# TYPE contentera_gateway_upstream_ready gauge"
        );
        for u in self.upstreams() {
            let _ = writeln!(
                s,
                "contentera_gateway_upstream_ready{{pool=\"{}\",upstream=\"{}\",state=\"{}\"}} {}",
                esc(&u.pool),
                esc(&u.name),
                u.health().label(),
                u8::from(u.ready_addr().is_some())
            );
        }
        let gauge =
            |s: &mut String, name: &str, help: &str, f: &dyn Fn(&Upstream) -> Option<i64>| {
                let _ = writeln!(s, "# HELP {name} {help}\n# TYPE {name} gauge");
                for u in self.upstreams() {
                    if let Some(v) = f(&u) {
                        let _ = writeln!(
                            s,
                            "{name}{{pool=\"{}\",upstream=\"{}\"}} {v}",
                            esc(&u.pool),
                            esc(&u.name)
                        );
                    }
                }
            };
        gauge(
            &mut s,
            "contentera_gateway_upstream_in_flight",
            "Requests in flight on the node, open streams included.",
            &|u| Some(u.in_flight() as i64),
        );
        gauge(
            &mut s,
            "contentera_gateway_upstream_schema_version",
            "Last schema version seen on the node.",
            &|u| u.version(),
        );
        let _ = writeln!(
            s,
            "# HELP contentera_gateway_upstream_requests_total Attempts sent to the node.\n# TYPE contentera_gateway_upstream_requests_total counter"
        );
        for u in self.upstreams() {
            let _ = writeln!(
                s,
                "contentera_gateway_upstream_requests_total{{pool=\"{}\",upstream=\"{}\"}} {}",
                esc(&u.pool),
                esc(&u.name),
                u.requests.load(Ordering::Relaxed)
            );
        }
        let _ = writeln!(
            s,
            "# HELP contentera_gateway_upstream_connect_failures_total Connections to the node that failed while proxying.\n# TYPE contentera_gateway_upstream_connect_failures_total counter"
        );
        for u in self.upstreams() {
            let _ = writeln!(
                s,
                "contentera_gateway_upstream_connect_failures_total{{pool=\"{}\",upstream=\"{}\"}} {}",
                esc(&u.pool),
                esc(&u.name),
                u.connect_failures.load(Ordering::Relaxed)
            );
        }
        let _ = writeln!(
            s,
            "# HELP contentera_gateway_responses_total Finished requests by pool and status class (none: no response).\n# TYPE contentera_gateway_responses_total counter"
        );
        for (pool, c) in &self.counters {
            for (i, class) in ["none", "1xx", "2xx", "3xx", "4xx", "5xx"]
                .iter()
                .enumerate()
            {
                let _ = writeln!(
                    s,
                    "contentera_gateway_responses_total{{pool=\"{}\",class=\"{class}\"}} {}",
                    esc(pool),
                    c.by_class[i].load(Ordering::Relaxed)
                );
            }
        }
        for (name, help, f) in [
            (
                "contentera_gateway_retries_total",
                "Attempts repeated on another node.",
                (|c: &PoolCounters| c.retries.load(Ordering::Relaxed)) as fn(&PoolCounters) -> u64,
            ),
            (
                "contentera_gateway_no_upstream_total",
                "Requests refused because no node of the route was ready.",
                |c: &PoolCounters| c.no_upstream.load(Ordering::Relaxed),
            ),
        ] {
            let _ = writeln!(s, "# HELP {name} {help}\n# TYPE {name} counter");
            for (pool, c) in &self.counters {
                let _ = writeln!(s, "{name}{{pool=\"{}\"}} {}", esc(pool), f(c));
            }
        }
        s
    }
}

/// One attempt in flight. Finish it with the response status when the
/// response is complete; dropping it unfinished counts an attempt without a
/// response.
pub struct InFlight {
    upstream: Arc<Upstream>,
    balancer: Arc<dyn Balancer>,
    started: Instant,
    done: bool,
}

impl std::fmt::Debug for InFlight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InFlight")
            .field("upstream", &self.upstream.name)
            .finish_non_exhaustive()
    }
}

impl InFlight {
    pub fn upstream(&self) -> &Arc<Upstream> {
        &self.upstream
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn finish(mut self, status: Option<u16>) {
        self.end(status);
    }

    fn end(&mut self, status: Option<u16>) {
        if !self.done {
            self.done = true;
            self.upstream.dec();
            self.balancer
                .on_end(&self.upstream, self.started.elapsed(), status);
        }
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.end(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn gw(yaml: &str) -> Gateway {
        let cfg = GatewayConfig::from_yaml(yaml).unwrap();
        cfg.validate().unwrap();
        Gateway::with_balancer(cfg, Arc::new(P2c::with_seed(1)))
    }

    const CLUSTER: &str = "
pools:
  api: ['127.0.0.1:1001', '127.0.0.1:1002']
  mcp: ['127.0.0.1:2001']
  agent: ['127.0.0.1:3001']
  omni: ['127.0.0.1:4001']
";

    fn ready_all(g: &Gateway, version: i64) {
        for u in g.upstreams() {
            u.set_health(Health::Ready { version });
        }
    }

    fn get(path: &str) -> RequestInfo {
        RequestInfo::new(Method::GET, path, &HeaderMap::new())
    }

    fn pick(g: &Gateway, req: &RequestInfo) -> String {
        g.select(req, &[]).unwrap().upstream.name.clone()
    }

    #[test]
    fn routes_go_to_their_role() {
        let g = gw(CLUSTER);
        ready_all(&g, 1);
        assert_eq!(pick(&g, &get("/mcp")), "mcp-1");
        assert_eq!(pick(&g, &get("/mcp/t/content")), "mcp-1");
        assert_eq!(pick(&g, &get("/agents/me")), "agent-1");
        assert_eq!(pick(&g, &get("/omni/status")), "omni-1");
        assert!(pick(&g, &get("/items/post")).starts_with("api-"));
        assert!(pick(&g, &get("/agents/mine")).starts_with("api-"));
    }

    #[test]
    fn a_route_falls_back_to_its_next_pool_and_then_refuses() {
        let g = gw(CLUSTER);
        ready_all(&g, 1);
        g.upstream("mcp-1").unwrap().set_health(Health::Draining);
        assert_eq!(
            pick(&g, &get("/mcp")),
            "agent-1",
            "agent nodes serve /mcp too"
        );
        g.upstream("agent-1")
            .unwrap()
            .set_health(Health::Down("x".into()));
        let r = g.select(&get("/mcp"), &[]).unwrap_err();
        assert_eq!(r.status, 503);
        assert_eq!(r.retry_after, Some(1));
        assert!(String::from_utf8_lossy(&r.body).contains("no_upstream"));
        assert!(
            g.metrics()
                .contains("contentera_gateway_no_upstream_total{pool=\"mcp\"} 1")
        );
        // a route to a pool that is not configured at all
        let g = gw("pools: {api: ['127.0.0.1:1']}");
        ready_all(&g, 1);
        assert_eq!(g.select(&get("/omni"), &[]).unwrap_err().status, 503);
    }

    #[test]
    fn nodes_out_of_rotation_get_nothing() {
        let g = gw(CLUSTER);
        ready_all(&g, 1);
        let api2 = g.upstream("api-2").unwrap();
        for h in [
            Health::Draining,
            Health::Down("refused".into()),
            Health::Unready("503".into()),
            Health::Unknown,
        ] {
            api2.set_health(h);
            for _ in 0..10 {
                assert_eq!(pick(&g, &get("/items/a")), "api-1");
            }
        }
        // a failed connection removes the node at once
        api2.set_health(Health::Ready { version: 1 });
        g.connect_failed(api2, "refused");
        assert_eq!(api2.health().label(), "down");
        assert!(g.metrics().contains(
            "contentera_gateway_upstream_connect_failures_total{pool=\"api\",upstream=\"api-2\"} 1"
        ));
    }

    #[test]
    fn a_retry_avoids_the_node_already_tried_when_it_can() {
        let g = gw(CLUSTER);
        ready_all(&g, 1);
        for _ in 0..10 {
            let first = pick(&g, &get("/items/a"));
            let again = g
                .select(&get("/items/a"), std::slice::from_ref(&first))
                .unwrap();
            assert_ne!(again.upstream.name, first);
        }
        // a single node is tried again
        let again = g.select(&get("/mcp"), &["mcp-1".into()]).unwrap();
        assert_eq!(again.upstream.name, "mcp-1");
    }

    #[test]
    fn schema_pinning_through_select() {
        let g = gw("pools: {api: ['127.0.0.1:1', '127.0.0.1:2', '127.0.0.1:3']}");
        ready_all(&g, 4);
        // api-3 moved to v5 first (seen on a response): it alone serves
        g.observe_response(
            g.upstream("api-3").unwrap(),
            &HeaderMap::from_iter([(
                http::HeaderName::from_static(SCHEMA_VERSION_HEADER),
                http::HeaderValue::from_static("5"),
            )]),
        );
        for _ in 0..6 {
            assert_eq!(pick(&g, &get("/items/a")), "api-3");
        }
        // a client asking for v6, which nobody is known at: the newest
        let mut req = get("/items/a");
        req.min_schema_version = Some(6);
        assert_eq!(pick(&g, &req), "api-3");
        // the others catch up: everyone serves again
        g.upstream("api-1")
            .unwrap()
            .set_health(Health::Ready { version: 5 });
        g.upstream("api-2")
            .unwrap()
            .set_health(Health::Ready { version: 5 });
        let mut seen: Vec<String> = (0..6).map(|_| pick(&g, &get("/items/a"))).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 3);
    }

    #[derive(Default)]
    struct Recorder {
        events: Mutex<Vec<String>>,
    }

    impl Balancer for Recorder {
        fn pick(&self, c: &[Candidate<'_>], _r: &RequestInfo) -> Option<usize> {
            // the last candidate, to prove the gateway obeys the balancer
            Some(c.len() - 1)
        }
        fn on_start(&self, u: &Upstream) {
            self.events
                .lock()
                .unwrap()
                .push(format!("start {}", u.name));
        }
        fn on_end(&self, u: &Upstream, _l: Duration, status: Option<u16>) {
            self.events
                .lock()
                .unwrap()
                .push(format!("end {} {status:?}", u.name));
        }
    }

    #[test]
    fn a_custom_balancer_and_in_flight_accounting() {
        let rec = Arc::new(Recorder::default());
        let cfg = GatewayConfig::from_yaml("pools: {api: ['127.0.0.1:1', '127.0.0.1:2']}").unwrap();
        let g = Gateway::with_balancer(cfg, rec.clone());
        ready_all(&g, 1);
        let sel = g.select(&get("/x"), &[]).unwrap();
        assert_eq!(sel.upstream.name, "api-2");
        let a = g.start(&sel);
        let b = g.start(&sel);
        assert_eq!(
            sel.upstream.in_flight(),
            2,
            "an open stream is still in flight"
        );
        a.finish(Some(200));
        assert_eq!(sel.upstream.in_flight(), 1);
        drop(b);
        assert_eq!(sel.upstream.in_flight(), 0);
        assert_eq!(
            *rec.events.lock().unwrap(),
            vec![
                "start api-2",
                "start api-2",
                "end api-2 Some(200)",
                "end api-2 None"
            ]
        );
        g.record(&sel.upstream, Some(200));
        g.record(&sel.upstream, Some(503));
        g.record(&sel.upstream, None);
        let m = g.metrics();
        for line in [
            "contentera_gateway_responses_total{pool=\"api\",class=\"2xx\"} 1",
            "contentera_gateway_responses_total{pool=\"api\",class=\"5xx\"} 1",
            "contentera_gateway_responses_total{pool=\"api\",class=\"none\"} 1",
            "contentera_gateway_upstream_requests_total{pool=\"api\",upstream=\"api-2\"} 2",
            "contentera_gateway_upstream_in_flight{pool=\"api\",upstream=\"api-2\"} 0",
            "contentera_gateway_upstream_schema_version{pool=\"api\",upstream=\"api-1\"} 1",
            "contentera_gateway_upstream_ready{pool=\"api\",upstream=\"api-1\",state=\"ready\"} 1",
        ] {
            assert!(m.contains(line), "{line} missing in\n{m}");
        }
    }

    #[test]
    fn the_gateway_answers_health_ready_and_metrics_itself() {
        let g = gw(CLUSTER);
        assert!(g.local(&Method::GET, "/items/x").is_none());
        assert!(g.local(&Method::GET, "/healthz").is_none());
        let h = g.local(&Method::GET, "/health").unwrap();
        assert_eq!(h.status, 200);
        let r = g.local(&Method::GET, "/ready").unwrap();
        assert_eq!(r.status, 503, "nothing probed yet");
        g.upstream("mcp-1")
            .unwrap()
            .set_health(Health::Ready { version: 1 });
        let r = g.local(&Method::GET, "/ready?verbose").unwrap();
        assert_eq!(r.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(body["pools"]["mcp"], json!({"ready": 1, "total": 1}));
        assert_eq!(body["pools"]["api"], json!({"ready": 0, "total": 2}));
        let m = g.local(&Method::GET, "/metrics").unwrap();
        assert!(m.content_type.starts_with("text/plain"));
        assert_eq!(g.local(&Method::POST, "/health").unwrap().status, 405);
        g.start_draining();
        let r = g.local(&Method::GET, "/ready").unwrap();
        assert_eq!(
            (r.status, r.body.as_slice()),
            (503, &br#"{"status":"draining"}"#[..])
        );
    }

    #[test]
    fn retries_are_counted() {
        let g = gw(CLUSTER);
        let a = Attempt {
            made: 1,
            response_started: false,
            body_replayable: true,
        };
        assert!(g.should_retry(&get("/items/x"), Failure::AfterSend, a));
        let post = RequestInfo::new(Method::POST, "/items/x", &HeaderMap::new());
        assert!(!g.should_retry(&post, Failure::AfterSend, a));
        assert!(
            g.metrics()
                .contains("contentera_gateway_retries_total{pool=\"api\"} 1")
        );
    }
}
