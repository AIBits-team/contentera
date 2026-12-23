//! [`AuthService`]: the database-backed operations. This file holds the core
//! struct plus user management; roles live in `roles.rs`; sessions, tokens and
//! bootstrap live in `sessions.rs`.

use std::sync::Arc;

use contentera_connect::{
    PostgresConnector,
    accounts::{NewUserRow, UserChange, UserWrite},
};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    cluster::{PolicyBroadcast, RevocationCache},
    config::AuthConfig,
    error::{AuthError, Result},
    models::{NewUser, User, UserStatus, UserUpdate},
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

    /// Sessions that just ended (after their revocation committed); one may
    /// be named more than once.
    pub(crate) async fn sessions_ended(&self, mut sessions: Vec<Uuid>) {
        sessions.sort_unstable();
        sessions.dedup();
        if let (Some(cache), false) = (&self.revocations, sessions.is_empty()) {
            cache.revoke(&sessions, self.jwt.max_age()).await;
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
        let stored = self
            .db
            .add_user(NewUserRow {
                email: &email,
                password_hash: hash.as_deref(),
                first_name: new.first_name.as_deref().and_then(clean),
                last_name: new.last_name.as_deref().and_then(clean),
                status: status.as_str(),
                role_id: new.role_id,
            })
            .await?;
        stored_user(stored)
    }

    pub async fn update_user(&self, id: Uuid, upd: UserUpdate) -> Result<User> {
        let email = upd.email.as_deref().map(normalize_email).transpose()?;
        let change = UserChange {
            email: email.as_deref(),
            first_name: upd
                .first_name
                .as_ref()
                .map(|v| v.as_deref().and_then(clean)),
            last_name: upd.last_name.as_ref().map(|v| v.as_deref().and_then(clean)),
            role_id: upd.role_id,
            status: upd.status.map(UserStatus::as_str),
        };
        let mut session = self.db.session().await?;
        let user = stored_user(session.change_user(id, change).await?)?;
        let ended = if user.status != UserStatus::Active {
            session.revoke_refresh_tokens(id).await?
        } else {
            Vec::new()
        };
        session.commit().await?;
        self.sessions_ended(ended).await;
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
        let mut session = self.db.session().await?;
        let ended = session.revoke_refresh_tokens(id).await?;
        if !session.drop_user(id).await? {
            return Err(AuthError::NotFound("user"));
        }
        session.commit().await?;
        self.sessions_ended(ended).await;
        Ok(())
    }

    pub async fn get_user(&self, id: Uuid) -> Result<User> {
        let user = self.db.user(id).await?;
        user.ok_or(AuthError::NotFound("user"))?.try_into()
    }

    pub async fn get_user_by_email(&self, email: &str) -> Result<User> {
        let email = normalize_email(email).map_err(|_| AuthError::NotFound("user"))?;
        let user = self.db.user_by_email(&email).await?;
        user.ok_or(AuthError::NotFound("user"))?.try_into()
    }

    pub async fn list_users(&self, limit: i64, offset: i64) -> Result<Vec<User>> {
        let users = self.db.users(limit.clamp(1, 1000), offset.max(0)).await?;
        users.into_iter().map(User::try_from).collect()
    }
}

// ---------------------------------------------------------------- helpers

pub(crate) fn stored_user(written: UserWrite) -> Result<User> {
    match written {
        UserWrite::Stored(user) => user.try_into(),
        UserWrite::Missing => Err(AuthError::NotFound("user")),
        UserWrite::EmailTaken => Err(AuthError::UserExists),
        UserWrite::NoSuchRole => Err(AuthError::NotFound("role")),
    }
}

fn clean(s: &str) -> Option<&str> {
    let t = s.trim();
    (!t.is_empty()).then_some(t)
}
