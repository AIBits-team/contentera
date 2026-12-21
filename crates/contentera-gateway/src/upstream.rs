//! The upstream nodes and what the gateway knows about each one.

use std::{
    net::SocketAddr,
    sync::{
        Mutex,
        atomic::{AtomicI64, AtomicU64, Ordering},
    },
    time::Instant,
};

/// Why a node is or is not in rotation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Health {
    /// Not probed yet: out of rotation.
    Unknown,
    /// `/ready` answered 200 `{"status": "ready", "version": N}`.
    Ready { version: i64 },
    /// `/ready` answered 503 `{"status": "draining"}`: finishing its requests.
    Draining,
    /// `/ready` answered something else (database down, schema behind,
    /// starting), or did not answer in time.
    Unready(String),
    /// No connection could be made (probe or proxied request).
    Down(String),
}

impl Health {
    pub fn is_ready(&self) -> bool {
        matches!(self, Health::Ready { .. })
    }

    pub fn label(&self) -> &'static str {
        match self {
            Health::Unknown => "unknown",
            Health::Ready { .. } => "ready",
            Health::Draining => "draining",
            Health::Unready(_) => "unready",
            Health::Down(_) => "down",
        }
    }
}

#[derive(Debug)]
struct State {
    health: Health,
    /// Last schema version seen, from `/ready` or a response header.
    version: Option<i64>,
    /// Last address the name resolved to.
    addr: Option<SocketAddr>,
    since: Instant,
}

/// One node of a pool.
#[derive(Debug)]
pub struct Upstream {
    pub name: String,
    pub pool: String,
    /// `host:port` as configured.
    pub address: String,
    state: Mutex<State>,
    in_flight: AtomicI64,
    pub(crate) requests: AtomicU64,
    pub(crate) connect_failures: AtomicU64,
}

impl Upstream {
    pub fn new(name: &str, pool: &str, address: &str) -> Upstream {
        Upstream {
            name: name.to_string(),
            pool: pool.to_string(),
            address: address.to_string(),
            state: Mutex::new(State {
                health: Health::Unknown,
                version: None,
                addr: address.parse().ok(),
                since: Instant::now(),
            }),
            in_flight: AtomicI64::new(0),
            requests: AtomicU64::new(0),
            connect_failures: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn health(&self) -> Health {
        self.lock().health.clone()
    }

    /// In rotation, with the address to send to.
    pub fn ready_addr(&self) -> Option<SocketAddr> {
        let s = self.lock();
        if s.health.is_ready() { s.addr } else { None }
    }

    pub fn addr(&self) -> Option<SocketAddr> {
        self.lock().addr
    }

    pub fn set_addr(&self, addr: SocketAddr) {
        self.lock().addr = Some(addr);
    }

    pub fn version(&self) -> Option<i64> {
        self.lock().version
    }

    /// Since when the node is in its current health state.
    pub fn since(&self) -> Instant {
        self.lock().since
    }

    /// Record a probe result (or a failed connection). A ready node's
    /// version is taken as is (a restored database may be behind).
    pub fn set_health(&self, h: Health) {
        let mut s = self.lock();
        if let Health::Ready { version } = h {
            s.version = Some(version);
        }
        if s.health.label() != h.label() {
            s.since = Instant::now();
            tracing::info!(upstream = %self.name, pool = %self.pool, from = s.health.label(), to = h.label(), "upstream health changed");
        }
        s.health = h;
    }

    /// A version seen on a response: only ever moves forward between probes.
    pub fn observe_version(&self, v: i64) {
        let mut s = self.lock();
        if s.version.is_none_or(|cur| v > cur) {
            s.version = Some(v);
            if let Health::Ready { version } = &mut s.health {
                *version = v;
            }
        }
    }

    /// Requests sent and not finished, open streams included.
    pub fn in_flight(&self) -> u64 {
        self.in_flight.load(Ordering::Relaxed).max(0) as u64
    }

    pub(crate) fn inc(&self) {
        self.in_flight.fetch_add(1, Ordering::Relaxed);
        self.requests.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn dec(&self) {
        self.in_flight.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_and_versions() {
        let u = Upstream::new("api-1", "api", "127.0.0.1:1");
        assert_eq!(u.health(), Health::Unknown);
        assert!(u.ready_addr().is_none(), "not probed: out of rotation");
        u.set_health(Health::Ready { version: 3 });
        assert_eq!(u.ready_addr(), Some("127.0.0.1:1".parse().unwrap()));
        assert_eq!(u.version(), Some(3));
        u.observe_version(2);
        assert_eq!(u.version(), Some(3), "a response never moves it back");
        u.observe_version(5);
        assert_eq!(u.health(), Health::Ready { version: 5 });
        u.set_health(Health::Ready { version: 4 });
        assert_eq!(u.version(), Some(4), "the probe is the truth");
        u.set_health(Health::Draining);
        assert!(u.ready_addr().is_none());
        assert_eq!(u.version(), Some(4));
    }

    #[test]
    fn a_hostname_has_no_address_until_resolved() {
        let u = Upstream::new("a", "api", "api-1.svc:8080");
        u.set_health(Health::Ready { version: 1 });
        assert!(u.ready_addr().is_none());
        u.set_addr("10.0.0.1:8080".parse().unwrap());
        assert!(u.ready_addr().is_some());
    }
}
