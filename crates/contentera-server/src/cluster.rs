//! Auth state shared by the nodes through Valkey (ADR-028), plugged into
//! [`contentera_auth::AuthService`] when `CONTENTERA_VALKEY_URL` is set:
//!
//! * [`ValkeyLoginThrottle`]: the failed-login throttle of every node counts
//!   in one place, so the limit holds however logins are spread over nodes.
//!   While Valkey cannot be reached each node falls back to its own in-memory
//!   throttle (logins keep working, limited per node as without Valkey).
//! * [`ValkeyRevocations`]: a logged-out, revoked or suspended session's access
//!   tokens are refused on every node at once instead of when they expire.
//!   Unreachable Valkey: tokens are accepted until they expire, as without it.
//! * [`ValkeyPolicyBroadcast`]: a permission change is announced on a pub/sub
//!   channel and every node reloads its policy, next to `NOTIFY ochna_auth`.
//!
//! Keys carry the installation's prefix; the throttle's keys are a hash of
//! the email and address, never the email itself.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use contentera_auth::{
    LoginLimiter, MemoryLoginThrottle, PolicyBroadcast, RevocationCache, ThrottleConfig,
};
use fred::prelude::*;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::valkey::Valkey;

/// Count a failed login: `ARGV` = free failures, base delay (ms), max delay
/// (ms), quiet period that forgives (ms). Same rule as the in-memory
/// throttle, on the server's clock so every node agrees. Answers the lock in
/// ms from now (0: none).
const LOGIN_FAILURE: &str = r"
local key = KEYS[1]
local t = redis.call('TIME')
local now = tonumber(t[1]) * 1000 + math.floor(tonumber(t[2]) / 1000)
local free, base, max, reset = tonumber(ARGV[1]), tonumber(ARGV[2]), tonumber(ARGV[3]), tonumber(ARGV[4])
local f = tonumber(redis.call('HGET', key, 'f') or '0')
local last = tonumber(redis.call('HGET', key, 'l') or '0')
local locked = tonumber(redis.call('HGET', key, 'u') or '0')
if now - last > reset then f = 0; locked = 0 end
f = f + 1
if f > free then
  local over = f - free - 1
  if over > 30 then over = 30 end
  local d = base * (2 ^ over)
  if d > max then d = max end
  locked = now + d
end
redis.call('HSET', key, 'f', f, 'l', now, 'u', locked)
local keep = reset
if locked - now > keep then keep = locked - now end
redis.call('PEXPIRE', key, math.floor(keep))
if locked > now then return locked - now end
return 0
";

/// How long the key is still locked, in ms (0: not locked).
const LOGIN_CHECK: &str = r"
local u = tonumber(redis.call('HGET', KEYS[1], 'u') or '0')
local t = redis.call('TIME')
local now = tonumber(t[1]) * 1000 + math.floor(tonumber(t[2]) / 1000)
if u > now then return u - now end
return 0
";

fn millis(d: Duration) -> String {
    d.as_millis().min(i64::MAX as u128).to_string()
}

/// The failed-login throttle in Valkey.
pub struct ValkeyLoginThrottle {
    valkey: Arc<Valkey>,
    /// Start of the keys, so two throttles do not count in the same place.
    scope: &'static str,
    cfg: ThrottleConfig,
    /// Used while Valkey cannot be reached.
    local: MemoryLoginThrottle,
}

impl ValkeyLoginThrottle {
    pub fn new(valkey: Arc<Valkey>, cfg: ThrottleConfig) -> Self {
        ValkeyLoginThrottle {
            valkey,
            scope: "login",
            local: MemoryLoginThrottle::new(cfg.clone()),
            cfg,
        }
    }

    /// Count under other keys than the default throttle.
    pub fn scoped(mut self, scope: &'static str) -> Self {
        self.scope = scope;
        self
    }

    fn key(&self, email: &str, ip: Option<&str>) -> String {
        let mut h = Sha256::new();
        h.update(email.trim().to_lowercase().as_bytes());
        h.update([0]);
        h.update(ip.unwrap_or("").as_bytes());
        let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        self.valkey.prefixed(&format!("{}:{hex}", self.scope))
    }
}

#[async_trait]
impl LoginLimiter for ValkeyLoginThrottle {
    async fn check(&self, email: &str, ip: Option<&str>) -> Result<(), Duration> {
        let r: Result<i64, _> = self
            .valkey
            .client()
            .eval(LOGIN_CHECK, vec![self.key(email, ip)], Vec::<String>::new())
            .await;
        match r {
            Ok(0) => Ok(()),
            Ok(ms) => Err(Duration::from_millis(ms.max(1) as u64)),
            Err(e) => {
                tracing::warn!(error = %e, "valkey unavailable: login throttle is per node");
                self.local.check(email, ip).await
            }
        }
    }

    async fn record_failure(&self, email: &str, ip: Option<&str>) {
        let r: Result<i64, _> = self
            .valkey
            .client()
            .eval(
                LOGIN_FAILURE,
                vec![self.key(email, ip)],
                vec![
                    self.cfg.free_failures.to_string(),
                    millis(self.cfg.base_delay),
                    millis(self.cfg.max_delay),
                    millis(self.cfg.reset_after),
                ],
            )
            .await;
        if let Err(e) = r {
            tracing::warn!(error = %e, "valkey unavailable: login failure counted on this node only");
            self.local.record_failure(email, ip).await;
        }
    }

    async fn record_success(&self, email: &str, ip: Option<&str>) {
        self.local.record_success(email, ip).await;
        let r: Result<i64, _> = self.valkey.client().del(self.key(email, ip)).await;
        if let Err(e) = r {
            tracing::warn!(error = %e, "valkey unavailable: login throttle not cleared");
        }
    }
}

/// Revoked sessions in Valkey: one key per session, expiring with its last
/// access token.
pub struct ValkeyRevocations(pub Arc<Valkey>);

impl ValkeyRevocations {
    fn key(&self, session: Uuid) -> String {
        self.0.prefixed(&format!("revoked:{session}"))
    }
}

#[async_trait]
impl RevocationCache for ValkeyRevocations {
    async fn revoke(&self, sessions: &[Uuid], ttl: Duration) {
        let ms = ttl.as_millis().clamp(1000, i64::MAX as u128) as i64;
        for s in sessions {
            let r: Result<(), _> = self
                .0
                .client()
                .set(self.key(*s), 1, Some(Expiration::PX(ms)), None, false)
                .await;
            if let Err(e) = r {
                tracing::warn!(error = %e, session = %s,
                    "valkey unavailable: the session's access tokens stay valid until they expire");
            }
        }
    }

    async fn is_revoked(&self, session: Uuid) -> bool {
        let r: Result<i64, _> = self.0.client().exists(self.key(session)).await;
        match r {
            Ok(n) => n > 0,
            Err(e) => {
                tracing::debug!(error = %e, "valkey unavailable: revocation not checked");
                false
            }
        }
    }
}

/// The pub/sub channel of permission changes.
fn policy_channel(valkey: &Valkey) -> String {
    valkey.prefixed("policy")
}

/// Announce permission changes on the pub/sub channel.
pub struct ValkeyPolicyBroadcast(pub Arc<Valkey>);

#[async_trait]
impl PolicyBroadcast for ValkeyPolicyBroadcast {
    async fn changed(&self) {
        let r: Result<i64, _> = self
            .0
            .client()
            .publish(policy_channel(&self.0), "changed")
            .await;
        if let Err(e) = r {
            tracing::debug!(error = %e, "valkey unavailable: permission change announced by NOTIFY only");
        }
    }
}

/// Reload `auth`'s policy whenever a node announces a permission change. The
/// subscriber reconnects and subscribes again by itself; a change announced
/// while it was away is caught by `NOTIFY` or the policy's fallback poll.
pub fn spawn_policy_listener(
    valkey: Arc<Valkey>,
    auth: contentera_auth::AuthService,
) -> contentera_core::Result<PolicyListener> {
    let subscriber = valkey.subscriber()?;
    let connection = subscriber.clone();
    let task = tokio::spawn(async move {
        let _connection = subscriber.connect();
        let _resubscribe = subscriber.manage_subscriptions();
        let mut rx = subscriber.message_rx();
        let channel = policy_channel(&valkey);
        loop {
            if subscriber.wait_for_connect().await.is_ok()
                && subscriber.subscribe(channel.clone()).await.is_ok()
            {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        loop {
            match rx.recv().await {
                Ok(_) => {
                    if let Err(e) = auth.policy().reload(auth.pool()).await {
                        tracing::warn!(error = %e, "policy reload after a Valkey announcement failed");
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    Ok(PolicyListener {
        task,
        subscriber: connection,
    })
}

/// The task and connection of [`spawn_policy_listener`].
pub struct PolicyListener {
    task: tokio::task::JoinHandle<()>,
    subscriber: fred::clients::SubscriberClient,
}

impl PolicyListener {
    /// Stop listening and close the connection.
    pub async fn stop(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
        let _ = self.subscriber.quit().await;
    }
}

impl Drop for PolicyListener {
    fn drop(&mut self) {
        self.task.abort();
    }
}
