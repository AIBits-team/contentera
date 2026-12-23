//! The stored plan, the known backups and what was done with them. When a
//! backup is due and which ones may go is decided by the server.

use chrono::{DateTime, Utc};
use contentera_connect_macros::served;
use contentera_query::QueryError;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, FromRow};
use uuid::Uuid;

use super::Manifest;
use crate::{PostgresConnector, session::OpenSession};

type Result<T> = std::result::Result<T, QueryError>;

#[derive(Debug, Clone, PartialEq, Serialize, FromRow, serde::Deserialize)]
pub struct PlanRow {
    /// `hour`, `day`, `week` or `never`.
    pub every: String,
    /// In UTC, like `weekday` (1 is Monday).
    pub hour: i16,
    pub weekday: i16,
    pub keep_days: i32,
    pub keep_months: i32,
    pub check_weekly: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, FromRow, serde::Deserialize)]
pub struct BackupRow {
    pub name: String,
    pub taken_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    /// The version of Contentera that made it.
    pub version: String,
    pub bytes: i64,
    /// Which databases, with their sizes and numbers of rows.
    pub parts: Value,
    /// The last test restore, and why it failed.
    pub checked_at: Option<DateTime<Utc>>,
    pub check_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, FromRow, serde::Deserialize)]
pub struct RunRow {
    pub id: Uuid,
    /// `backup`, `check`, `restore` or `delete`.
    pub kind: String,
    /// `waiting`, `running`, `done` or `failed`.
    pub state: String,
    pub backup: Option<String>,
    /// `None`: the plan.
    pub asked_by: Option<Uuid>,
    pub asked_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub result: Option<Value>,
}

const PLAN: &str = "every, hour, weekday, keep_days, keep_months, check_weekly, updated_at";
const BACKUP: &str = "name, taken_at, finished_at, version, bytes, parts, checked_at, check_error";
const RUN: &str =
    "id, kind, state, backup, asked_by, asked_at, started_at, finished_at, error, result";

#[served(Database)]
impl PostgresConnector {
    #[reads]
    pub async fn backup_plan(&self) -> Result<PlanRow> {
        let sql = format!("SELECT {PLAN} FROM ochna_backup_plan");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .fetch_one(&self.pool)
            .await?)
    }

    /// The known backups, newest first.
    #[reads]
    pub async fn backups(&self) -> Result<Vec<BackupRow>> {
        let sql = format!("SELECT {BACKUP} FROM ochna_backups ORDER BY taken_at DESC, name DESC");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .fetch_all(&self.pool)
            .await?)
    }

    /// Remember a backup. One that is known already stays as it is.
    pub async fn add_backup(&self, m: &Manifest) -> Result<()> {
        sqlx::query(
            "INSERT INTO ochna_backups (name, taken_at, finished_at, version, bytes, parts) \
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (name) DO NOTHING",
        )
        .bind(&m.name)
        .bind(m.taken_at)
        .bind(m.finished_at)
        .bind(&m.version)
        .bind(m.bytes() as i64)
        .bind(json!(m.parts))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Forget the backups that are no longer in the storage.
    pub async fn keep_backups(&self, stored: &[String]) -> Result<()> {
        sqlx::query("DELETE FROM ochna_backups WHERE name <> ALL($1)")
            .bind(stored)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn drop_backup(&self, name: &str) -> Result<()> {
        sqlx::query("DELETE FROM ochna_backups WHERE name = $1")
            .bind(name)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn set_backup_checked(&self, name: &str, error: Option<&str>) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_backups SET checked_at = now(), check_error = $2 WHERE name = $1",
        )
        .bind(name)
        .bind(error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The last runs, newest first.
    #[reads]
    pub async fn backup_runs(&self, limit: i64) -> Result<Vec<RunRow>> {
        let sql =
            format!("SELECT {RUN} FROM ochna_backup_runs ORDER BY asked_at DESC, id LIMIT $1");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(limit)
            .fetch_all(&self.pool)
            .await?)
    }

    /// Ask for something that the plan wants. The same thing never waits twice.
    pub async fn plan_backup_run(&self, kind: &str, backup: Option<&str>) -> Result<()> {
        sqlx::query(
            "INSERT INTO ochna_backup_runs (id, kind, backup) VALUES ($1, $2, $3) \
             ON CONFLICT DO NOTHING",
        )
        .bind(Uuid::new_v4())
        .bind(kind)
        .bind(backup)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Start the oldest waiting run.
    pub async fn start_backup_run(&self) -> Result<Option<RunRow>> {
        let sql = format!(
            "UPDATE ochna_backup_runs SET state = 'running', started_at = now() \
             WHERE id = (SELECT id FROM ochna_backup_runs WHERE state = 'waiting' \
                         ORDER BY asked_at, id LIMIT 1 FOR UPDATE SKIP LOCKED) \
             RETURNING {RUN}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .fetch_optional(&self.pool)
            .await?)
    }

    pub async fn end_backup_run(
        &self,
        id: Uuid,
        backup: Option<&str>,
        end: std::result::Result<Option<Value>, String>,
    ) -> Result<()> {
        let (state, result, error) = match end {
            Ok(result) => ("done", result, None),
            Err(error) => ("failed", None, Some(error)),
        };
        sqlx::query(
            "UPDATE ochna_backup_runs SET state = $2, backup = coalesce($3, backup), \
                    result = $4, error = $5, finished_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(state)
        .bind(backup)
        .bind(result)
        .bind(error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Runs that no copy of the server works on any more have failed. Only
    /// the leader may call this, before it starts one itself. Old runs go.
    pub async fn tidy_backup_runs(&self, reason: &str) -> Result<u64> {
        let ended = sqlx::query(
            "UPDATE ochna_backup_runs SET state = 'failed', error = $1, finished_at = now() \
             WHERE state = 'running'",
        )
        .bind(reason)
        .execute(&self.pool)
        .await?;
        sqlx::query("DELETE FROM ochna_backup_runs WHERE asked_at < now() - interval '90 days'")
            .execute(&self.pool)
            .await?;
        Ok(ended.rows_affected())
    }
}

/// What a person asked for commits together with its activity entry.
#[served(Session)]
impl OpenSession {
    pub async fn set_backup_plan(&mut self, plan: &PlanRow, by: Uuid) -> Result<PlanRow> {
        let sql = format!(
            "UPDATE ochna_backup_plan SET every = $1, hour = $2, weekday = $3, keep_days = $4, \
                    keep_months = $5, check_weekly = $6, updated_at = now(), updated_by = $7 \
             RETURNING {PLAN}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(&plan.every)
            .bind(plan.hour)
            .bind(plan.weekday)
            .bind(plan.keep_days)
            .bind(plan.keep_months)
            .bind(plan.check_weekly)
            .bind(by)
            .fetch_one(self.conn())
            .await?)
    }

    /// `None` when the same thing waits already.
    pub async fn ask_backup_run(
        &mut self,
        kind: &str,
        backup: Option<&str>,
        by: Uuid,
    ) -> Result<Option<RunRow>> {
        let sql = format!(
            "INSERT INTO ochna_backup_runs (id, kind, backup, asked_by) VALUES ($1, $2, $3, $4) \
             ON CONFLICT DO NOTHING RETURNING {RUN}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(Uuid::new_v4())
            .bind(kind)
            .bind(backup)
            .bind(by)
            .fetch_optional(self.conn())
            .await?)
    }
}
