//! Choosing a node among the candidates of a request.

use std::{
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
    time::Duration,
};

use http::{HeaderMap, Method};

use crate::upstream::Upstream;

/// The request header carrying the lowest schema version a client wants.
pub const SCHEMA_VERSION_HEADER: &str = "x-contentera-schema-version";
/// The request header that makes a write safe to repeat (ADR-021).
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";

/// What the gateway knows about a request when it picks a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestInfo {
    pub method: Method,
    pub path: String,
    /// `X-Contentera-Schema-Version` of the request.
    pub min_schema_version: Option<i64>,
    /// The request carries an `Idempotency-Key`.
    pub idempotency_key: bool,
}

impl RequestInfo {
    pub fn new(method: Method, path: &str, headers: &HeaderMap) -> RequestInfo {
        RequestInfo {
            method,
            path: path.to_string(),
            min_schema_version: headers
                .get(SCHEMA_VERSION_HEADER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse().ok()),
            idempotency_key: headers
                .get(IDEMPOTENCY_KEY_HEADER)
                .is_some_and(|v| !v.is_empty()),
        }
    }
}

/// A node that may serve the request: ready, at an acceptable schema version
/// and not already tried for it.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    pub upstream: &'a Upstream,
    /// Requests in flight on the node, open streams included.
    pub in_flight: u64,
    pub version: i64,
}

/// A load balancing strategy. The gateway hands it the candidates (never
/// empty) and calls the hooks around every request it sends: `on_start` when
/// it is sent, `on_end` when the response is complete (a stream when it
/// closes) or the attempt failed (`status` `None`).
pub trait Balancer: Send + Sync + 'static {
    /// The index of the chosen candidate, `None` to refuse them all.
    fn pick(&self, candidates: &[Candidate<'_>], req: &RequestInfo) -> Option<usize>;

    fn on_start(&self, _upstream: &Upstream) {}

    fn on_end(&self, _upstream: &Upstream, _latency: Duration, _status: Option<u16>) {}
}

/// The default: the power of two choices over requests in flight. The first
/// choice comes round robin, the second at random among the others; the one
/// with fewer requests in flight wins, the round-robin one on a tie. Idle
/// nodes therefore share requests evenly, and a node that slows down (or
/// holds many open streams) gets fewer.
#[derive(Debug)]
pub struct P2c {
    next: AtomicUsize,
    seed: AtomicU64,
}

impl Default for P2c {
    fn default() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15);
        P2c::with_seed(seed)
    }
}

impl P2c {
    pub fn with_seed(seed: u64) -> P2c {
        P2c {
            next: AtomicUsize::new(0),
            seed: AtomicU64::new(seed | 1),
        }
    }

    /// splitmix64 over an atomic counter: cheap, lock-free, good enough to
    /// spread second choices.
    fn random(&self) -> u64 {
        let mut z = self
            .seed
            .fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed)
            .wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

impl Balancer for P2c {
    fn pick(&self, c: &[Candidate<'_>], _req: &RequestInfo) -> Option<usize> {
        match c.len() {
            0 => None,
            1 => Some(0),
            n => {
                let a = self.next.fetch_add(1, Ordering::Relaxed) % n;
                let b = (a + 1 + (self.random() % (n as u64 - 1)) as usize) % n;
                Some(if c[b].in_flight < c[a].in_flight {
                    b
                } else {
                    a
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;

    fn info() -> RequestInfo {
        RequestInfo::new(Method::GET, "/items/x", &HeaderMap::new())
    }

    #[test]
    fn request_info_reads_the_headers() {
        let mut h = HeaderMap::new();
        h.insert(SCHEMA_VERSION_HEADER, HeaderValue::from_static(" 12 "));
        h.insert("Idempotency-Key", HeaderValue::from_static("k1"));
        let r = RequestInfo::new(Method::POST, "/items/x", &h);
        assert_eq!(r.min_schema_version, Some(12));
        assert!(r.idempotency_key);
        h.insert(SCHEMA_VERSION_HEADER, HeaderValue::from_static("twelve"));
        h.insert("idempotency-key", HeaderValue::from_static(""));
        let r = RequestInfo::new(Method::POST, "/items/x", &h);
        assert_eq!(r.min_schema_version, None);
        assert!(!r.idempotency_key);
    }

    fn ups(n: usize) -> Vec<Upstream> {
        (0..n)
            .map(|i| Upstream::new(&format!("u{i}"), "api", "127.0.0.1:1"))
            .collect()
    }

    fn cands<'a>(ups: &'a [Upstream], in_flight: &[u64]) -> Vec<Candidate<'a>> {
        ups.iter()
            .zip(in_flight)
            .map(|(u, f)| Candidate {
                upstream: u,
                in_flight: *f,
                version: 1,
            })
            .collect()
    }

    #[test]
    fn idle_nodes_are_used_round_robin() {
        let b = P2c::with_seed(7);
        let u = ups(3);
        let c = cands(&u, &[0, 0, 0]);
        let picks: Vec<_> = (0..6).map(|_| b.pick(&c, &info()).unwrap()).collect();
        assert_eq!(picks, vec![0, 1, 2, 0, 1, 2]);
        assert_eq!(b.pick(&[], &info()), None);
        assert_eq!(b.pick(&c[..1], &info()), Some(0));
    }

    #[test]
    fn a_busy_node_gets_fewer_requests() {
        let b = P2c::with_seed(42);
        let u = ups(3);
        // node 1 holds 50 open streams
        let c = cands(&u, &[0, 50, 0]);
        let mut hits = [0usize; 3];
        for _ in 0..3000 {
            hits[b.pick(&c, &info()).unwrap()] += 1;
        }
        assert_eq!(
            hits[1], 0,
            "the busy node is never chosen over an idle one: {hits:?}"
        );
        assert!(hits[0] > 1000 && hits[2] > 1000, "{hits:?}");
    }

    #[test]
    fn the_second_choice_covers_every_other_node() {
        let b = P2c::with_seed(3);
        let u = ups(4);
        // the round-robin node is always the busiest, so the random second
        // choice decides; every other node must come up
        let mut seen = [false; 4];
        for i in 0..400 {
            let mut f = [1u64; 4];
            f[i % 4] = 9;
            let c = cands(&u, &f);
            seen[b.pick(&c, &info()).unwrap()] = true;
        }
        assert_eq!(seen, [true; 4]);
    }
}
