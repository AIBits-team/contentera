//! `Idempotency-Key` on writes (ADR-021): a client that retries a `POST`,
//! `PUT`, `PATCH` or `DELETE` with the same key gets the first answer again
//! instead of a second write.
//!
//! The key is an HTTP header, so it works the same for REST, GraphQL
//! (`POST /graphql`) and SOAP (`POST /soap`): it covers the whole HTTP
//! request, whatever operations its body holds. The record lives in the main
//! database ([`contentera_db::idempotency`]); its scope is the caller, the
//! method, the path and the key; the fingerprint is the query string, the
//! content type and the body.
//!
//! Exactly once across crashes: every write path marks the claim inside its
//! own transaction ([`mark_committed`]), so "this key's write committed" is
//! known exactly; a retry may take over a claim whose holder vanished only
//! when nothing of it committed, and the old holder can then no longer
//! commit (the marker checks the claim's token).

use std::time::Duration;

use axum::{
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use contentera_auth::Accountability;
use contentera_core::{Error, Result};
use contentera_db::idempotency::{
    self as store, Begin, Effect, Finished, Keyed, MarkError, Outcome, Settings, Stored,
};
use serde_json::{Value, json};

use crate::{error::ApiError, extract::authenticate, state::AppState};

/// The request header.
pub const HEADER: &str = "idempotency-key";
/// Set (`true`) on a response that is a replay of a stored one.
pub const REPLAYED: &str = "idempotent-replayed";

/// Default seconds between purges of expired records.
pub const DEFAULT_PURGE_INTERVAL: Duration = Duration::from_secs(300);
/// Most records one purge statement deletes; a purge runs at most
/// [`PURGE_ROUNDS`] of them, so a backlog is worked off over several passes.
const PURGE_BATCH: i64 = 1000;
const PURGE_ROUNDS: usize = 20;
/// Bound of each statement of the middleware (it runs outside the request
/// timeout so that it sees the timeout's answer).
const STORE_BOUND: Duration = Duration::from_secs(5);

/// Headers of a response that are stored and replayed with it.
const KEPT_HEADERS: [HeaderName; 4] = [
    header::CONTENT_TYPE,
    header::LOCATION,
    header::ETAG,
    header::LAST_MODIFIED,
];

/// `CONTENTERA_IDEMPOTENCY_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdempotencyOptions {
    /// How long a result is kept (`CONTENTERA_IDEMPOTENCY_TTL_SECS`, 86400).
    pub ttl: Duration,
    /// How long a claim lasts before a retry may take over a request that
    /// vanished without committing anything
    /// (`CONTENTERA_IDEMPOTENCY_LEASE_SECS`; default: the request timeout plus
    /// 5 s, or 60 s without a request timeout).
    pub lease: Option<Duration>,
    /// Time between purges of expired records
    /// (`CONTENTERA_IDEMPOTENCY_PURGE_SECS`, 300; `None`/0: this node does not
    /// purge).
    pub purge_interval: Option<Duration>,
}

impl Default for IdempotencyOptions {
    fn default() -> Self {
        IdempotencyOptions {
            ttl: store::DEFAULT_TTL,
            lease: None,
            purge_interval: Some(DEFAULT_PURGE_INTERVAL),
        }
    }
}

impl IdempotencyOptions {
    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>) -> Result<Self> {
        let number = |key: &str| -> Result<Option<u64>> {
            match get(key).filter(|s| !s.trim().is_empty()) {
                None => Ok(None),
                Some(raw) => raw.trim().parse::<u64>().map(Some).map_err(|_| {
                    Error::Config(format!("{key} must be a number of seconds, got '{raw}'"))
                }),
            }
        };
        let positive = |key: &str| -> Result<Option<Duration>> {
            match number(key)? {
                Some(0) => Err(Error::Config(format!("{key} must be at least 1"))),
                other => Ok(other.map(Duration::from_secs)),
            }
        };
        let defaults = IdempotencyOptions::default();
        Ok(IdempotencyOptions {
            ttl: positive("CONTENTERA_IDEMPOTENCY_TTL_SECS")?.unwrap_or(defaults.ttl),
            lease: positive("CONTENTERA_IDEMPOTENCY_LEASE_SECS")?,
            purge_interval: match number("CONTENTERA_IDEMPOTENCY_PURGE_SECS")? {
                None => defaults.purge_interval,
                Some(0) => None,
                Some(s) => Some(Duration::from_secs(s)),
            },
        })
    }

    /// The store settings for a node whose request timeout is `timeout`.
    pub fn settings(&self, timeout: Duration) -> Settings {
        let lease = self.lease.unwrap_or(if timeout.is_zero() {
            Duration::from_secs(60)
        } else {
            timeout + Duration::from_secs(5)
        });
        Settings {
            ttl: self.ttl,
            lease,
        }
    }
}

/// What the middleware needs (in [`AppState`]).
#[derive(Debug, Clone, Copy)]
pub struct Runtime {
    pub settings: Settings,
    /// Largest request body (the body is buffered to fingerprint it).
    pub body_limit: usize,
}

impl Default for Runtime {
    fn default() -> Self {
        Runtime {
            settings: Settings::default(),
            body_limit: crate::config::DEFAULT_BODY_LIMIT_BYTES,
        }
    }
}

/// Routes that ignore the header: credential exchanges and responses that
/// carry a secret (which must not be stored), and the MCP stream (JSON-RPC
/// has its own request ids; its writes are change sets).
fn ignored(path: &str) -> bool {
    path.starts_with("/auth/")
        || path == "/mcp"
        || path.starts_with("/mcp/")
        || path == "/tokens"
        || (path.starts_with("/agents/") && path.contains("/tokens"))
}

/// Routes whose every write marks the claim in its own transaction (items,
/// schema changes and change sets: the writes recorded in the activity log).
/// Other routes (users, roles, agents, omni) are claimed as
/// [`Effect::Possible`] from the start: a retry after a crash answers
/// "outcome unknown" instead of running them again.
fn marks_itself(path: &str) -> bool {
    path.starts_with("/items/")
        || path.starts_with("/schema/")
        || path == "/graphql"
        || path == "/soap"
        || path == "/change-sets"
        || path.starts_with("/change-sets/")
}

fn principal(who: &Accountability) -> String {
    match who.agent_id {
        Some(a) => format!("agent:{a}"),
        None if who.is_anonymous() => "anonymous".to_string(),
        None => format!("user:{}", who.user_id),
    }
}

/// The key from the header values: one value, a token or a quoted string
/// (the draft's structured-field form), 1 to 255 visible ASCII characters.
fn parse_key(values: &[&HeaderValue]) -> std::result::Result<String, ApiError> {
    let bad = |m: &str| ApiError::http(StatusCode::BAD_REQUEST, "invalid_idempotency_key", m);
    let [value] = values else {
        return Err(bad("send one Idempotency-Key header"));
    };
    let raw = value
        .to_str()
        .map_err(|_| bad("Idempotency-Key must be visible ASCII"))?
        .trim();
    let key = match raw.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        Some(inner) => inner,
        None => raw,
    };
    if !store::valid_key(key) {
        return Err(bad(&format!(
            "Idempotency-Key must be 1 to {} visible ASCII characters without spaces",
            store::MAX_KEY_LEN
        )));
    }
    Ok(key.to_string())
}

fn db_failure(e: &sqlx::Error) -> Response {
    if contentera_db::is_unavailable(e) {
        crate::error::unavailable_response(e)
    } else {
        ApiError::internal(format!("idempotency record: {e}")).into_response()
    }
}

fn unavailable() -> Response {
    crate::error::unavailable_response(&sqlx::Error::PoolTimedOut)
}

fn lost(effect: Effect) -> Response {
    let applied = match effect {
        Effect::Committed => json!(true),
        _ => json!("unknown"),
    };
    ApiError::http(
        StatusCode::CONFLICT,
        "idempotency_outcome_lost",
        "a request with this Idempotency-Key was executed but its response was not recorded \
         (the node failed or the request timed out); read the resource to see its state",
    )
    .with_details(json!({ "applied": applied }))
    .into_response()
}

fn in_flight() -> Response {
    let mut r = ApiError::http(
        StatusCode::CONFLICT,
        "idempotency_key_in_use",
        "a request with this Idempotency-Key is still being processed; retry later",
    )
    .into_response();
    r.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
    r
}

fn replay(s: Stored) -> Response {
    let mut r = Response::new(Body::from(s.body));
    *r.status_mut() = StatusCode::from_u16(s.status).unwrap_or(StatusCode::OK);
    for (k, v) in s.headers {
        if let (Ok(k), Ok(v)) = (HeaderName::try_from(k), HeaderValue::try_from(v)) {
            r.headers_mut().insert(k, v);
        }
    }
    r.headers_mut()
        .insert(REPLAYED, HeaderValue::from_static("true"));
    r
}

/// The status a SOAP fault carries in its detail (`<o:status>404</o:status>`):
/// SOAP 1.1 answers every fault with HTTP 500.
fn soap_fault_status(body: &[u8]) -> Option<u16> {
    let text = std::str::from_utf8(body).ok()?;
    if !text.contains("Fault>") {
        return None;
    }
    let at = text.find("status>")? + "status>".len();
    let digits: String = text[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// A response the client should retry (with the same key): nothing is
/// stored for it when nothing committed. GraphQL answers `200` with the error
/// in `errors[].extensions.status`; a SOAP fault carries it in its detail.
fn transient(status: StatusCode, path: &str, body: &[u8]) -> bool {
    let code = match (path, soap_fault_status(body)) {
        ("/soap", Some(s)) => s,
        _ => status.as_u16(),
    };
    if code >= 500 || code == 429 {
        return true;
    }
    if path == "/graphql" && status == StatusCode::OK {
        let Ok(v) = serde_json::from_slice::<Value>(body) else {
            return false;
        };
        return v["errors"].as_array().is_some_and(|errs| {
            errs.iter().any(|e| {
                e["extensions"]["status"]
                    .as_i64()
                    .is_some_and(|s| s >= 500 || s == 429)
            })
        });
    }
    false
}

/// The middleware. Runs outside the request timeout (it sees the `504`), and
/// executes the request in a task of its own so that a client that hangs up
/// does not cancel it halfway: the result is still recorded for its retry.
pub async fn middleware(State(st): State<AppState>, req: Request, next: Next) -> Response {
    if !matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return next.run(req).await;
    }
    let values: Vec<&HeaderValue> = req.headers().get_all(HEADER).iter().collect();
    if values.is_empty() || ignored(req.uri().path()) {
        return next.run(req).await;
    }
    let key = match parse_key(&values) {
        Ok(k) => k,
        Err(e) => return e.into_response(),
    };
    let (parts, body) = req.into_parts();
    let who = match authenticate(&parts, &st).await {
        Ok(who) => who,
        Err(e) => {
            let refused = e.into_response();
            // The caller could not be checked (the database is unreachable,
            // say): the request must not run unkeyed, or a retry would
            // execute it a second time.
            if refused.status().is_server_error() {
                return refused;
            }
            // A caller who cannot be authenticated gets the handler's own
            // answer (401, or 404 for an unknown route).
            return next.run(Request::from_parts(parts, body)).await;
        }
    };
    // The body is buffered to fingerprint it, up to the limit of the route
    // (SOAP has its own, `CONTENTERA_SOAP_MAX_BODY_BYTES`).
    let limit = if parts.uri.path() == "/soap" {
        st.soap.config.limits.max_body_bytes
    } else {
        st.idempotency.body_limit
    };
    let bytes = match to_bytes(body, limit).await {
        Ok(b) => b,
        Err(_) => {
            return ApiError::http(
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "request body is too large",
            )
            .into_response();
        }
    };
    let path = parts.uri.path().to_string();
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let principal = principal(&who);
    let method = parts.method.as_str().to_string();
    let keyed = Keyed {
        principal: &principal,
        method: &method,
        path: &path,
        key: &key,
        fingerprint: store::fingerprint(parts.uri.query().unwrap_or(""), content_type, &bytes),
    };
    let initial = if marks_itself(&path) {
        Effect::None
    } else {
        Effect::Possible
    };
    let pool = st.schema.pool().clone();
    let begun = tokio::time::timeout(
        STORE_BOUND,
        store::begin(&pool, &keyed, st.idempotency.settings, initial),
    )
    .await;
    let claim = match begun {
        Err(_) => return unavailable(),
        Ok(Err(e)) => return db_failure(&e),
        Ok(Ok(Begin::Claimed(c))) => c,
        Ok(Ok(Begin::Mismatch)) => {
            return ApiError::http(
                StatusCode::UNPROCESSABLE_ENTITY,
                "idempotency_key_reused",
                "this Idempotency-Key was already used for a different request",
            )
            .into_response();
        }
        Ok(Ok(Begin::InFlight)) => return in_flight(),
        Ok(Ok(Begin::Replay(s))) => return replay(s),
        Ok(Ok(Begin::Lost(effect))) => return lost(effect),
    };
    let req = Request::from_parts(parts, Body::from(bytes));
    let run = async move {
        let resp = store::with_claim(claim.clone(), next.run(req)).await;
        let (head, body) = resp.into_parts();
        let body = match to_bytes(body, usize::MAX).await {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(error = %e, "could not read a keyed response");
                let _ = store::finish(&pool, &claim, Outcome::Transient).await;
                return ApiError::internal(format!("keyed response body: {e}")).into_response();
            }
        };
        let outcome = if transient(head.status, &path, &body) {
            Outcome::Transient
        } else {
            Outcome::Store(Stored {
                status: head.status.as_u16(),
                headers: KEPT_HEADERS
                    .iter()
                    .filter_map(|h| {
                        let v = head.headers.get(h)?.to_str().ok()?;
                        Some((h.as_str().to_string(), v.to_string()))
                    })
                    .collect(),
                body: body.to_vec(),
            })
        };
        match tokio::time::timeout(STORE_BOUND, store::finish(&pool, &claim, outcome)).await {
            Ok(Ok(Finished::NotOurs)) => {
                tracing::warn!(
                    path,
                    "idempotency claim was taken over; response not recorded"
                )
            }
            Ok(Ok(_)) => {}
            // The claim stays in flight until its lease ends; a retry then
            // re-runs the request only if nothing of it committed.
            Ok(Err(e)) => tracing::warn!(error = %e, "could not record a keyed response"),
            Err(_) => tracing::warn!("recording a keyed response timed out"),
        }
        Response::from_parts(head, Body::from(body))
    };
    match tokio::spawn(run).await {
        Ok(r) => r,
        Err(e) => ApiError::internal(format!("keyed request task: {e}")).into_response(),
    }
}

// ---------------------------------------------------------------- markers

/// The answer for a request whose claim was taken over while it ran.
pub fn superseded() -> ApiError {
    ApiError::http(
        StatusCode::CONFLICT,
        "idempotency_key_in_use",
        "this request's Idempotency-Key was taken over by a retry; it was not applied",
    )
}

fn mark_error(e: MarkError) -> ApiError {
    match e {
        MarkError::Superseded => superseded(),
        MarkError::Database(e) => ApiError::Query(contentera_query::QueryError::from(e)),
    }
}

/// Inside a write's transaction: the keyed request's write commits with it.
pub async fn mark_committed(conn: &mut sqlx::PgConnection) -> std::result::Result<(), ApiError> {
    store::mark_committed(conn).await.map_err(mark_error)
}

/// Before a write outside the main database (flex): it may take effect.
pub async fn mark_possible(pool: &sqlx::PgPool) -> std::result::Result<(), ApiError> {
    store::mark_possible(pool).await.map_err(mark_error)
}

/// [`mark_committed`] for the schema layer's error type.
pub async fn mark_committed_core(conn: &mut sqlx::PgConnection) -> Result<()> {
    store::mark_committed(conn).await.map_err(|e| match e {
        MarkError::Superseded => Error::Conflict(e.to_string()),
        MarkError::Database(d) => Error::from(d),
    })
}

/// Delete expired records, at most [`PURGE_ROUNDS`] batches per call.
pub async fn purge(pool: &sqlx::PgPool) -> std::result::Result<u64, sqlx::Error> {
    let mut total = 0;
    for _ in 0..PURGE_ROUNDS {
        let n = store::purge_expired(pool, PURGE_BATCH).await?;
        total += n;
        if n < PURGE_BATCH as u64 {
            break;
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_parsed_bare_or_quoted() {
        let v = HeaderValue::from_static("abc-123");
        assert_eq!(parse_key(&[&v]).unwrap(), "abc-123");
        let q = HeaderValue::from_static("\"abc-123\"");
        assert_eq!(parse_key(&[&q]).unwrap(), "abc-123");
        assert!(parse_key(&[&v, &q]).is_err());
        let long = HeaderValue::from_str(&"k".repeat(256)).unwrap();
        assert!(parse_key(&[&long]).is_err());
        let empty = HeaderValue::from_static("\"\"");
        assert!(parse_key(&[&empty]).is_err());
    }

    #[test]
    fn route_classes() {
        assert!(ignored("/auth/login"));
        assert!(ignored("/tokens"));
        assert!(ignored("/agents/1/tokens"));
        assert!(ignored("/mcp"));
        assert!(!ignored("/items/posts"));
        assert!(marks_itself("/items/posts/1"));
        assert!(marks_itself("/graphql"));
        assert!(marks_itself("/soap"));
        assert!(marks_itself("/change-sets/1/approve"));
        assert!(!marks_itself("/users"));
        assert!(!marks_itself("/omni/posts"));
    }

    #[test]
    fn transient_answers() {
        assert!(transient(StatusCode::SERVICE_UNAVAILABLE, "/items/a", b""));
        assert!(transient(StatusCode::TOO_MANY_REQUESTS, "/items/a", b""));
        assert!(!transient(StatusCode::NOT_FOUND, "/items/a", b""));
        let gql = br#"{"data":null,"errors":[{"message":"x","extensions":{"code":"database_unavailable","status":503}}]}"#;
        assert!(transient(StatusCode::OK, "/graphql", gql));
        let gql_ok = br#"{"data":{"x":1},"errors":[{"message":"x","extensions":{"status":422}}]}"#;
        assert!(!transient(StatusCode::OK, "/graphql", gql_ok));
        let fault = |status: u16| {
            format!(
                "<soap:Envelope><soap:Body><soap:Fault><detail><o:error><o:code>x</o:code>\
                 <o:status>{status}</o:status></o:error></detail></soap:Fault></soap:Body></soap:Envelope>"
            )
        };
        let f404 = fault(404);
        assert!(!transient(
            StatusCode::INTERNAL_SERVER_ERROR,
            "/soap",
            f404.as_bytes()
        ));
        let f503 = fault(503);
        assert!(transient(
            StatusCode::INTERNAL_SERVER_ERROR,
            "/soap",
            f503.as_bytes()
        ));
        assert!(transient(
            StatusCode::INTERNAL_SERVER_ERROR,
            "/soap",
            b"broken"
        ));
    }

    #[test]
    fn options_from_the_environment() {
        let none = |_: &str| None;
        let o = IdempotencyOptions::from_lookup(&none).unwrap();
        assert_eq!(o, IdempotencyOptions::default());
        assert_eq!(o.ttl, Duration::from_secs(86400));
        assert_eq!(
            o.settings(Duration::from_secs(30)).lease,
            Duration::from_secs(35)
        );
        assert_eq!(o.settings(Duration::ZERO).lease, Duration::from_secs(60));
        let get = |k: &str| match k {
            "CONTENTERA_IDEMPOTENCY_TTL_SECS" => Some("60".to_string()),
            "CONTENTERA_IDEMPOTENCY_LEASE_SECS" => Some("8".to_string()),
            "CONTENTERA_IDEMPOTENCY_PURGE_SECS" => Some("0".to_string()),
            _ => None,
        };
        let o = IdempotencyOptions::from_lookup(&get).unwrap();
        assert_eq!(o.ttl, Duration::from_secs(60));
        assert_eq!(
            o.settings(Duration::from_secs(30)).lease,
            Duration::from_secs(8)
        );
        assert_eq!(o.purge_interval, None);
        let bad = |k: &str| (k == "CONTENTERA_IDEMPOTENCY_TTL_SECS").then(|| "0".to_string());
        assert!(IdempotencyOptions::from_lookup(&bad).is_err());
    }
}
