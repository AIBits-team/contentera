//! When a failed attempt may be repeated on another node.
//!
//! - A connection that could not be made never reached a node: always
//!   retryable.
//! - Once the request was sent, it may have been executed. It is repeated
//!   only when that is harmless: `GET`, `HEAD` and `OPTIONS`, or a request with
//!   an `Idempotency-Key` (the server answers a repeat from its record,
//!   ADR-021). Only while nothing of the response went to the client, and
//!   only if the engine still holds the whole request body.
//! - A response is never retried, whatever its status: a 5xx from a node is
//!   the node's answer (a `503 database_unavailable` would be the same on
//!   every node) and goes to the client, which knows best.

use http::Method;

use crate::balancer::RequestInfo;

/// How an attempt failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// No connection to the node.
    Connect,
    /// The connection broke or timed out after (part of) the request was sent
    /// and before the response began.
    AfterSend,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Attempts per request, the first one included.
    pub max_attempts: u32,
}

/// What the engine knows about the attempt that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt {
    /// Attempts made so far, the failed one included.
    pub made: u32,
    /// Part of the response already went to the client.
    pub response_started: bool,
    /// The engine can send the request body again.
    pub body_replayable: bool,
}

/// `GET`, `HEAD` and `OPTIONS`: no effect to repeat. (`PUT` and `DELETE` are
/// idempotent in HTTP but not in what a client may conclude from a repeat:
/// a repeated `DELETE` answers 404, so they need a key like any write.)
pub fn is_safe(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

impl RetryPolicy {
    pub fn should_retry(&self, req: &RequestInfo, failure: Failure, attempt: Attempt) -> bool {
        if attempt.made >= self.max_attempts || attempt.response_started {
            return false;
        }
        match failure {
            Failure::Connect => true,
            Failure::AfterSend => {
                attempt.body_replayable && (is_safe(&req.method) || req.idempotency_key)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderMap;

    fn req(method: Method, key: bool) -> RequestInfo {
        let mut r = RequestInfo::new(method, "/items/x", &HeaderMap::new());
        r.idempotency_key = key;
        r
    }

    const FIRST: Attempt = Attempt {
        made: 1,
        response_started: false,
        body_replayable: true,
    };

    #[test]
    fn a_connect_failure_is_always_retried() {
        let p = RetryPolicy { max_attempts: 3 };
        for m in [Method::GET, Method::POST, Method::PATCH, Method::DELETE] {
            assert!(p.should_retry(&req(m, false), Failure::Connect, FIRST));
        }
        let unreplayable = Attempt {
            body_replayable: false,
            ..FIRST
        };
        assert!(p.should_retry(&req(Method::POST, false), Failure::Connect, unreplayable));
    }

    #[test]
    fn after_send_only_safe_methods_or_keyed_requests() {
        let p = RetryPolicy { max_attempts: 3 };
        for m in [Method::GET, Method::HEAD, Method::OPTIONS] {
            assert!(p.should_retry(&req(m, false), Failure::AfterSend, FIRST));
        }
        for m in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert!(!p.should_retry(&req(m.clone(), false), Failure::AfterSend, FIRST));
            assert!(p.should_retry(&req(m, true), Failure::AfterSend, FIRST));
        }
        let truncated = Attempt {
            body_replayable: false,
            ..FIRST
        };
        assert!(!p.should_retry(&req(Method::POST, true), Failure::AfterSend, truncated));
    }

    #[test]
    fn the_budget_and_a_started_response_end_it() {
        let p = RetryPolicy { max_attempts: 2 };
        let get = req(Method::GET, false);
        assert!(p.should_retry(&get, Failure::Connect, FIRST));
        let second = Attempt { made: 2, ..FIRST };
        assert!(!p.should_retry(&get, Failure::Connect, second));
        let started = Attempt {
            response_started: true,
            ..FIRST
        };
        assert!(!p.should_retry(&get, Failure::AfterSend, started));
        assert!(!RetryPolicy { max_attempts: 1 }.should_retry(&get, Failure::Connect, FIRST));
    }
}
