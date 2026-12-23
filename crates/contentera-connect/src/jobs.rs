//! Stored long jobs (ADR-031): the table is the truth about which job runs
//! where. What a job does is decided by the server.

use std::borrow::Cow;

use contentera_connect_macros::served;
use std::time::Duration;

use chrono::{DateTime, Utc};
use contentera_query::QueryError;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow};
use uuid::Uuid;

use crate::PostgresConnector;

type Result<T> = std::result::Result<T, QueryError>;

/// One stored job.
#[derive(Debug, Clone, PartialEq, FromRow, serde::Serialize, serde::Deserialize)]
pub struct JobRow {
    pub id: Uuid,
    pub capability: String,
    pub title: String,
    pub input: Value,
    pub author: Value,
    pub owner_id: Uuid,
    pub status: String,
    pub status_message: Option<String>,
    pub result: Option<Value>,
    pub error: Option<Value>,
    pub failure: Option<String>,
    pub cancel_requested: bool,
    pub attempts: i32,
    pub max_attempts: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
}

/// A job to store.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NewJobRow {
    pub id: Uuid,
    pub capability: String,
    pub title: String,
    pub input: Value,
    pub author: Value,
    pub owner_id: Uuid,
    pub max_attempts: i32,
    pub catalogue_version: i64,
    /// How long the job is kept.
    pub keep_for: Duration,
}

/// How an attempt ended.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct JobEnd {
    pub status: Cow<'static, str>,
    pub message: String,
    pub result: Option<Value>,
    pub error: Option<Value>,
    pub failure: Option<String>,
}

const COLUMNS: &str = "id, capability, title, input, author, owner_id, status, status_message, \
     result, error, failure, cancel_requested, attempts, max_attempts, created_at, updated_at, \
     expires_at";

#[served(Database)]
impl PostgresConnector {
    /// Store a job that no worker holds yet. Returns once it is committed.
    pub async fn add_job(&self, job: NewJobRow) -> Result<JobRow> {
        let sql = format!(
            "INSERT INTO ochna_jobs (id, capability, title, input, author, owner_id, max_attempts, \
             catalogue_version, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now() + make_interval(secs => $9)) \
             RETURNING {COLUMNS}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(job.id)
            .bind(job.capability)
            .bind(job.title)
            .bind(job.input)
            .bind(job.author)
            .bind(job.owner_id)
            .bind(job.max_attempts)
            .bind(job.catalogue_version)
            .bind(job.keep_for.as_secs_f64())
            .fetch_one(&self.pool)
            .await?)
    }

    #[reads]
    pub async fn job(&self, id: Uuid) -> Result<Option<JobRow>> {
        let sql = format!("SELECT {COLUMNS} FROM ochna_jobs WHERE id = $1");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// Cancel a job that no worker holds, or ask the worker that runs it to
    /// stop. A finished job stays as it is. `None` when there is no such job.
    pub async fn cancel_job(&self, id: Uuid) -> Result<Option<JobRow>> {
        let sql = format!(
            "UPDATE ochna_jobs SET cancel_requested = true, updated_at = now(), \
             status = CASE WHEN lease_until IS NULL OR lease_until < now() THEN 'cancelled' ELSE status END, \
             finished_at = CASE WHEN lease_until IS NULL OR lease_until < now() THEN now() ELSE finished_at END, \
             status_message = CASE WHEN lease_until IS NULL OR lease_until < now() \
                 THEN 'Cancelled before it ran.' ELSE 'Cancelling.' END \
             WHERE id = $1 AND status = 'working' RETURNING {COLUMNS}"
        );
        let changed = sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        match changed {
            Some(job) => Ok(Some(job)),
            None => self.job(id).await,
        }
    }

    /// Give job `id` (or with `None` the oldest job nobody holds) to
    /// `worker`: one more attempt, held for `lease`.
    pub async fn claim_job(
        &self,
        id: Option<Uuid>,
        worker: &str,
        lease: Duration,
    ) -> Result<Option<JobRow>> {
        // The columns of `c` would make plain names ambiguous.
        let columns = format!("j.{}", COLUMNS.replace(", ", ", j."));
        let sql = format!(
            "WITH c AS (SELECT id FROM ochna_jobs \
                 WHERE status = 'working' AND (lease_until IS NULL OR lease_until < now()) \
                   AND ($1::uuid IS NULL OR id = $1) \
                 ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED) \
             UPDATE ochna_jobs j SET attempts = j.attempts + 1, lease_owner = $2, \
                 lease_until = now() + make_interval(secs => $3), \
                 started_at = coalesce(j.started_at, now()), updated_at = now(), \
                 status_message = 'Running.' \
             FROM c WHERE j.id = c.id RETURNING {columns}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .bind(worker)
            .bind(lease.as_secs_f64())
            .fetch_optional(&self.pool)
            .await?)
    }

    /// Hold an attempt for another `lease`. `false` when it is no longer this
    /// worker's attempt (finished, or claimed again).
    pub async fn renew_job(
        &self,
        id: Uuid,
        attempt: i32,
        worker: &str,
        lease: Duration,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE ochna_jobs SET lease_until = now() + make_interval(secs => $3) \
             WHERE id = $1 AND attempts = $2 AND status = 'working' AND lease_owner = $4",
        )
        .bind(id)
        .bind(attempt)
        .bind(lease.as_secs_f64())
        .bind(worker)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// End an attempt. `false` when the job was finished or claimed again.
    pub async fn end_job(&self, id: Uuid, attempt: i32, end: JobEnd) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE ochna_jobs SET status = $3, status_message = $4, result = $5, error = $6, \
             failure = $7, lease_until = NULL, updated_at = now(), finished_at = now() \
             WHERE id = $1 AND attempts = $2 AND status = 'working'",
        )
        .bind(id)
        .bind(attempt)
        .bind(end.status)
        .bind(end.message)
        .bind(end.result)
        .bind(end.error)
        .bind(end.failure)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Delete finished jobs that were kept long enough.
    pub async fn purge_jobs(&self) -> Result<u64> {
        let done =
            sqlx::query("DELETE FROM ochna_jobs WHERE expires_at < now() AND status <> 'working'")
                .execute(&self.pool)
                .await?;
        Ok(done.rows_affected())
    }
}
