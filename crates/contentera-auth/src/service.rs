//! [`AuthService`]: the database-backed operations. This file holds the core
//! struct plus role, permission and user management; sessions, tokens and
//! bootstrap live in `sessions.rs`.

use std::sync::Arc;

use serde_json::Value;
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::{
    cluster::{PolicyBroadcast, RevocationCache},
    config::AuthConfig,
    error::{AuthError, Result, is_fk_violation, unique_violation},
    migrate,
    models::{
        ADMIN_ROLE_NAME, NewRole, NewUser, PUBLIC_ROLE_NAME, PermissionInput, ROLE_COLUMNS, Role,
        RoleUpdate, USER_COLUMNS, User, UserStatus, UserUpdate,
    },
    password::{PasswordService, normalize_email, validate_password},
    policy::{PermissionRecord, PolicyEngine},
    throttle::{LoginLimiter, MemoryLoginThrottle},
    tokens::JwtCodec,
};

/// Handle to all auth operations. Cheap to clone; share one per process.
#[derive(Clone)]
pub struct AuthService {
    pub(crate) pool: PgPool,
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
    /// but does not touch the database; call [`migrate`](crate::migrate) first,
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
        migrate(&pool).await?;
        let svc = Self::new(pool, cfg)?;
        svc.policy.reload(&svc.pool).await?;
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
        let reloaded = self.policy.reload(&self.pool).await;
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

    // ------------------------------------------------------------------ roles

    pub async fn create_role(&self, new: NewRole) -> Result<Role> {
        let mut conn = self.pool.acquire().await?;
        create_role_in(&mut conn, None, new).await
    }

    pub async fn update_role(&self, id: Uuid, upd: RoleUpdate) -> Result<Role> {
        let mut tx = self.pool.begin().await?;
        let role = update_role_in(&mut tx, id, upd).await?;
        tx.commit().await?;
        Ok(role)
    }

    /// Delete a role. Fails with `RoleInUse` while any user has it (enforced by
    /// the foreign key, so there is no check-then-delete race) and for the
    /// built-in role. Its permissions are deleted with it.
    pub async fn delete_role(&self, id: Uuid) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        delete_role_in(&mut tx, id).await?;
        tx.commit().await?;
        self.policy_changed().await?;
        Ok(())
    }

    pub async fn get_role(&self, id: Uuid) -> Result<Role> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {ROLE_COLUMNS} FROM ochna_roles WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(AuthError::NotFound("role"))?;
        Role::from_row(&row)
    }

    /// All stored roles (the Public pseudo role is not listed; see [`Role::public`]).
    pub async fn list_roles(&self) -> Result<Vec<Role>> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {ROLE_COLUMNS} FROM ochna_roles ORDER BY lower(name)"
        )))
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(Role::from_row)
        .collect()
    }

    // ------------------------------------------------------------ permissions

    /// Replace ALL permissions of `role_id` (`None` = the Public pseudo role)
    /// with `permissions`, atomically. Duplicate (collection, action) pairs in
    /// the input are rejected with `DuplicatePermission`, and the database
    /// enforces the same with a unique index. Other nodes are notified through
    /// the `ochna_auth` channel; this node reloads immediately.
    pub async fn set_permissions(
        &self,
        role_id: Option<Uuid>,
        permissions: Vec<PermissionInput>,
    ) -> Result<Vec<PermissionRecord>> {
        let mut tx = self.pool.begin().await?;
        let out = replace_permissions_in(&mut tx, role_id, permissions).await?;
        tx.commit().await?;
        self.policy_changed().await?;
        Ok(out)
    }

    /// Reload the permission snapshot now (after a change made on another
    /// transaction, for example a change set's).
    pub async fn reload_policy(&self) -> Result<()> {
        self.policy_changed().await
    }

    /// Stored permissions of one role (`None` = Public).
    pub async fn list_permissions(&self, role_id: Option<Uuid>) -> Result<Vec<PermissionRecord>> {
        let rows = sqlx::query(
            "SELECT id, role_id, collection, action, fields, filter, validation, presets \
             FROM ochna_permissions WHERE role_id IS NOT DISTINCT FROM $1 \
             ORDER BY collection, action",
        )
        .bind(role_id)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(PermissionRecord {
                    id: row.try_get("id")?,
                    role_id: row.try_get("role_id")?,
                    collection: row.try_get("collection")?,
                    action: row.try_get::<String, _>("action")?.parse()?,
                    fields: row.try_get("fields")?,
                    filter: row.try_get("filter")?,
                    validation: row.try_get("validation")?,
                    presets: row.try_get("presets")?,
                })
            })
            .collect()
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

pub(crate) fn validate_role_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AuthError::invalid("role name must be 1 to 100 characters"));
    }
    if name.chars().any(char::is_control) {
        return Err(AuthError::invalid("role name contains control characters"));
    }
    let lower = name.to_lowercase();
    if lower == PUBLIC_ROLE_NAME.to_lowercase() || lower == ADMIN_ROLE_NAME.to_lowercase() {
        return Err(AuthError::invalid(format!(
            "'{name}' is a reserved role name"
        )));
    }
    Ok(name.to_string())
}

/// Identifier shape shared with the schema registry: `[a-z][a-z0-9_]*`, <= 63.
fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && s.len() <= 63
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

pub(crate) fn validate_permission(mut p: PermissionInput) -> Result<PermissionInput> {
    if !is_identifier(&p.collection) {
        return Err(AuthError::invalid(format!(
            "invalid collection name '{}'",
            p.collection
        )));
    }
    if let Some(fields) = p.fields.take() {
        if fields.iter().any(|f| f == "*") {
            p.fields = None; // wildcard = all fields
        } else {
            let mut out: Vec<String> = Vec::with_capacity(fields.len());
            for f in fields {
                if !is_identifier(&f) {
                    return Err(AuthError::invalid(format!("invalid field name '{f}'")));
                }
                if !out.contains(&f) {
                    out.push(f);
                }
            }
            p.fields = Some(out);
        }
    }
    for (what, v) in [
        ("filter", &p.filter),
        ("validation", &p.validation),
        ("presets", &p.presets),
    ] {
        if let Some(v) = v
            && !matches!(v, Value::Object(_))
        {
            return Err(AuthError::invalid(format!("{what} must be a JSON object")));
        }
    }
    Ok(p)
}

/// Create a role on `conn` (with this id, or a new one). Nothing is reloaded:
/// a role without permissions changes no one's rights until users get it.
pub async fn create_role_in(
    conn: &mut PgConnection,
    id: Option<Uuid>,
    new: NewRole,
) -> Result<Role> {
    let name = validate_role_name(&new.name)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ochna_roles (id, name, description, admin_access, app_access, \
         approve_change_sets) VALUES (COALESCE($6, gen_random_uuid()), $1, $2, $3, $4, $5) \
         RETURNING {ROLE_COLUMNS}"
    )))
    .bind(&name)
    .bind(new.description.trim())
    .bind(new.admin_access)
    .bind(new.app_access)
    .bind(new.approve_change_sets.as_str())
    .bind(id)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| {
        if unique_violation(&e).is_some() {
            AuthError::RoleExists
        } else {
            e.into()
        }
    })?;
    Role::from_row(&row)
}

/// One stored role on `conn`, locked for the rest of the transaction.
pub async fn role_for_update_in(conn: &mut PgConnection, id: Uuid) -> Result<Option<Role>> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {ROLE_COLUMNS} FROM ochna_roles WHERE id = $1 FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .as_ref()
    .map(Role::from_row)
    .transpose()
}

/// Change a role on `conn` (the caller reloads the policy after its commit).
pub async fn update_role_in(conn: &mut PgConnection, id: Uuid, upd: RoleUpdate) -> Result<Role> {
    let name = upd.name.as_deref().map(validate_role_name).transpose()?;
    let current = role_for_update_in(conn, id)
        .await?
        .ok_or(AuthError::NotFound("role"))?;
    if current.is_system {
        if name.as_ref().is_some_and(|n| *n != current.name) {
            return Err(AuthError::invalid("the built-in role cannot be renamed"));
        }
        if upd.admin_access == Some(false) {
            return Err(AuthError::invalid(
                "the built-in role must keep administrator access",
            ));
        }
    }
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE ochna_roles SET name = COALESCE($2, name), \
         description = COALESCE($3, description), \
         admin_access = COALESCE($4, admin_access), \
         app_access = COALESCE($5, app_access), \
         approve_change_sets = COALESCE($6, approve_change_sets), updated_at = now() \
         WHERE id = $1 RETURNING {ROLE_COLUMNS}"
    )))
    .bind(id)
    .bind(name)
    .bind(upd.description.as_deref().map(str::trim))
    .bind(upd.admin_access)
    .bind(upd.app_access)
    .bind(upd.approve_change_sets.map(|l| l.as_str()))
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| {
        if unique_violation(&e).is_some() {
            AuthError::RoleExists
        } else {
            e.into()
        }
    })?;
    Role::from_row(&row)
}

/// Delete a role on `conn` (see [`AuthService::delete_role`]; the caller
/// reloads the policy after its commit).
pub async fn delete_role_in(conn: &mut PgConnection, id: Uuid) -> Result<()> {
    // A savepoint, so a refused delete leaves the caller's transaction usable.
    sqlx::query("SAVEPOINT ochna_delete_role")
        .execute(&mut *conn)
        .await?;
    let res = sqlx::query("DELETE FROM ochna_roles WHERE id = $1 AND NOT is_system")
        .bind(id)
        .execute(&mut *conn)
        .await;
    let res = match res {
        Ok(r) => r,
        Err(e) => {
            sqlx::query("ROLLBACK TO SAVEPOINT ochna_delete_role")
                .execute(&mut *conn)
                .await?;
            return Err(if is_fk_violation(&e) {
                AuthError::RoleInUse
            } else {
                e.into()
            });
        }
    };
    sqlx::query("RELEASE SAVEPOINT ochna_delete_role")
        .execute(&mut *conn)
        .await?;
    if res.rows_affected() == 0 {
        // Either missing or built-in.
        let is_system: Option<bool> =
            sqlx::query_scalar("SELECT is_system FROM ochna_roles WHERE id = $1")
                .bind(id)
                .fetch_optional(&mut *conn)
                .await?;
        return match is_system {
            None => Err(AuthError::NotFound("role")),
            Some(_) => Err(AuthError::RoleInUse),
        };
    }
    Ok(())
}

/// Replace the permissions of a role (`None` = Public) on `conn`, inside the
/// caller's transaction: validated, serialised per role, nothing reloaded
/// (the caller reloads the policy after its commit). Used by
/// [`AuthService::set_permissions`] and by change sets.
pub async fn replace_permissions_in(
    tx: &mut PgConnection,
    role_id: Option<Uuid>,
    permissions: Vec<PermissionInput>,
) -> Result<Vec<PermissionRecord>> {
    let mut prepared = Vec::with_capacity(permissions.len());
    let mut seen = std::collections::HashSet::new();
    for p in permissions {
        let p = validate_permission(p)?;
        if !seen.insert((p.collection.clone(), p.action)) {
            return Err(AuthError::DuplicatePermission);
        }
        prepared.push(p);
    }

    // Serialise writers for the same role.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "ochna_auth:perm:{}",
            role_id.map(|r| r.to_string()).unwrap_or_default()
        ))
        .execute(&mut *tx)
        .await?;
    if let Some(role) = role_id {
        let exists: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM ochna_roles WHERE id = $1 FOR SHARE")
                .bind(role)
                .fetch_optional(&mut *tx)
                .await?;
        if exists.is_none() {
            return Err(AuthError::NotFound("role"));
        }
    }
    sqlx::query("DELETE FROM ochna_permissions WHERE role_id IS NOT DISTINCT FROM $1")
        .bind(role_id)
        .execute(&mut *tx)
        .await?;
    let mut out = Vec::with_capacity(prepared.len());
    for p in prepared {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO ochna_permissions \
             (id, role_id, collection, action, fields, filter, validation, presets) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(id)
        .bind(role_id)
        .bind(&p.collection)
        .bind(p.action.as_str())
        .bind(&p.fields)
        .bind(&p.filter)
        .bind(&p.validation)
        .bind(&p.presets)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            if unique_violation(&e).is_some() {
                AuthError::DuplicatePermission
            } else {
                e.into()
            }
        })?;
        out.push(PermissionRecord {
            id,
            role_id,
            collection: p.collection,
            action: p.action,
            fields: p.fields,
            filter: p.filter,
            validation: p.validation,
            presets: p.presets,
        });
    }
    Ok(out)
}

/// The stored permissions of a role (`None` = Public) on `conn`, in the form
/// [`replace_permissions_in`] takes (the inverse of a change set's
/// permission operation).
pub async fn permission_inputs_in(
    conn: &mut PgConnection,
    role_id: Option<Uuid>,
) -> Result<Vec<PermissionInput>> {
    let rows = sqlx::query(
        "SELECT collection, action, fields, filter, validation, presets \
         FROM ochna_permissions WHERE role_id IS NOT DISTINCT FROM $1 \
         ORDER BY collection, action",
    )
    .bind(role_id)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(PermissionInput {
                collection: row.try_get("collection")?,
                action: row.try_get::<String, _>("action")?.parse()?,
                fields: row.try_get("fields")?,
                filter: row.try_get("filter")?,
                validation: row.try_get("validation")?,
                presets: row.try_get("presets")?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::policy::Action;

    #[test]
    fn role_name_rules() {
        assert_eq!(validate_role_name("  Editors ").unwrap(), "Editors");
        assert!(validate_role_name("").is_err());
        assert!(validate_role_name("   ").is_err());
        assert!(validate_role_name(&"x".repeat(101)).is_err());
        assert!(validate_role_name("public").is_err());
        assert!(validate_role_name("ADMINISTRATOR").is_err());
        assert!(validate_role_name("a\nb").is_err());
    }

    #[test]
    fn permission_validation() {
        let ok = PermissionInput {
            fields: Some(vec!["title".into(), "title".into(), "body".into()]),
            filter: Some(json!({"a": 1})),
            ..PermissionInput::new("articles", Action::Read)
        };
        let ok = validate_permission(ok).unwrap();
        assert_eq!(ok.fields, Some(vec!["title".into(), "body".into()]));

        let star = PermissionInput {
            fields: Some(vec!["*".into()]),
            ..PermissionInput::new("articles", Action::Read)
        };
        assert_eq!(validate_permission(star).unwrap().fields, None);

        for bad_collection in ["", "Articles", "a-b", "1a", "a b", "a;drop"] {
            assert!(
                validate_permission(PermissionInput::new(bad_collection, Action::Read)).is_err(),
                "{bad_collection}"
            );
        }
        let bad_field = PermissionInput {
            fields: Some(vec!["ok".into(), "bad field".into()]),
            ..PermissionInput::new("a", Action::Read)
        };
        assert!(validate_permission(bad_field).is_err());
        let bad_filter = PermissionInput {
            filter: Some(json!([1, 2])),
            ..PermissionInput::new("a", Action::Read)
        };
        assert!(validate_permission(bad_filter).is_err());
        let bad_presets = PermissionInput {
            presets: Some(json!("x")),
            ..PermissionInput::new("a", Action::Create)
        };
        assert!(validate_permission(bad_presets).is_err());
    }

    #[test]
    fn nullable_split() {
        assert_eq!(split_nullable::<i32>(None), (false, None));
        assert_eq!(split_nullable(Some(None::<i32>)), (true, None));
        assert_eq!(split_nullable(Some(Some(3))), (true, Some(3)));
    }
}
