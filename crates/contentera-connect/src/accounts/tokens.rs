//! Tokens, stored as hashes only: the refresh tokens of signed-in users, and
//! the long-lived tokens of users and agents.

use contentera_connect_macros::served;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::{AssertSqlSafe, FromRow, PgConnection};
use uuid::Uuid;

use super::{
    Result, has_code,
    users::{SIGN_IN, SignInRow},
};
use crate::{PostgresConnector, session::OpenSession};

/// Whose long-lived token it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TokenOf {
    User,
    Agent,
}

impl TokenOf {
    /// The table, and its column that names the owner.
    fn table(self) -> (&'static str, &'static str) {
        match self {
            TokenOf::User => ("ochna_api_tokens", "user_id"),
            TokenOf::Agent => ("ochna_agent_tokens", "agent_id"),
        }
    }
}

/// A long-lived token as listed.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct TokenRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub name: String,
    pub prefix: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

fn columns(owner: &str) -> String {
    format!(
        "id, {owner} AS owner_id, name, prefix, created_at, expires_at, last_used_at, revoked_at"
    )
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct NewTokenRow<'a> {
    pub owner_id: Uuid,
    pub name: &'a str,
    #[serde(with = "serde_bytes")]
    pub hash: &'a [u8],
    pub prefix: &'a str,
    pub expires_at: Option<DateTime<Utc>>,
}

/// The state of a long-lived token that someone presents.
#[derive(Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct TokenState {
    pub token_id: Uuid,
    pub token_hash: Vec<u8>,
    pub revoked: bool,
    pub expired: bool,
    /// Its last use is a minute ago or more.
    pub touch: bool,
}

/// `t` is the token.
pub(super) const TOKEN_STATE: &str = "t.id AS token_id, t.token_hash, \
     t.revoked_at IS NOT NULL AS revoked, COALESCE(t.expires_at <= now(), false) AS expired, \
     (t.last_used_at IS NULL OR t.last_used_at < now() - interval '1 minute') AS touch";

#[derive(Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct UserTokenRow {
    #[sqlx(flatten)]
    pub token: TokenState,
    #[sqlx(flatten)]
    pub user: SignInRow,
}

/// A refresh token that someone presents. All tokens that followed from one
/// login are a family: that login's session.
#[derive(Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct RefreshTokenRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub family_id: Uuid,
    pub token_hash: Vec<u8>,
    pub revoked: bool,
    pub replaced: bool,
    pub expired: bool,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct NewRefreshToken<'a> {
    pub user_id: Uuid,
    pub family_id: Uuid,
    #[serde(with = "serde_bytes")]
    pub hash: &'a [u8],
    pub ttl: Duration,
    #[serde(borrow)]
    pub user_agent: Option<&'a str>,
    #[serde(borrow)]
    pub ip: Option<&'a str>,
}

async fn add_refresh_token(conn: &mut PgConnection, new: NewRefreshToken<'_>) -> Result<Uuid> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO ochna_refresh_tokens \
         (id, user_id, token_hash, family_id, expires_at, user_agent, ip) \
         VALUES ($1, $2, $3, $4, now() + make_interval(secs => $5), $6, $7)",
    )
    .bind(id)
    .bind(new.user_id)
    .bind(new.hash)
    .bind(new.family_id)
    .bind(new.ttl.as_secs_f64())
    .bind(new.user_agent)
    .bind(new.ip)
    .execute(conn)
    .await?;
    Ok(id)
}

async fn end_family(conn: &mut PgConnection, family: Uuid) -> Result<()> {
    sqlx::query(
        "UPDATE ochna_refresh_tokens SET revoked_at = now() \
         WHERE family_id = $1 AND revoked_at IS NULL",
    )
    .bind(family)
    .execute(conn)
    .await?;
    Ok(())
}

#[served(Database)]
impl PostgresConnector {
    /// Newest first.
    #[reads]
    pub async fn tokens(&self, of: TokenOf, owner: Uuid) -> Result<Vec<TokenRow>> {
        let (table, by) = of.table();
        let sql = format!(
            "SELECT {} FROM {table} WHERE {by} = $1 ORDER BY created_at DESC",
            columns(by)
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(owner)
            .fetch_all(&self.pool)
            .await?)
    }

    /// `None` when there is no such owner.
    pub async fn add_token(&self, of: TokenOf, new: NewTokenRow<'_>) -> Result<Option<TokenRow>> {
        let (table, by) = of.table();
        let sql = format!(
            "INSERT INTO {table} ({by}, name, token_hash, prefix, expires_at) \
             VALUES ($1, $2, $3, $4, $5) RETURNING {}",
            columns(by)
        );
        let added = sqlx::query_as(AssertSqlSafe(sql))
            .bind(new.owner_id)
            .bind(new.name)
            .bind(new.hash)
            .bind(new.prefix)
            .bind(new.expires_at)
            .fetch_one(&self.pool)
            .await;
        match added {
            Ok(token) => Ok(Some(token)),
            Err(e) if has_code(&e, &["23503", "23001"]) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Of any owner, or only of this one. Revoking twice changes nothing;
    /// `false` when there is no such token.
    pub async fn revoke_token(&self, of: TokenOf, id: Uuid, owner: Option<Uuid>) -> Result<bool> {
        let (table, by) = of.table();
        let sql = format!(
            "UPDATE {table} SET revoked_at = COALESCE(revoked_at, now()) \
             WHERE id = $1 AND ($2::uuid IS NULL OR {by} = $2)"
        );
        let done = sqlx::query(AssertSqlSafe(sql))
            .bind(id)
            .bind(owner)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Remember when the token was used last: now.
    pub async fn token_used(&self, of: TokenOf, id: Uuid) -> Result<()> {
        let sql = format!(
            "UPDATE {} SET last_used_at = now() WHERE id = $1",
            of.table().0
        );
        sqlx::query(AssertSqlSafe(sql))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// A user's token with the user it acts for.
    #[reads]
    pub async fn user_token(&self, hash: &[u8]) -> Result<Option<UserTokenRow>> {
        let sql = format!(
            "SELECT {TOKEN_STATE}, {SIGN_IN} FROM ochna_api_tokens t \
             JOIN ochna_users u ON u.id = t.user_id \
             LEFT JOIN ochna_roles r ON r.id = u.role_id WHERE t.token_hash = $1"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(hash)
            .fetch_optional(&self.pool)
            .await?)
    }

    pub async fn add_refresh_token(&self, new: NewRefreshToken<'_>) -> Result<Uuid> {
        add_refresh_token(&mut *self.pool.acquire().await?, new).await
    }

    /// The family of a refresh token, also when it is revoked.
    #[reads]
    pub async fn refresh_token_family(&self, hash: &[u8]) -> Result<Option<Uuid>> {
        Ok(
            sqlx::query_scalar("SELECT family_id FROM ochna_refresh_tokens WHERE token_hash = $1")
                .bind(hash)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    /// Revoke all refresh tokens of a family.
    pub async fn end_token_family(&self, family: Uuid) -> Result<()> {
        end_family(&mut *self.pool.acquire().await?, family).await
    }

    /// Returns how many there were.
    pub async fn purge_refresh_tokens(&self) -> Result<u64> {
        let done = sqlx::query("DELETE FROM ochna_refresh_tokens WHERE expires_at < now()")
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected())
    }
}

#[served(Session)]
impl OpenSession {
    /// Nobody else can use the token until the end of the session.
    pub async fn lock_refresh_token(&mut self, hash: &[u8]) -> Result<Option<RefreshTokenRow>> {
        Ok(sqlx::query_as(
            "SELECT id, user_id, family_id, token_hash, revoked_at IS NOT NULL AS revoked, \
             replaced_by IS NOT NULL AS replaced, expires_at <= now() AS expired \
             FROM ochna_refresh_tokens WHERE token_hash = $1 FOR UPDATE",
        )
        .bind(hash)
        .fetch_optional(self.conn())
        .await?)
    }

    /// Add a refresh token in place of `old`, which is used up.
    pub async fn replace_refresh_token(
        &mut self,
        old: Uuid,
        new: NewRefreshToken<'_>,
    ) -> Result<()> {
        let conn = self.conn();
        let id = add_refresh_token(conn, new).await?;
        sqlx::query(
            "UPDATE ochna_refresh_tokens SET revoked_at = now(), replaced_by = $2 WHERE id = $1",
        )
        .bind(old)
        .bind(id)
        .execute(conn)
        .await?;
        Ok(())
    }

    /// Revoke all refresh tokens of a family.
    pub async fn end_token_family(&mut self, family: Uuid) -> Result<()> {
        end_family(self.conn(), family).await
    }

    /// Revoke all refresh tokens of a user. Returns the family of each.
    pub async fn revoke_refresh_tokens(&mut self, user: Uuid) -> Result<Vec<Uuid>> {
        Ok(sqlx::query_scalar(
            "UPDATE ochna_refresh_tokens SET revoked_at = now() \
             WHERE user_id = $1 AND revoked_at IS NULL RETURNING family_id",
        )
        .bind(user)
        .fetch_all(self.conn())
        .await?)
    }
}
