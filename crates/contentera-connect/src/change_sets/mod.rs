//! Where change sets (ADR-012) and the plugins they install are stored.
//!
//! The rows are plain: names and JSON documents. What they mean, and which
//! step may follow which, is decided by `contentera-changeset`.

use chrono::{DateTime, Utc};
use contentera_connect_macros::served;
use contentera_query::QueryError;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow, PgConnection, PgPool, types::Json};
use uuid::Uuid;

use crate::{
    PostgresConnector,
    migrations::{Migrations, Step},
    session::OpenSession,
};

type Result<T> = std::result::Result<T, QueryError>;

pub(crate) const MIGRATIONS: Migrations = Migrations {
    what: "change set",
    table: "ochna_changeset_migrations",
    lock: 0x6f63_686e_6163_6867, // 'ochnachg'
    steps: &[
        Step {
            name: "0001_change_sets",
            sql: include_str!("../../migrations/0001_change_sets.sql"),
        },
        Step {
            name: "0002_plugins",
            sql: include_str!("../../migrations/0002_plugins.sql"),
        },
        Step {
            name: "0003_review_events",
            sql: include_str!("../../migrations/0003_review_events.sql"),
        },
        Step {
            name: "0004_ext_ops",
            sql: include_str!("../../migrations/0004_ext_ops.sql"),
        },
        Step {
            name: "0005_jobs",
            sql: include_str!("../../migrations/0005_jobs.sql"),
        },
        Step {
            name: "0006_backups",
            sql: include_str!("../../migrations/0006_backups.sql"),
        },
        Step {
            name: "0007_ai",
            sql: include_str!("../../migrations/0007_ai.sql"),
        },
        Step {
            name: "0008_ai_host",
            sql: include_str!("../../migrations/0008_ai_host.sql"),
        },
    ],
};

/// Create or upgrade the tables of change sets and plugins. Returns the
/// names of the steps applied by this call.
pub async fn migrate(pool: &PgPool) -> contentera_core::Result<Vec<&'static str>> {
    MIGRATIONS.run(pool).await
}

/// A stored change set.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct ChangeSetRow {
    pub id: Uuid,
    pub title: String,
    pub reason: String,
    pub status: String,
    pub risk: String,
    pub author_kind: String,
    pub author_id: Uuid,
    pub on_behalf_of: Option<Uuid>,
    pub autonomy: Option<String>,
    pub base_schema_version: i64,
    /// `{}` when it was never planned.
    pub plan: Value,
    pub decision: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub decided_by: Option<Uuid>,
    pub decided_at: Option<DateTime<Utc>>,
    pub applied_at: Option<DateTime<Utc>>,
    pub undo_of: Option<Uuid>,
    pub error: Option<String>,
    /// In order.
    #[sqlx(skip)]
    pub ops: Vec<ChangeOpRow>,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct ChangeOpRow {
    pub seq: i32,
    pub kind: String,
    pub payload: Value,
    /// The operations that undo it, once it is applied.
    pub inverse: Option<Value>,
    pub class: String,
}

/// Announces every new or changed change set.
pub(crate) const REVIEW: &str = "ochna_review";

const COLUMNS: &str = "id, title, reason, status, risk, author_kind, author_id, on_behalf_of, \
     autonomy, base_schema_version, plan, decision, created_at, decided_by, decided_at, \
     applied_at, undo_of, error";

/// A change set to store, with its first plan.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NewChangeSet<'a> {
    pub id: Uuid,
    pub title: &'a str,
    pub reason: &'a str,
    /// `proposed`, or `rejected` when it was refused at once.
    pub status: &'a str,
    pub author_kind: &'a str,
    pub author_id: Uuid,
    pub on_behalf_of: Option<Uuid>,
    #[serde(borrow)]
    pub autonomy: Option<&'a str>,
    pub undo_of: Option<Uuid>,
    #[serde(borrow)]
    pub plan: PlanRow<'a>,
    /// Kind and payload of every operation; as many as `plan.classes`.
    #[serde(borrow)]
    pub ops: Vec<(&'a str, Value)>,
}

/// A plan and what was decided about it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PlanRow<'a> {
    pub base_schema_version: i64,
    pub risk: &'a str,
    pub plan: Value,
    pub decision: Value,
    #[serde(borrow)]
    pub error: Option<&'a str>,
    /// The class of every operation, in order.
    #[serde(borrow)]
    pub classes: Vec<&'a str>,
}

/// What happened to an operation that was applied.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AppliedOp<'a> {
    pub seq: usize,
    pub class: &'a str,
    pub inverse: Option<Value>,
}

/// Which change sets to list. `None` is any.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ChangeSetQuery<'a> {
    #[serde(borrow)]
    pub status: Option<&'a str>,
    #[serde(borrow)]
    pub risk: Option<&'a str>,
    pub author: Option<Uuid>,
    /// Sets of these people and of the agents that act for them.
    pub people: [Option<Uuid>; 2],
    pub agent: Option<Uuid>,
    pub limit: i64,
    pub offset: i64,
}

async fn ops(conn: &mut PgConnection, id: Uuid) -> Result<Vec<ChangeOpRow>> {
    Ok(sqlx::query_as(
        "SELECT seq, kind, payload, inverse, class FROM ochna_change_ops \
         WHERE change_set_id = $1 ORDER BY seq",
    )
    .bind(id)
    .fetch_all(conn)
    .await?)
}

async fn load(conn: &mut PgConnection, id: Uuid, lock: bool) -> Result<Option<ChangeSetRow>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM ochna_change_sets WHERE id = $1{}",
        if lock { " FOR UPDATE" } else { "" }
    );
    let row: Option<ChangeSetRow> = sqlx::query_as(AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
    let Some(mut row) = row else {
        return Ok(None);
    };
    row.ops = ops(conn, id).await?;
    Ok(Some(row))
}

/// The position of an operation as it is stored.
fn stored_seq(seq: usize) -> Result<i32> {
    i32::try_from(seq).map_err(|_| QueryError::Internal("too many operations".into()))
}

#[served(Database)]
impl PostgresConnector {
    #[reads]
    pub async fn change_set(&self, id: Uuid) -> Result<Option<ChangeSetRow>> {
        load(&mut *self.pool.acquire().await?, id, false).await
    }

    /// Newest first.
    #[reads]
    pub async fn change_sets(&self, q: ChangeSetQuery<'_>) -> Result<Vec<ChangeSetRow>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM ochna_change_sets \
             WHERE ($1::text IS NULL OR status = $1) AND ($2::uuid IS NULL OR author_id = $2) \
             AND ($5::uuid IS NULL OR author_id = $5 \
                  OR (author_kind = 'agent' AND on_behalf_of = $5)) \
             AND ($6::text IS NULL OR risk = $6) \
             AND ($7::uuid IS NULL OR author_id = $7 \
                  OR (author_kind = 'agent' AND on_behalf_of = $7)) \
             AND ($8::uuid IS NULL OR (author_kind = 'agent' AND author_id = $8)) \
             ORDER BY created_at DESC, id LIMIT $3 OFFSET $4"
        );
        let mut conn = self.pool.acquire().await?;
        let mut rows: Vec<ChangeSetRow> = sqlx::query_as(AssertSqlSafe(sql))
            .bind(q.status)
            .bind(q.author)
            .bind(q.limit)
            .bind(q.offset)
            .bind(q.people[0])
            .bind(q.risk)
            .bind(q.people[1])
            .bind(q.agent)
            .fetch_all(&mut *conn)
            .await?;
        for row in &mut rows {
            row.ops = ops(&mut conn, row.id).await?;
        }
        Ok(rows)
    }

    /// A proposed set could not be applied. Its session is rolled back, so
    /// this is a write of its own.
    pub async fn change_set_failed(
        &self,
        id: Uuid,
        error: &str,
        decided_by: Option<Uuid>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_change_sets SET status = 'failed', error = $2, decided_by = $3, \
             decided_at = now() WHERE id = $1 AND status = 'proposed'",
        )
        .bind(id)
        .bind(error)
        .bind(decided_by)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The package of an installed plugin.
    #[reads]
    pub async fn plugin(&self, name: &str) -> Result<Option<Value>> {
        Ok(
            sqlx::query_scalar("SELECT package FROM ochna_plugins WHERE name = $1")
                .bind(name)
                .fetch_optional(&self.pool)
                .await?,
        )
    }
}

#[served(Session)]
impl OpenSession {
    /// Store a new set. `false` when its id is taken: nothing is stored.
    pub async fn add_change_set(&mut self, set: NewChangeSet<'_>) -> Result<bool> {
        let conn = self.conn();
        let added = sqlx::query(
            "INSERT INTO ochna_change_sets (id, title, reason, status, risk, author_kind, \
             author_id, on_behalf_of, autonomy, base_schema_version, plan, decision, undo_of, \
             error, decided_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, \
             CASE WHEN $4 = 'rejected' THEN now() END) ON CONFLICT (id) DO NOTHING",
        )
        .bind(set.id)
        .bind(set.title)
        .bind(set.reason)
        .bind(set.status)
        .bind(set.plan.risk)
        .bind(set.author_kind)
        .bind(set.author_id)
        .bind(set.on_behalf_of)
        .bind(set.autonomy)
        .bind(set.plan.base_schema_version)
        .bind(set.plan.plan)
        .bind(set.plan.decision)
        .bind(set.undo_of)
        .bind(set.plan.error)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if added == 0 {
            return Ok(false);
        }
        for (seq, ((kind, payload), class)) in set.ops.iter().zip(&set.plan.classes).enumerate() {
            sqlx::query(
                "INSERT INTO ochna_change_ops (change_set_id, seq, kind, payload, class) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(set.id)
            .bind(stored_seq(seq)?)
            .bind(kind)
            .bind(payload)
            .bind(class)
            .execute(&mut *conn)
            .await?;
        }
        Ok(true)
    }

    /// Read a set and keep others from deciding it until this session ends.
    pub async fn lock_change_set(&mut self, id: Uuid) -> Result<Option<ChangeSetRow>> {
        load(self.conn(), id, true).await
    }

    pub async fn replan_change_set(&mut self, id: Uuid, plan: PlanRow<'_>) -> Result<()> {
        let conn = self.conn();
        sqlx::query(
            "UPDATE ochna_change_sets SET plan = $2, decision = $3, risk = $4, \
             base_schema_version = $5, error = $6 WHERE id = $1",
        )
        .bind(id)
        .bind(plan.plan)
        .bind(plan.decision)
        .bind(plan.risk)
        .bind(plan.base_schema_version)
        .bind(plan.error)
        .execute(&mut *conn)
        .await?;
        for (seq, class) in plan.classes.iter().enumerate() {
            sqlx::query(
                "UPDATE ochna_change_ops SET class = $3 WHERE change_set_id = $1 AND seq = $2",
            )
            .bind(id)
            .bind(stored_seq(seq)?)
            .bind(class)
            .execute(&mut *conn)
            .await?;
        }
        Ok(())
    }

    /// `false` when the set is not proposed any more.
    pub async fn reject_change_set(
        &mut self,
        id: Uuid,
        by: Uuid,
        note: Option<&str>,
    ) -> Result<bool> {
        let n = sqlx::query(
            "UPDATE ochna_change_sets SET status = 'rejected', decided_by = $2, \
             decided_at = now(), error = $3 WHERE id = $1 AND status = 'proposed'",
        )
        .bind(id)
        .bind(by)
        .bind(note)
        .execute(self.conn())
        .await?
        .rows_affected();
        Ok(n > 0)
    }

    /// The set was applied in this session.
    pub async fn change_set_applied(
        &mut self,
        id: Uuid,
        decided_by: Option<Uuid>,
        base_schema_version: i64,
        risk: &str,
        ops: Vec<AppliedOp<'_>>,
    ) -> Result<()> {
        let conn = self.conn();
        for op in ops {
            sqlx::query(
                "UPDATE ochna_change_ops SET inverse = $3, class = $4 \
                 WHERE change_set_id = $1 AND seq = $2",
            )
            .bind(id)
            .bind(stored_seq(op.seq)?)
            .bind(op.inverse)
            .bind(op.class)
            .execute(&mut *conn)
            .await?;
        }
        sqlx::query(
            "UPDATE ochna_change_sets SET status = 'applied', applied_at = now(), \
             decided_by = $2, decided_at = now(), base_schema_version = $3, risk = $4, \
             error = NULL WHERE id = $1",
        )
        .bind(id)
        .bind(decided_by)
        .bind(base_schema_version)
        .bind(risk)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// `false` when the set is not applied any more.
    pub async fn change_set_undone(&mut self, id: Uuid) -> Result<bool> {
        let n = sqlx::query(
            "UPDATE ochna_change_sets SET status = 'undone' WHERE id = $1 AND status = 'applied'",
        )
        .bind(id)
        .execute(self.conn())
        .await?
        .rows_affected();
        Ok(n > 0)
    }

    /// `false` when a plugin of that name is installed.
    pub async fn install_plugin(
        &mut self,
        name: &str,
        installation: Uuid,
        package: &Value,
    ) -> Result<bool> {
        let n = sqlx::query(
            "INSERT INTO ochna_plugins (name, installation, package) VALUES ($1, $2, $3) \
             ON CONFLICT (name) DO NOTHING",
        )
        .bind(name)
        .bind(installation)
        .bind(Json(package))
        .execute(self.conn())
        .await?
        .rows_affected();
        Ok(n == 1)
    }

    /// `false` when that installation does not exist (any more).
    pub async fn remove_plugin(&mut self, name: &str, installation: Uuid) -> Result<bool> {
        let n = sqlx::query("DELETE FROM ochna_plugins WHERE name = $1 AND installation = $2")
            .bind(name)
            .bind(installation)
            .execute(self.conn())
            .await?
            .rows_affected();
        Ok(n == 1)
    }
}
