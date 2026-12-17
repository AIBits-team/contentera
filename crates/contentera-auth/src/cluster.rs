//! Hooks for state that several nodes share (ADR-027). The auth service works
//! alone on one node; a cluster plugs in a cluster-wide login limiter
//! ([`crate::LoginLimiter`]), a cache of revoked sessions and a broadcast of
//! permission changes. The server implements them with Valkey.

use std::time::Duration;

use async_trait::async_trait;
use uuid::Uuid;

/// Revoked sessions, so an access token (a stateless JWT) of a session that
/// was logged out, revoked or whose user was suspended stops working on every
/// node at once, not when it expires. A session is a refresh token family;
/// the access tokens carry it as `sid`.
#[async_trait]
pub trait RevocationCache: Send + Sync {
    /// Remember that `sessions` are over, for at least `ttl` (the access
    /// token lifetime plus the leeway: after it, their tokens have expired).
    async fn revoke(&self, sessions: &[Uuid], ttl: Duration);

    /// Whether `session` was revoked. A cache that cannot answer quickly
    /// answers `false`: the token is then accepted until it expires, which is
    /// what happens without a cache.
    async fn is_revoked(&self, session: Uuid) -> bool;
}

/// Tells the other nodes that the permissions changed, next to the
/// `NOTIFY ochna_auth` of the database (which does not pass through every
/// PostgreSQL pooler). The receiving side reloads its policy.
#[async_trait]
pub trait PolicyBroadcast: Send + Sync {
    async fn changed(&self);
}
