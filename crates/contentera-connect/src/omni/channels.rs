//! Connected accounts. Their credentials are sealed before they get here, and
//! only [`ChannelSecretRow`] carries them.

use chrono::{DateTime, Utc};
use contentera_connect_macros::served;
use contentera_query::QueryError;
use serde::Serialize;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow};
use uuid::Uuid;

use super::Result;
use crate::{PostgresConnector, session::OpenSession};

#[derive(Debug, Clone, Serialize, FromRow, serde::Deserialize)]
pub struct ChannelRecord {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub status: String,
    pub config: Value,
    pub account_label: Option<String>,
    pub rate_per_minute: i32,
    pub burst: i32,
    pub backoff_until: Option<DateTime<Utc>>,
    pub consecutive_failures: i32,
    pub last_ok_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub last_error_at: Option<DateTime<Utc>>,
    /// `ok` or `unavailable` (the token lacks the analytics permission; re-key it).
    pub metrics_status: String,
    pub metrics_error: Option<String>,
    /// Reads per month cap for platforms that charge per read (`null` = the platform default).
    pub metrics_monthly_reads: Option<i32>,
    pub created_by: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const COLUMNS: &str = "id, kind, name, status, config, account_label, \
    rate_per_minute, burst, backoff_until, consecutive_failures, last_ok_at, last_error, \
    last_error_at, metrics_status, metrics_error, metrics_monthly_reads, created_by, created_at, updated_at";

/// What it takes to call the platform. `credentials` are sealed.
#[derive(Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct ChannelSecretRow {
    pub kind: String,
    pub config: Value,
    pub credentials: String,
}

/// What a post is checked against.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct ChannelTarget {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub config: Value,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct NewChannelRow {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub config: Value,
    pub credentials: String,
    pub account_label: String,
    pub rate_per_minute: i32,
    pub burst: i32,
    pub created_by: Value,
}

/// All that can be edited of a channel.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct ChannelWrite {
    pub name: String,
    pub status: String,
    pub config: Value,
    /// `None` keeps the stored ones. New ones forget earlier errors.
    pub credentials: Option<String>,
    pub account_label: Option<String>,
    pub rate_per_minute: i32,
    pub burst: i32,
    pub metrics_monthly_reads: Option<i32>,
}

/// `None` when the name is taken.
fn unless_taken(
    written: std::result::Result<ChannelRecord, sqlx::Error>,
) -> Result<Option<ChannelRecord>> {
    match written.map_err(QueryError::from) {
        Ok(channel) => Ok(Some(channel)),
        Err(QueryError::Conflict { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

#[served(Database)]
impl PostgresConnector {
    /// By name.
    #[reads]
    pub async fn channels(&self, limit: i64, offset: i64) -> Result<Vec<ChannelRecord>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM ochna_omni_channels ORDER BY lower(name) LIMIT $1 OFFSET $2"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await?)
    }

    #[reads]
    pub async fn channel(&self, id: Uuid) -> Result<Option<ChannelRecord>> {
        let sql = format!("SELECT {COLUMNS} FROM ochna_omni_channels WHERE id = $1");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    #[reads]
    pub async fn channel_secret(&self, id: Uuid) -> Result<Option<ChannelSecretRow>> {
        Ok(sqlx::query_as(
            "SELECT kind, config, credentials FROM ochna_omni_channels WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// The sealed credentials of every channel.
    #[reads]
    pub async fn sealed_credentials(&self) -> Result<Vec<(Uuid, String)>> {
        Ok(
            sqlx::query_as("SELECT id, credentials FROM ochna_omni_channels")
                .fetch_all(&self.pool)
                .await?,
        )
    }

    /// Store the same credentials sealed anew. `false` when they were changed
    /// meanwhile.
    pub async fn reseal_credentials(&self, id: Uuid, old: &str, new: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE ochna_omni_channels SET credentials = $2 WHERE id = $1 AND credentials = $3",
        )
        .bind(id)
        .bind(new)
        .bind(old)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// The platform accepted the credentials.
    pub async fn set_channel_valid(&self, id: Uuid, label: &str) -> Result<Option<ChannelRecord>> {
        let sql = format!(
            "UPDATE ochna_omni_channels SET account_label = $2, last_ok_at = now(), last_error = NULL, \
             status = CASE WHEN status = 'credentials_invalid' THEN 'active' ELSE status END, \
             metrics_status = 'ok', metrics_error = NULL, \
             updated_at = now() WHERE id = $1 RETURNING {COLUMNS}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .bind(label)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// The check failed. `refused`: the platform does not accept the
    /// credentials, so nothing is sent until they are replaced.
    pub async fn set_channel_failed(&self, id: Uuid, error: &str, refused: bool) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_channels SET last_error = $2, last_error_at = now(), \
             status = CASE WHEN $3 AND status = 'active' THEN 'credentials_invalid' ELSE status END, \
             updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(error)
        .bind(refused)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// How many channels wait for new credentials.
    #[reads]
    pub async fn count_refused_channels(&self) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT count(*) FROM ochna_omni_channels WHERE status = 'credentials_invalid'",
        )
        .fetch_one(&self.pool)
        .await?)
    }
}

#[served(Session)]
impl OpenSession {
    /// `None` when the name is taken; the session can then only be rolled
    /// back.
    pub async fn add_channel(&mut self, new: &NewChannelRow) -> Result<Option<ChannelRecord>> {
        let sql = format!(
            "INSERT INTO ochna_omni_channels \
             (id, kind, name, config, credentials, account_label, rate_per_minute, burst, bucket_tokens, last_ok_at, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, now(), $9) RETURNING {COLUMNS}"
        );
        unless_taken(
            sqlx::query_as(AssertSqlSafe(sql))
                .bind(new.id)
                .bind(&new.kind)
                .bind(&new.name)
                .bind(&new.config)
                .bind(&new.credentials)
                .bind(&new.account_label)
                .bind(new.rate_per_minute)
                .bind(new.burst)
                .bind(&new.created_by)
                .fetch_one(self.conn())
                .await,
        )
    }

    /// `None` when the name is taken; the session can then only be rolled
    /// back.
    pub async fn write_channel(
        &mut self,
        id: Uuid,
        write: &ChannelWrite,
    ) -> Result<Option<ChannelRecord>> {
        let sql = format!(
            "UPDATE ochna_omni_channels SET name = $2, status = $3, config = $4, \
             credentials = COALESCE($5, credentials), account_label = $6, rate_per_minute = $7, burst = $8, \
             bucket_tokens = LEAST(bucket_tokens, $8::float8), \
             backoff_until = CASE WHEN $9 THEN NULL ELSE backoff_until END, \
             consecutive_failures = CASE WHEN $9 THEN 0 ELSE consecutive_failures END, \
             last_error = CASE WHEN $9 THEN NULL ELSE last_error END, \
             metrics_status = CASE WHEN $9 THEN 'ok' ELSE metrics_status END, \
             metrics_error = CASE WHEN $9 THEN NULL ELSE metrics_error END, \
             metrics_backoff_until = CASE WHEN $9 THEN NULL ELSE metrics_backoff_until END, \
             metrics_monthly_reads = $10, \
             updated_at = now() WHERE id = $1 RETURNING {COLUMNS}"
        );
        unless_taken(
            sqlx::query_as(AssertSqlSafe(sql))
                .bind(id)
                .bind(&write.name)
                .bind(&write.status)
                .bind(&write.config)
                .bind(&write.credentials)
                .bind(&write.account_label)
                .bind(write.rate_per_minute)
                .bind(write.burst)
                .bind(write.credentials.is_some())
                .bind(write.metrics_monthly_reads)
                .fetch_one(self.conn())
                .await,
        )
    }

    /// Hold a channel until the session ends. Returns its name.
    pub async fn lock_channel(&mut self, id: Uuid) -> Result<Option<String>> {
        Ok(
            sqlx::query_scalar("SELECT name FROM ochna_omni_channels WHERE id = $1 FOR UPDATE")
                .bind(id)
                .fetch_optional(self.conn())
                .await?,
        )
    }

    /// Whether a delivery or a post that waits for approval names it.
    pub async fn is_channel_used(&mut self, id: Uuid) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM ochna_omni_deliveries WHERE channel_id = $1) \
                 OR EXISTS (SELECT 1 FROM ochna_omni_posts \
                            WHERE $1 = ANY (channel_ids) AND status = 'pending_approval')",
        )
        .bind(id)
        .fetch_one(self.conn())
        .await?)
    }

    pub async fn drop_channel(&mut self, id: Uuid) -> Result<()> {
        sqlx::query("DELETE FROM ochna_omni_channels WHERE id = $1")
            .bind(id)
            .execute(self.conn())
            .await?;
        Ok(())
    }

    /// Those of `ids` that exist.
    pub async fn channel_targets(&mut self, ids: &[Uuid]) -> Result<Vec<ChannelTarget>> {
        Ok(sqlx::query_as(
            "SELECT id, name, kind, config FROM ochna_omni_channels WHERE id = ANY($1)",
        )
        .bind(ids)
        .fetch_all(self.conn())
        .await?)
    }

    /// Let a channel send again although it was told to wait.
    pub async fn end_channel_backoff(&mut self, id: Uuid) -> Result<()> {
        sqlx::query("UPDATE ochna_omni_channels SET backoff_until = NULL WHERE id = $1")
            .bind(id)
            .execute(self.conn())
            .await?;
        Ok(())
    }
}
