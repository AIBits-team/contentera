//! Idempotency keys on writes (ADR-021): the stored record of each keyed
//! request, the claim of the request executing it, and the marker a write
//! sets inside its own transaction.
//!
//! The HTTP layer calls [`PostgresConnector::begin_keyed`] before it runs a
//! keyed request and [`PostgresConnector::finish_keyed`] after; the write paths call [`mark_committed`] inside the
//! transaction that changes data (so the marker commits or rolls back with the
//! write), or [`announce`] before a write that cannot share that
//! transaction (the flex database). Both markers check the claim's token: a
//! request whose claim was taken over by a retry (its lease ran out) cannot
//! commit any more, so a key never executes twice.
//!
//! The claim travels from the HTTP layer to the write paths in a task-local
//! ([`with_claim`]): the request is executed by one task, and nothing between
//! the two layers has to know about it.

use contentera_connect_macros::served;
use contentera_core::DatabaseError;
use std::{future::Future, time::Duration};

use contentera_query::QueryError;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::PostgresConnector;

/// Longest accepted key, in bytes.
pub const MAX_KEY_LEN: usize = 255;
/// Default retention of a stored result.
pub const DEFAULT_TTL: Duration = Duration::from_secs(24 * 3600);
/// How long a claim may go without being finished before a retry may take it
/// over (when nothing of it has committed).
pub const DEFAULT_LEASE: Duration = Duration::from_secs(35);
/// A claim statement waits at most this long for a row lock (held by the
/// write transaction of a request with the same key) before answering "in
/// flight".
const LOCK_TIMEOUT: &str = "2s";

/// Whether a write of the request may have taken effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Effect {
    /// Nothing has committed.
    None,
    /// Something may have committed (the outcome cannot be told).
    Possible,
    /// At least one write of the request has committed.
    Committed,
}

impl Effect {
    pub fn as_str(self) -> &'static str {
        match self {
            Effect::None => "none",
            Effect::Possible => "possible",
            Effect::Committed => "committed",
        }
    }

    fn parse(s: &str) -> Effect {
        match s {
            "committed" => Effect::Committed,
            "possible" => Effect::Possible,
            _ => Effect::None,
        }
    }
}

/// Is `key` acceptable: 1 to [`MAX_KEY_LEN`] visible ASCII characters.
pub fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_KEY_LEN && key.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

fn hash(parts: &[&[u8]]) -> Vec<u8> {
    let mut h = Sha256::new();
    for p in parts {
        // length-prefixed, so ("ab", "c") and ("a", "bc") differ
        h.update((p.len() as u64).to_be_bytes());
        h.update(p);
    }
    h.finalize().to_vec()
}

/// The fingerprint of a request: what must be equal for a retry to be "the
/// same request" (the query string, the content type and the body; the
/// caller, method and path are part of the key's scope).
pub fn fingerprint(query: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    hash(&[query.as_bytes(), content_type.as_bytes(), body])
}

/// One keyed request.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Keyed<'a> {
    /// The caller (`user:<id>`, `agent:<id>` or `anonymous`).
    pub principal: &'a str,
    pub method: &'a str,
    pub path: &'a str,
    pub key: &'a str,
    pub fingerprint: Vec<u8>,
}

impl Keyed<'_> {
    fn scope(&self) -> Vec<u8> {
        hash(&[
            self.principal.as_bytes(),
            self.method.as_bytes(),
            self.path.as_bytes(),
            self.key.as_bytes(),
        ])
    }
}

/// Retention and lease.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub ttl: Duration,
    pub lease: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            ttl: DEFAULT_TTL,
            lease: DEFAULT_LEASE,
        }
    }
}

/// The right to execute a keyed request.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Claim {
    scope: Vec<u8>,
    token: Uuid,
}

/// A stored response.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stored {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// What to do with a keyed request.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum Begin {
    /// Execute it (first time, after the previous record expired, or taking
    /// over a claim whose holder vanished before anything committed), then
    /// call [`PostgresConnector::finish_keyed`].
    Claimed(Claim),
    /// The key was used for a different request.
    Mismatch,
    /// A request with this key is being executed.
    InFlight,
    /// Finished: answer with this.
    Replay(Stored),
    /// Its write took effect (or may have) but no response was recorded.
    Lost(Effect),
}

/// How a claimed request ended.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum Outcome {
    /// Record this response for replay.
    Store(Stored),
    /// A transient failure (5xx, 429): if nothing committed the key is
    /// released so the client can retry; otherwise the record says "lost".
    Transient,
}

fn headers_json(h: &[(String, String)]) -> Value {
    Value::Array(
        h.iter()
            .map(|(k, v)| Value::Array(vec![Value::String(k.clone()), Value::String(v.clone())]))
            .collect(),
    )
}

fn headers_from(v: Option<Value>) -> Vec<(String, String)> {
    let Some(Value::Array(items)) = v else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|pair| match pair {
            Value::Array(mut kv) if kv.len() == 2 => {
                let v = kv.pop()?;
                let k = kv.pop()?;
                Some((k.as_str()?.to_string(), v.as_str()?.to_string()))
            }
            _ => None,
        })
        .collect()
}

fn is_lock_timeout(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.code().as_deref() == Some("55P03"))
}

#[served(Database)]
impl PostgresConnector {
    /// Decide what to do with a keyed request, claiming it when it is to be
    /// executed. `initial` is the effect recorded with the claim:
    /// [`Effect::None`] when its writes mark themselves, [`Effect::Possible`]
    /// when they do not (a crash then never lets a retry run the request
    /// again).
    pub async fn begin_keyed(
        &self,
        req: &Keyed<'_>,
        settings: Settings,
        initial: Effect,
    ) -> Result<Begin, QueryError> {
        match try_begin(&self.pool, req, settings, initial).await {
            Err(e) if is_lock_timeout(&e) => Ok(Begin::InFlight),
            other => Ok(other?),
        }
    }

    /// Record how a claimed request ended.
    pub async fn finish_keyed(
        &self,
        claim: &Claim,
        outcome: Outcome,
    ) -> Result<Finished, QueryError> {
        Ok(finish(&self.pool, claim, outcome).await?)
    }

    /// Delete up to `batch` expired records; returns how many were deleted.
    pub async fn purge_keyed(&self, batch: i64) -> Result<u64, QueryError> {
        let done = sqlx::query(
            "DELETE FROM ochna_idempotency WHERE scope IN ( \
                SELECT scope FROM ochna_idempotency WHERE expires_at <= now() \
                ORDER BY expires_at LIMIT $1 FOR UPDATE SKIP LOCKED)",
        )
        .bind(batch)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected())
    }
}

async fn try_begin(
    pool: &PgPool,
    req: &Keyed<'_>,
    settings: Settings,
    initial: Effect,
) -> Result<Begin, sqlx::Error> {
    let scope = req.scope();
    let lease = settings.lease.as_secs_f64();
    let ttl = settings.ttl.as_secs_f64();
    // A row can change under us (expired and replaced, taken over); a few
    // rounds settle it.
    for _ in 0..4 {
        let row = sqlx::query(
            "SELECT fingerprint, state, effect, status, headers, body, \
                    lease_until <= now() AS lease_over, expires_at <= now() AS expired \
             FROM ochna_idempotency WHERE scope = $1",
        )
        .bind(&scope)
        .fetch_optional(pool)
        .await?;
        let token = Uuid::new_v4();
        let claim = || Claim {
            scope: scope.clone(),
            token,
        };
        let expired = match &row {
            None => true,
            Some(r) => r.try_get::<bool, _>("expired")?,
        };
        if expired {
            // New, or the old record has expired: (re)create it. A live row
            // that appeared meanwhile is left alone (no row returned).
            let mut tx = pool.begin().await?;
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "SET LOCAL lock_timeout = '{LOCK_TIMEOUT}'"
            )))
            .execute(&mut *tx)
            .await?;
            let created = sqlx::query(
                "INSERT INTO ochna_idempotency \
                    (scope, principal, method, path, key, fingerprint, token, state, effect, \
                     lease_until, expires_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, 'in_flight', $8, \
                         now() + make_interval(secs => $9), now() + make_interval(secs => $10)) \
                 ON CONFLICT (scope) DO UPDATE SET \
                    principal = EXCLUDED.principal, method = EXCLUDED.method, \
                    path = EXCLUDED.path, key = EXCLUDED.key, \
                    fingerprint = EXCLUDED.fingerprint, token = EXCLUDED.token, \
                    state = 'in_flight', effect = EXCLUDED.effect, status = NULL, \
                    headers = NULL, body = NULL, created_at = now(), \
                    lease_until = EXCLUDED.lease_until, expires_at = EXCLUDED.expires_at \
                 WHERE ochna_idempotency.expires_at <= now() \
                 RETURNING 1",
            )
            .bind(&scope)
            .bind(req.principal)
            .bind(req.method)
            .bind(req.path)
            .bind(req.key)
            .bind(&req.fingerprint)
            .bind(token)
            .bind(initial.as_str())
            .bind(lease)
            .bind(ttl)
            .fetch_optional(&mut *tx)
            .await?;
            tx.commit().await?;
            if created.is_some() {
                return Ok(Begin::Claimed(claim()));
            }
            continue;
        }
        let Some(row) = row else { continue };
        let fp: Vec<u8> = row.try_get("fingerprint")?;
        if fp != req.fingerprint {
            return Ok(Begin::Mismatch);
        }
        let state: String = row.try_get("state")?;
        let effect = Effect::parse(&row.try_get::<String, _>("effect")?);
        match state.as_str() {
            "done" => {
                let status: i16 = row.try_get("status")?;
                return Ok(Begin::Replay(Stored {
                    status: u16::try_from(status).unwrap_or(500),
                    headers: headers_from(row.try_get("headers")?),
                    body: row
                        .try_get::<Option<Vec<u8>>, _>("body")?
                        .unwrap_or_default(),
                }));
            }
            "lost" => return Ok(Begin::Lost(effect)),
            _ => {}
        }
        if !row.try_get::<bool, _>("lease_over")? {
            return Ok(Begin::InFlight);
        }
        if effect != Effect::None {
            return Ok(Begin::Lost(effect));
        }
        // The holder vanished (its node died, or it is stuck) before any of
        // its writes committed: take the claim over. A write of the old holder
        // that is still open cannot commit any more (its token is gone); one
        // that is committing holds the row lock, and the update below then
        // sees `effect` set and does nothing.
        let mut tx = pool.begin().await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SET LOCAL lock_timeout = '{LOCK_TIMEOUT}'"
        )))
        .execute(&mut *tx)
        .await?;
        let taken = sqlx::query(
            "UPDATE ochna_idempotency SET token = $2, effect = $3, \
                lease_until = now() + make_interval(secs => $4) \
             WHERE scope = $1 AND state = 'in_flight' AND effect = 'none' \
               AND lease_until <= now() AND expires_at > now() \
             RETURNING 1",
        )
        .bind(&scope)
        .bind(token)
        .bind(initial.as_str())
        .bind(lease)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        if taken.is_some() {
            tracing::info!(
                key = req.key,
                path = req.path,
                "idempotency key taken over after its lease ran out"
            );
            return Ok(Begin::Claimed(claim()));
        }
    }
    Ok(Begin::InFlight)
}

/// What [`PostgresConnector::finish_keyed`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Finished {
    /// The response is stored for replay.
    Stored,
    /// The key was released (nothing committed): a retry executes again.
    Released,
    /// Recorded as lost (something may have committed).
    Lost,
    /// The claim is no longer ours (taken over after its lease ran out, or
    /// expired): nothing was recorded.
    NotOurs,
}

async fn finish(pool: &PgPool, claim: &Claim, outcome: Outcome) -> Result<Finished, sqlx::Error> {
    match outcome {
        Outcome::Store(s) => {
            let done = sqlx::query(
                "UPDATE ochna_idempotency SET state = 'done', status = $3, headers = $4, body = $5 \
                 WHERE scope = $1 AND token = $2 AND state = 'in_flight' RETURNING 1",
            )
            .bind(&claim.scope)
            .bind(claim.token)
            .bind(i16::try_from(s.status).unwrap_or(500))
            .bind(headers_json(&s.headers))
            .bind(&s.body)
            .fetch_optional(pool)
            .await?;
            Ok(if done.is_some() {
                Finished::Stored
            } else {
                Finished::NotOurs
            })
        }
        Outcome::Transient => {
            // A write of this request that is still committing holds the row
            // lock: the delete waits for it and then sees `effect` set.
            let released = sqlx::query(
                "DELETE FROM ochna_idempotency \
                 WHERE scope = $1 AND token = $2 AND state = 'in_flight' AND effect = 'none' \
                 RETURNING 1",
            )
            .bind(&claim.scope)
            .bind(claim.token)
            .fetch_optional(pool)
            .await?;
            if released.is_some() {
                return Ok(Finished::Released);
            }
            let lost = sqlx::query(
                "UPDATE ochna_idempotency SET state = 'lost' \
                 WHERE scope = $1 AND token = $2 AND state = 'in_flight' RETURNING 1",
            )
            .bind(&claim.scope)
            .bind(claim.token)
            .fetch_optional(pool)
            .await?;
            Ok(if lost.is_some() {
                Finished::Lost
            } else {
                Finished::NotOurs
            })
        }
    }
}

// ---------------------------------------------------------------- markers

tokio::task_local! {
    static CLAIM: Claim;
}

/// Run `f` (the request's handler) with `claim` visible to [`current`].
pub async fn with_claim<F: Future>(claim: Claim, f: F) -> F::Output {
    CLAIM.scope(claim, f).await
}

/// The claim of the request this task executes, if it carries a key.
pub fn current() -> Option<Claim> {
    CLAIM.try_with(Clone::clone).ok()
}

/// Why a marker failed.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum MarkError {
    /// The claim was taken over by a retry (its lease ran out): this request
    /// must not write any more. Roll back.
    Superseded,
    Database(DatabaseError),
}

impl std::fmt::Display for MarkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MarkError::Superseded => f.write_str(
                "the idempotency key of this request was taken over by a retry; the write was not applied",
            ),
            MarkError::Database(e) => write!(f, "database error: {e}"),
        }
    }
}

impl std::error::Error for MarkError {}

impl From<sqlx::Error> for MarkError {
    fn from(e: sqlx::Error) -> Self {
        MarkError::Database(e.into())
    }
}

async fn mark(conn: &mut PgConnection, claim: &Claim, effect: Effect) -> Result<(), MarkError> {
    let hit = sqlx::query(
        "UPDATE ochna_idempotency \
         SET effect = CASE WHEN effect = 'committed' THEN effect ELSE $3 END \
         WHERE scope = $1 AND token = $2 AND state = 'in_flight' RETURNING 1",
    )
    .bind(&claim.scope)
    .bind(claim.token)
    .bind(effect.as_str())
    .fetch_optional(conn)
    .await?;
    match hit {
        Some(_) => Ok(()),
        None => Err(MarkError::Superseded),
    }
}

/// Inside the transaction of a write (pass `&mut tx`): record that the
/// request's write commits with it. Fails with [`MarkError::Superseded`] when
/// the claim is no longer this request's; the caller must then roll back.
pub async fn mark_committed(conn: &mut PgConnection, claim: &Claim) -> Result<(), MarkError> {
    mark(conn, claim, Effect::Committed).await
}

/// Before a write that cannot share a transaction with this database (the
/// flex database): record, committed at once, that the request's write may
/// take effect. A crash after this makes a retry answer "outcome unknown"
/// instead of running the write again. Returns whether this call set the
/// mark; only then may [`withdraw`] take it back.
pub(crate) async fn announce(pool: &PgPool, claim: &Claim) -> Result<bool, MarkError> {
    let first: Option<bool> = sqlx::query_scalar(
        "UPDATE ochna_idempotency i \
         SET effect = CASE WHEN i.effect = 'committed' THEN i.effect ELSE 'possible' END \
         FROM (SELECT scope, effect FROM ochna_idempotency \
               WHERE scope = $1 AND token = $2 AND state = 'in_flight' FOR UPDATE) old \
         WHERE i.scope = old.scope RETURNING old.effect = 'none'",
    )
    .bind(&claim.scope)
    .bind(claim.token)
    .fetch_optional(pool)
    .await?;
    first.ok_or(MarkError::Superseded)
}

/// The write that was [announced](announce) did not happen.
pub(crate) async fn withdraw(pool: &PgPool, claim: &Claim) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ochna_idempotency SET effect = 'none' \
         WHERE scope = $1 AND token = $2 AND state = 'in_flight' AND effect = 'possible'",
    )
    .bind(&claim.scope)
    .bind(claim.token)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert!(valid_key("8e03978e-40d5-43e8-bc93-6894a57f9324"));
        assert!(valid_key(&"a".repeat(MAX_KEY_LEN)));
        assert!(!valid_key(&"a".repeat(MAX_KEY_LEN + 1)));
        assert!(!valid_key(""));
        assert!(!valid_key("with space"));
        assert!(!valid_key("caf\u{e9}"));
    }

    #[test]
    fn fingerprints_separate_their_parts() {
        assert_eq!(
            fingerprint("a=1", "application/json", b"{}"),
            fingerprint("a=1", "application/json", b"{}")
        );
        assert_ne!(
            fingerprint("ab", "", b""),
            fingerprint("a", "b", b""),
            "parts are length-prefixed"
        );
        assert_ne!(
            fingerprint("", "application/json", b"{\"n\":1}"),
            fingerprint("", "application/json", b"{\"n\":2}")
        );
    }

    #[test]
    fn stored_headers_round_trip() {
        let h = vec![
            ("content-type".to_string(), "application/json".to_string()),
            ("location".to_string(), "/items/a/1".to_string()),
        ];
        assert_eq!(headers_from(Some(headers_json(&h))), h);
        assert!(headers_from(None).is_empty());
    }

    #[tokio::test]
    async fn the_claim_is_visible_only_inside_its_scope() {
        assert!(current().is_none());
        let claim = Claim {
            scope: vec![1, 2, 3],
            token: Uuid::new_v4(),
        };
        let seen = with_claim(claim.clone(), async { current() }).await;
        assert_eq!(seen, Some(claim));
        assert!(current().is_none());
    }
}
