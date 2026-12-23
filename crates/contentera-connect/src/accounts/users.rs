//! Users and how they sign in with a password.

use chrono::{DateTime, Utc};
use contentera_connect_macros::served;
use sqlx::{AssertSqlSafe, FromRow, PgConnection};
use uuid::Uuid;

use super::{Result, has_code};
use crate::{PostgresConnector, session::OpenSession};

/// Never carries the password hash.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct UserRow {
    pub id: Uuid,
    pub email: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub status: String,
    pub role_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_login_at: Option<DateTime<Utc>>,
}

const USER: &str = "id, email, first_name, last_name, status, role_id, created_at, updated_at, \
     last_login_at";

/// What signing in needs. Not `Debug`: it carries the password hash.
#[derive(Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct SignInRow {
    pub id: Uuid,
    pub email: String,
    pub password_hash: Option<String>,
    pub status: String,
    pub role_id: Option<Uuid>,
    /// The rights of the role.
    pub admin: bool,
    pub app: bool,
}

/// `u` is the user, `r` the role.
pub(super) const SIGN_IN: &str = "u.id, u.email, u.password_hash, u.status, u.role_id, \
     COALESCE(r.admin_access, false) AS admin, COALESCE(r.app_access, false) AS app";

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct NewUserRow<'a> {
    pub email: &'a str,
    #[serde(borrow)]
    pub password_hash: Option<&'a str>,
    #[serde(borrow)]
    pub first_name: Option<&'a str>,
    #[serde(borrow)]
    pub last_name: Option<&'a str>,
    pub status: &'a str,
    pub role_id: Option<Uuid>,
}

/// `None` keeps what is stored, `Some(None)` clears it.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct UserChange<'a> {
    #[serde(borrow)]
    pub email: Option<&'a str>,
    #[serde(borrow, with = "contentera_core::twice")]
    pub first_name: Option<Option<&'a str>>,
    #[serde(borrow, with = "contentera_core::twice")]
    pub last_name: Option<Option<&'a str>>,
    #[serde(with = "contentera_core::twice")]
    pub role_id: Option<Option<Uuid>>,
    #[serde(borrow)]
    pub status: Option<&'a str>,
}

/// What became of a user that should be stored. After a refusal a session
/// can only be rolled back (to a savepoint).
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum UserWrite {
    Stored(UserRow),
    /// There is no such user.
    Missing,
    EmailTaken,
    NoSuchRole,
}

fn written(result: sqlx::Result<Option<UserRow>>) -> Result<UserWrite> {
    match result {
        Ok(Some(user)) => Ok(UserWrite::Stored(user)),
        Ok(None) => Ok(UserWrite::Missing),
        Err(e) if has_code(&e, &["23505"]) => Ok(UserWrite::EmailTaken),
        Err(e) if has_code(&e, &["23503", "23001"]) => Ok(UserWrite::NoSuchRole),
        Err(e) => Err(e.into()),
    }
}

async fn add(conn: &mut PgConnection, new: NewUserRow<'_>) -> Result<UserWrite> {
    let sql = format!(
        "INSERT INTO ochna_users (email, password_hash, first_name, last_name, status, role_id) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING {USER}"
    );
    let added = sqlx::query_as(AssertSqlSafe(sql))
        .bind(new.email)
        .bind(new.password_hash)
        .bind(new.first_name)
        .bind(new.last_name)
        .bind(new.status)
        .bind(new.role_id)
        .fetch_optional(conn)
        .await;
    written(added)
}

async fn sign_in(conn: &mut PgConnection, id: Uuid) -> Result<Option<SignInRow>> {
    let sql = format!(
        "SELECT {SIGN_IN} FROM ochna_users u LEFT JOIN ochna_roles r ON r.id = u.role_id \
         WHERE u.id = $1"
    );
    Ok(sqlx::query_as(AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(conn)
        .await?)
}

async fn has_users(conn: &mut PgConnection) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ochna_users)")
            .fetch_one(conn)
            .await?,
    )
}

#[served(Database)]
impl PostgresConnector {
    #[reads]
    pub async fn user(&self, id: Uuid) -> Result<Option<UserRow>> {
        let sql = format!("SELECT {USER} FROM ochna_users WHERE id = $1");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// `email` is in lower case, as stored.
    #[reads]
    pub async fn user_by_email(&self, email: &str) -> Result<Option<UserRow>> {
        let sql = format!("SELECT {USER} FROM ochna_users WHERE email = $1");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(email)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// By email.
    #[reads]
    pub async fn users(&self, limit: i64, offset: i64) -> Result<Vec<UserRow>> {
        let sql = format!("SELECT {USER} FROM ochna_users ORDER BY email LIMIT $1 OFFSET $2");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await?)
    }

    #[reads]
    pub async fn has_users(&self) -> Result<bool> {
        has_users(&mut *self.pool.acquire().await?).await
    }

    pub async fn add_user(&self, new: NewUserRow<'_>) -> Result<UserWrite> {
        add(&mut *self.pool.acquire().await?, new).await
    }

    #[reads]
    pub async fn sign_in(&self, id: Uuid) -> Result<Option<SignInRow>> {
        sign_in(&mut *self.pool.acquire().await?, id).await
    }

    /// `email` is in lower case, as stored.
    #[reads]
    pub async fn sign_in_by_email(&self, email: &str) -> Result<Option<SignInRow>> {
        let sql = format!(
            "SELECT {SIGN_IN} FROM ochna_users u LEFT JOIN ochna_roles r ON r.id = u.role_id \
             WHERE u.email = $1"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(email)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// Remember when the user signed in last: now.
    pub async fn signed_in(&self, id: Uuid) -> Result<()> {
        sqlx::query("UPDATE ochna_users SET last_login_at = now() WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Store a stronger hash of the same password, unless the password was
    /// changed since `old` was read.
    pub async fn rehash_password(&self, id: Uuid, old: &str, new: &str) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_users SET password_hash = $2 WHERE id = $1 AND password_hash = $3",
        )
        .bind(id)
        .bind(new)
        .bind(old)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[served(Session)]
impl OpenSession {
    /// Nodes that create the first administrator take turns.
    pub async fn lock_first_user(&mut self) -> Result<()> {
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(0x6f63_686e_6161_646d_i64) // 'ochnaadm'
            .execute(self.conn())
            .await?;
        Ok(())
    }

    /// The built-in administrator role of this name, created if it is
    /// missing. `None` when another role has the name.
    pub async fn administrator_role(&mut self, name: &str) -> Result<Option<Uuid>> {
        let conn = self.conn();
        sqlx::query(
            "INSERT INTO ochna_roles (name, description, admin_access, app_access, is_system) \
             VALUES ($1, 'Built-in administrator role', true, true, true) \
             ON CONFLICT (lower(name)) DO NOTHING",
        )
        .bind(name)
        .execute(&mut *conn)
        .await?;
        Ok(sqlx::query_scalar(
            "SELECT id FROM ochna_roles WHERE lower(name) = lower($1) AND is_system",
        )
        .bind(name)
        .fetch_optional(conn)
        .await?)
    }

    pub async fn has_users(&mut self) -> Result<bool> {
        has_users(self.conn()).await
    }

    pub async fn add_user(&mut self, new: NewUserRow<'_>) -> Result<UserWrite> {
        add(self.conn(), new).await
    }

    pub async fn sign_in(&mut self, id: Uuid) -> Result<Option<SignInRow>> {
        sign_in(self.conn(), id).await
    }

    pub async fn change_user(&mut self, id: Uuid, change: UserChange<'_>) -> Result<UserWrite> {
        let sql = format!(
            "UPDATE ochna_users SET email = COALESCE($2, email), \
             first_name = CASE WHEN $3 THEN $4 ELSE first_name END, \
             last_name = CASE WHEN $5 THEN $6 ELSE last_name END, \
             role_id = CASE WHEN $7 THEN $8 ELSE role_id END, \
             status = COALESCE($9, status), updated_at = now() \
             WHERE id = $1 RETURNING {USER}"
        );
        let changed = sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .bind(change.email)
            .bind(change.first_name.is_some())
            .bind(change.first_name.flatten())
            .bind(change.last_name.is_some())
            .bind(change.last_name.flatten())
            .bind(change.role_id.is_some())
            .bind(change.role_id.flatten())
            .bind(change.status)
            .fetch_optional(self.conn())
            .await;
        written(changed)
    }

    /// An invited user becomes active with their first password.
    pub async fn set_password(&mut self, id: Uuid, hash: &str) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_users SET password_hash = $2, updated_at = now(), \
             status = CASE WHEN status = 'invited' THEN 'active' ELSE status END WHERE id = $1",
        )
        .bind(id)
        .bind(hash)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// `false` when there is no such user.
    pub async fn drop_user(&mut self, id: Uuid) -> Result<bool> {
        let done = sqlx::query("DELETE FROM ochna_users WHERE id = $1")
            .bind(id)
            .execute(self.conn())
            .await?;
        Ok(done.rows_affected() > 0)
    }
}
