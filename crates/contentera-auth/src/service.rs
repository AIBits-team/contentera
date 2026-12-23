//! [`AuthService`]: the database-backed operations. This file holds the core
//! struct plus user management; roles live in `roles.rs`; sessions, tokens and
//! bootstrap live in `sessions.rs`.

use std::sync::Arc;

use contentera_connect::PostgresConnector;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    cluster::{PolicyBroadcast, RevocationCache},
    config::AuthConfig,
    error::{AuthError, Result, is_fk_violation, unique_violation},
    models::{NewUser, USER_COLUMNS, User, UserStatus, UserUpdate},
    password::{PasswordService, normalize_email, validate_password},
    policy::PolicyEngine,
    throttle::{LoginLimiter, MemoryLoginThrottle},
    tokens::JwtCodec,
};

/// Handle to all auth operations. Cheap to clone; share one per process.
#[derive(Clone)]
pub struct AuthService {
    /// The parts that do not go through Database Connect yet.
    pub(crate) pool: PgPool,
    pub(crate) db: PostgresConnector,
    pub(crate) cfg: Arc<AuthConfig>,
    /// Shared: the service is cloned for every request and the keys are
    /// heap buffers.
    pub(crate) jwt: Arc<JwtCodec>,
    pub(crate) passwords: PasswordService,
    pub(crate) limiter: Arc<dyn LoginLimiter>,
    pub(crate) ip_limiter: Option<Arc<dyn LoginLimiter>>,
    pub(crate) policy: PolicyEngine,
    /// Revoked sessions shared by the nodes (ADR-028); `None`: access tokens
    /// stay valid until they expire.
    pub(crate) revocations: Option<Arc<dyn RevocationCache>>,
    /// Tells the other nodes about permission changes besides `NOTIFY`.
    pub(crate) policy_broadcast: Option<Arc<dyn PolicyBroadcast>>,
}

impl std::fmt::Debug for AuthService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthService")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

impl AuthService {
    /// Build the service. Validates the configuration (JWT secret length etc.)
    /// but does not touch the database; call
    /// [`migrate`](contentera_connect::accounts::migrate) first,
    /// or use [`AuthService::init`].
    pub fn new(pool: PgPool, cfg: AuthConfig) -> Result<Self> {
        cfg.validate()?;
        let jwt = JwtCodec::new(
            &cfg.jwt_secret,
            cfg.issuer.clone(),
            cfg.access_ttl,
            cfg.jwt_leeway,
        )?;
        let passwords = PasswordService::new(cfg.password)?;
        let limiter = Arc::new(MemoryLoginThrottle::new(cfg.throttle.clone()));
        let ip_limiter = cfg
            .ip_throttle()
            .map(|c| Arc::new(MemoryLoginThrottle::new(c)) as Arc<dyn LoginLimiter>);
        Ok(AuthService {
            db: PostgresConnector::new(pool.clone()),
            pool,
            cfg: Arc::new(cfg),
            jwt: Arc::new(jwt),
            passwords,
            limiter,
            ip_limiter,
            policy: PolicyEngine::new(),
            revocations: None,
            policy_broadcast: None,
        })
    }

    /// Run the migrations, build the service and load the policy.
    pub async fn init(pool: PgPool, cfg: AuthConfig) -> Result<Self> {
        contentera_connect::accounts::migrate(&pool).await?;
        let svc = Self::new(pool, cfg)?;
        svc.policy.reload(&svc.db).await?;
        Ok(svc)
    }

    /// Replace the login limiter (for example by a cluster-wide one).
    pub fn with_limiter(mut self, limiter: Arc<dyn LoginLimiter>) -> Self {
        self.limiter = limiter;
        self
    }

    /// Replace the limiter per client address. It is only asked when
    /// `AuthConfig::ip_free_failures` is set.
    pub fn with_ip_limiter(mut self, limiter: Arc<dyn LoginLimiter>) -> Self {
        if self.cfg.ip_free_failures.is_some() {
            self.ip_limiter = Some(limiter);
        }
        self
    }

    /// Remember revoked sessions here, so their access tokens stop working
    /// on every node at once.
    pub fn with_revocations(mut self, cache: Arc<dyn RevocationCache>) -> Self {
        self.revocations = Some(cache);
        self
    }

    /// Announce permission changes here too.
    pub fn with_policy_broadcast(mut self, broadcast: Arc<dyn PolicyBroadcast>) -> Self {
        self.policy_broadcast = Some(broadcast);
        self
    }

    /// The permissions changed through this node: reload now and tell the
    /// other nodes.
    pub(crate) async fn policy_changed(&self) -> Result<()> {
        let reloaded = self.policy.reload(&self.db).await;
        if let Some(b) = &self.policy_broadcast {
            b.changed().await;
        }
        reloaded
    }

    /// Sessions that just ended (after their revocation committed).
    pub(crate) async fn sessions_ended(&self, sessions: &[Uuid]) {
        if let (Some(cache), false) = (&self.revocations, sessions.is_empty()) {
            cache.revoke(sessions, self.jwt.max_age()).await;
        }
    }

    /// Share an existing policy engine (for example the one the enforcement
    /// point holds).
    pub fn with_policy(mut self, policy: PolicyEngine) -> Self {
        self.policy = policy;
        self
    }

    pub fn policy(&self) -> &PolicyEngine {
        &self.policy
    }

    /// Lifetime of an agent token created without an expiry, as configured
    /// (`CONTENTERA_AGENT_TOKEN_TTL_SECS`).
    pub fn agent_token_ttl(&self) -> std::time::Duration {
        self.cfg.agent_token_ttl
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub fn db(&self) -> &PostgresConnector {
        &self.db
    }

    // ------------------------------------------------------------------ users

    pub async fn create_user(&self, new: NewUser) -> Result<User> {
        let email = normalize_email(&new.email)?;
        let (hash, status) = match &new.password {
            Some(pw) => {
                validate_password(pw.expose(), Some(&email))?;
                (
                    Some(self.passwords.hash(pw.expose()).await?),
                    UserStatus::Active,
                )
            }
            None => (None, UserStatus::Invited),
        };
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO ochna_users (email, password_hash, first_name, last_name, status, role_id) \
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING {USER_COLUMNS}"
        )))
        .bind(&email)
        .bind(hash)
        .bind(clean_opt(new.first_name))
        .bind(clean_opt(new.last_name))
        .bind(status.as_str())
        .bind(new.role_id)
        .fetch_one(&self.pool)
        .await
        .map_err(map_user_write_error)?;
        User::from_row(&row)
    }

    pub async fn update_user(&self, id: Uuid, upd: UserUpdate) -> Result<User> {
        let email = upd.email.as_deref().map(normalize_email).transpose()?;
        let (set_first, first) = split_nullable(upd.first_name.map(|v| v.and_then(|s| clean(&s))));
        let (set_last, last) = split_nullable(upd.last_name.map(|v| v.and_then(|s| clean(&s))));
        let (set_role, role) = split_nullable(upd.role_id);
        let status = upd.status.map(|s| s.as_str());

        let mut tx = self.pool.begin().await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE ochna_users SET email = COALESCE($2, email), \
             first_name = CASE WHEN $3 THEN $4 ELSE first_name END, \
             last_name = CASE WHEN $5 THEN $6 ELSE last_name END, \
             role_id = CASE WHEN $7 THEN $8 ELSE role_id END, \
             status = COALESCE($9, status), updated_at = now() \
             WHERE id = $1 RETURNING {USER_COLUMNS}"
        )))
        .bind(id)
        .bind(email)
        .bind(set_first)
        .bind(first)
        .bind(set_last)
        .bind(last)
        .bind(set_role)
        .bind(role)
        .bind(status)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_user_write_error)?
        .ok_or(AuthError::NotFound("user"))?;
        let user = User::from_row(&row)?;
        let ended = if user.status != UserStatus::Active {
            revoke_all_refresh_tokens(&mut tx, id).await?.1
        } else {
            Vec::new()
        };
        tx.commit().await?;
        self.sessions_ended(&ended).await;
        Ok(user)
    }

    /// Suspend a user: they can no longer log in, refresh, or use API tokens,
    /// and all their refresh tokens are revoked. Existing access tokens stop
    /// working at expiry (immediately with `revalidate_jwt`).
    pub async fn suspend_user(&self, id: Uuid) -> Result<User> {
        self.update_user(
            id,
            UserUpdate {
                status: Some(UserStatus::Suspended),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn activate_user(&self, id: Uuid) -> Result<User> {
        self.update_user(
            id,
            UserUpdate {
                status: Some(UserStatus::Active),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn delete_user(&self, id: Uuid) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let (_, ended) = revoke_all_refresh_tokens(&mut tx, id).await?;
        let res = sqlx::query("DELETE FROM ochna_users WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if res.rows_affected() == 0 {
            return Err(AuthError::NotFound("user"));
        }
        tx.commit().await?;
        self.sessions_ended(&ended).await;
        Ok(())
    }

    pub async fn get_user(&self, id: Uuid) -> Result<User> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {USER_COLUMNS} FROM ochna_users WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(AuthError::NotFound("user"))?;
        User::from_row(&row)
    }

    pub async fn get_user_by_email(&self, email: &str) -> Result<User> {
        let email = normalize_email(email).map_err(|_| AuthError::NotFound("user"))?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {USER_COLUMNS} FROM ochna_users WHERE email = $1"
        )))
        .bind(email)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(AuthError::NotFound("user"))?;
        User::from_row(&row)
    }

    pub async fn list_users(&self, limit: i64, offset: i64) -> Result<Vec<User>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {USER_COLUMNS} FROM ochna_users ORDER BY email LIMIT $1 OFFSET $2"
        )))
        .bind(limit.clamp(1, 1000))
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(User::from_row)
        .collect()
    }
}

// ---------------------------------------------------------------- helpers

/// Revoke every live refresh token of a user: (tokens revoked, the sessions
/// they belonged to).
pub(crate) async fn revoke_all_refresh_tokens(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<(u64, Vec<Uuid>)> {
    let families: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE ochna_refresh_tokens SET revoked_at = now() \
         WHERE user_id = $1 AND revoked_at IS NULL RETURNING family_id",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?;
    let n = families.len() as u64;
    let mut sessions = families;
    sessions.sort_unstable();
    sessions.dedup();
    Ok((n, sessions))
}

fn map_user_write_error(e: sqlx::Error) -> AuthError {
    if unique_violation(&e).is_some() {
        AuthError::UserExists
    } else if is_fk_violation(&e) {
        AuthError::NotFound("role")
    } else {
        e.into()
    }
}

fn clean(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn clean_opt(s: Option<String>) -> Option<String> {
    s.and_then(|s| clean(&s))
}

/// `Some(v)` -> (true, v); `None` -> (false, None). Used for "set to NULL" updates.
fn split_nullable<T>(v: Option<Option<T>>) -> (bool, Option<T>) {
    match v {
        Some(inner) => (true, inner),
        None => (false, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nullable_split() {
        assert_eq!(split_nullable::<i32>(None), (false, None));
        assert_eq!(split_nullable(Some(None::<i32>)), (true, None));
        assert_eq!(split_nullable(Some(Some(3))), (true, Some(3)));
    }
}
