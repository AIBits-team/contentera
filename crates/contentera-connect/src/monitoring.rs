//! What the copies of the server measured, their log lines and the alert rules
//! (ADR-033). What a number means and when an alert fires is decided by the
//! server.

use std::borrow::Cow;

use contentera_connect_macros::served;
use std::time::Duration;

use chrono::{DateTime, Utc};
use contentera_query::QueryError;
use serde::Serialize;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow, PgConnection, PgExecutor, Postgres, QueryBuilder, Transaction};
use uuid::Uuid;

use crate::{PostgresConnector, session::OpenSession};

type Result<T> = std::result::Result<T, QueryError>;

/// Advisory lock (transaction level) of the cluster's pass ('ochnamon').
const PASS_LOCK_KEY: i64 = 0x6f63_686e_616d_6f6e;

/// What one node measured since its previous sample.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Sample {
    pub node_id: String,
    pub role: String,
    /// Seconds the counters cover.
    pub secs: f32,
    pub metrics: Value,
    pub status: Value,
}

/// The connections this process has open.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Connections {
    pub open: u32,
    pub used: u32,
    pub max: u32,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct NodeRow {
    pub node_id: String,
    pub role: String,
    pub seen_at: DateTime<Utc>,
    pub alive: bool,
    pub status: Value,
}

/// The seconds a node measured in one of the equal parts of a period. Part 0
/// is the latest.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct Covered {
    pub back: i32,
    pub node_id: String,
    pub secs: f64,
}

/// One number of a node in one of the equal parts of a period.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct Measured {
    pub back: i32,
    pub node_id: String,
    pub key: String,
    pub n: f64,
}

#[derive(Debug, Clone, Copy, FromRow, serde::Serialize, serde::Deserialize)]
pub struct DatabaseLoad {
    pub size_bytes: i64,
    pub connections: i64,
    pub max_connections: i32,
    /// Long jobs that are not finished.
    pub jobs: i64,
}

#[derive(Debug, Clone, Copy, FromRow, serde::Serialize, serde::Deserialize)]
pub struct PublishingLoad {
    pub sent: i64,
    pub failed: i64,
    pub waiting: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LogLine {
    pub at: DateTime<Utc>,
    pub level: Cow<'static, str>,
    pub target: String,
    pub message: String,
    pub trace_id: Option<String>,
    pub fields: Value,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct LogRow {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub node_id: String,
    pub role: String,
    pub level: String,
    pub target: String,
    pub message: String,
    pub trace_id: Option<String>,
    pub fields: Value,
}

/// Which log lines to read.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LogFilter {
    pub levels: Vec<String>,
    /// Text in the message, the source, the trace id or a field.
    pub text: Option<String>,
    pub role: Option<String>,
    pub trace: Option<String>,
    pub since: DateTime<Utc>,
    pub until: DateTime<Utc>,
}

/// Log lines of one level in one of the equal parts of a period.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct LogCount {
    pub part: i32,
    pub level: String,
    pub lines: i64,
}

#[derive(Debug, Clone, Serialize, FromRow, serde::Deserialize)]
pub struct AlertRow {
    pub id: Uuid,
    pub metric: String,
    pub op: String,
    pub threshold: f64,
    pub window_minutes: i32,
    pub enabled: bool,
    pub firing_since: Option<DateTime<Utc>>,
    pub last_value: Option<f64>,
    pub checked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NewAlertRow {
    pub metric: String,
    pub op: String,
    pub threshold: f64,
    pub window_minutes: i32,
    pub created_by: Uuid,
}

/// What to change; `None` leaves a value as it is.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct AlertChange {
    pub op: Option<String>,
    pub threshold: Option<f64>,
    pub window_minutes: Option<i32>,
    pub enabled: Option<bool>,
}

/// One time a rule fired.
#[derive(Debug, Clone, Serialize, FromRow, serde::Deserialize)]
pub struct AlertEventRow {
    pub id: i64,
    pub alert_id: Uuid,
    pub metric: String,
    pub op: String,
    pub threshold: f64,
    pub window_minutes: i32,
    pub opened_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub value: f64,
}

/// How often agents used a capability.
#[derive(Debug, Clone, Serialize, FromRow, serde::Deserialize)]
pub struct CapabilityUse {
    pub name: String,
    pub calls: i64,
    /// Refused or failed.
    pub unsuccessful: i64,
    pub p95_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize, FromRow, serde::Deserialize)]
pub struct AgentActivity {
    pub id: Uuid,
    pub name: String,
    pub calls: i64,
    /// Refused or failed.
    pub unsuccessful: i64,
    pub max_calls_per_day: Option<i32>,
}

const ALERT: &str = "id, metric, op, threshold, window_minutes, enabled, \
     firing_since, last_value, checked_at, created_at";

async fn add_sample(conn: impl PgExecutor<'_>, s: &Sample) -> Result<()> {
    sqlx::query(
        "INSERT INTO ochna_monitor_samples (at, node_id, role, secs, metrics, status) \
         VALUES (now(), $1, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
    )
    .bind(&s.node_id)
    .bind(&s.role)
    .bind(s.secs)
    .bind(&s.metrics)
    .bind(&s.status)
    .execute(conn)
    .await?;
    Ok(())
}

async fn alerts(conn: impl PgExecutor<'_>) -> Result<Vec<AlertRow>> {
    let sql = format!("SELECT {ALERT} FROM ochna_monitor_alerts ORDER BY created_at, id");
    Ok(sqlx::query_as(AssertSqlSafe(sql)).fetch_all(conn).await?)
}

/// The last `secs` seconds in `parts` equal parts.
async fn measured(
    conn: &mut PgConnection,
    secs: i64,
    parts: usize,
    role: Option<&str>,
) -> Result<(Vec<Covered>, Vec<Measured>)> {
    const ROWS: &str = "SELECT at, node_id, secs, metrics, \
             floor(extract(epoch FROM now() - at)::float8 / $2)::int AS back \
         FROM ochna_monitor_samples \
         WHERE at > now() - make_interval(secs => $1) AND at <= now() \
           AND ($3::text IS NULL OR role = $3)";
    let secs = secs as f64;
    let step = secs / parts as f64;
    let covered = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT back, node_id, sum(secs)::float8 AS secs FROM ({ROWS}) s GROUP BY 1, 2"
    )))
    .bind(secs)
    .bind(step)
    .bind(role)
    .fetch_all(&mut *conn)
    .await?;
    // A gauge (`g_`) is as it was last, a counter adds up.
    let numbers = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT back, node_id, e.key AS key, \
                CASE WHEN e.key LIKE 'g\\_%' THEN (array_agg(e.value::float8 ORDER BY at DESC))[1] \
                     ELSE sum(e.value::float8) END AS n \
         FROM ({ROWS}) s, jsonb_each_text(metrics) e GROUP BY 1, 2, 3"
    )))
    .bind(secs)
    .bind(step)
    .bind(role)
    .fetch_all(conn)
    .await?;
    Ok((covered, numbers))
}

async fn close_alert_event(conn: impl PgExecutor<'_>, alert: Uuid) -> Result<()> {
    sqlx::query(
        "UPDATE ochna_monitor_alert_events SET resolved_at = now() \
         WHERE alert_id = $1 AND resolved_at IS NULL",
    )
    .bind(alert)
    .execute(conn)
    .await?;
    Ok(())
}

impl LogFilter {
    fn push(&self, b: &mut QueryBuilder<Postgres>) {
        b.push(" WHERE at >= ").push_bind(self.since);
        b.push(" AND at < ").push_bind(self.until);
        b.push(" AND level = ANY(").push_bind(self.levels.clone());
        b.push(")");
        if let Some(r) = &self.role {
            b.push(" AND role = ").push_bind(r.clone());
        }
        if let Some(t) = &self.trace {
            b.push(" AND trace_id = ").push_bind(t.clone());
        }
        if let Some(text) = &self.text {
            // The text itself, not a pattern.
            let text = text
                .replace('\0', "")
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let like = format!("%{text}%");
            b.push(" AND (message ILIKE ").push_bind(like.clone());
            b.push(" OR target ILIKE ").push_bind(like.clone());
            b.push(" OR trace_id ILIKE ").push_bind(like.clone());
            b.push(" OR fields::text ILIKE ").push_bind(like);
            b.push(")");
        }
    }
}

#[served(Database)]
impl PostgresConnector {
    pub fn connections(&self) -> Connections {
        let open = self.pool.size();
        Connections {
            open,
            used: open.saturating_sub(self.pool.num_idle() as u32),
            max: self.pool.options().get_max_connections(),
        }
    }

    /// Store a sample as measured now.
    pub async fn add_sample(&self, sample: &Sample) -> Result<()> {
        add_sample(&self.pool, sample).await
    }

    pub async fn add_log_lines(&self, node_id: &str, role: &str, lines: &[LogLine]) -> Result<()> {
        let at: Vec<_> = lines.iter().map(|l| l.at).collect();
        let level: Vec<_> = lines.iter().map(|l| &*l.level).collect();
        let target: Vec<_> = lines.iter().map(|l| l.target.as_str()).collect();
        let message: Vec<_> = lines.iter().map(|l| l.message.as_str()).collect();
        let trace: Vec<_> = lines.iter().map(|l| l.trace_id.as_deref()).collect();
        let fields: Vec<_> = lines.iter().map(|l| &l.fields).collect();
        sqlx::query(
            "INSERT INTO ochna_monitor_logs (at, node_id, role, level, target, message, trace_id, fields) \
             SELECT t.at, $1, $2, t.level, t.target, t.message, t.trace_id, t.fields \
             FROM unnest($3::timestamptz[], $4::text[], $5::text[], $6::text[], $7::text[], $8::jsonb[]) \
                  AS t(at, level, target, message, trace_id, fields)",
        )
        .bind(node_id)
        .bind(role)
        .bind(at)
        .bind(level)
        .bind(target)
        .bind(message)
        .bind(trace)
        .bind(fields)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Begin the pass over the whole cluster. `None` while another copy
    /// makes it.
    pub(crate) async fn open_monitoring_pass(&self) -> Result<Option<OpenPass>> {
        let mut tx = self.pool.begin().await?;
        let mine: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1)")
            .bind(PASS_LOCK_KEY)
            .fetch_one(&mut *tx)
            .await?;
        Ok(mine.then_some(OpenPass { tx }))
    }

    /// The last sample of every node but `cluster` that sent one within
    /// `lost_after`. A node lives when it sent one within `alive_for`.
    #[reads]
    pub async fn nodes(
        &self,
        cluster: &str,
        alive_for: Duration,
        lost_after: Duration,
    ) -> Result<Vec<NodeRow>> {
        Ok(sqlx::query_as(
            "SELECT DISTINCT ON (node_id) node_id, role, at AS seen_at, status, \
                    at > now() - make_interval(secs => $2) AS alive \
             FROM ochna_monitor_samples \
             WHERE at > now() - make_interval(secs => $3) AND node_id <> $1 \
             ORDER BY node_id, at DESC",
        )
        .bind(cluster)
        .bind(alive_for.as_secs_f64())
        .bind(lost_after.as_secs_f64())
        .fetch_all(&self.pool)
        .await?)
    }

    /// What was measured in the last `secs` seconds, in `parts` equal parts.
    /// `role`: only by the nodes of that role.
    #[reads]
    pub async fn measured(
        &self,
        secs: i64,
        parts: usize,
        role: Option<&str>,
    ) -> Result<(Vec<Covered>, Vec<Measured>)> {
        measured(&mut *self.pool.acquire().await?, secs, parts, role).await
    }

    /// How many connections the database accepts.
    #[reads]
    pub async fn max_connections(&self) -> Result<i32> {
        Ok(
            sqlx::query_scalar("SELECT current_setting('max_connections')::int")
                .fetch_one(&self.pool)
                .await?,
        )
    }

    /// The capabilities and the agents with the most calls in the last 24
    /// hours. Only the newest `calls_read` calls are looked at.
    #[reads]
    pub async fn agent_activity(
        &self,
        calls_read: i64,
    ) -> Result<(Vec<CapabilityUse>, Vec<AgentActivity>)> {
        const CALLS: &str = "WITH calls AS (SELECT * FROM ( \
                 SELECT at, actor_kind, actor_id, summary->>'capability' AS tool, \
                        summary->>'outcome' NOT IN ('ok', 'change_set') AS bad, \
                        (summary->>'duration_ms')::float8 AS ms \
                 FROM ochna_activity WHERE action = 'capability.invoke' \
                 ORDER BY id DESC LIMIT $1) c WHERE at > now() - interval '1 day')";
        let mut conn = self.pool.acquire().await?;
        let capabilities = sqlx::query_as(AssertSqlSafe(format!(
            "{CALLS} SELECT coalesce(tool, '') AS name, count(*) AS calls, \
                    count(*) FILTER (WHERE bad) AS unsuccessful, \
                    percentile_cont(0.95) WITHIN GROUP (ORDER BY ms) AS p95_ms \
             FROM calls GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 5"
        )))
        .bind(calls_read)
        .fetch_all(&mut *conn)
        .await?;
        let agents = sqlx::query_as(AssertSqlSafe(format!(
            "{CALLS} SELECT a.id, a.name, count(*) AS calls, \
                    count(*) FILTER (WHERE bad) AS unsuccessful, \
                    a.max_tool_calls_per_day AS max_calls_per_day \
             FROM calls JOIN ochna_agents a ON a.id = actor_id AND actor_kind = 'agent' \
             GROUP BY a.id ORDER BY 3 DESC, 2 LIMIT 5"
        )))
        .bind(calls_read)
        .fetch_all(&mut *conn)
        .await?;
        Ok((capabilities, agents))
    }

    /// Up to `limit` lines, newest first, older than the line `before`.
    #[reads]
    pub async fn log_lines(
        &self,
        filter: &LogFilter,
        before: Option<i64>,
        limit: i64,
    ) -> Result<Vec<LogRow>> {
        let mut page = QueryBuilder::new(
            "SELECT id, at, node_id, role, level, target, message, trace_id, fields \
             FROM ochna_monitor_logs",
        );
        filter.push(&mut page);
        if let Some(id) = before {
            page.push(" AND (at, id) < (SELECT l.at, l.id FROM ochna_monitor_logs l WHERE l.id = ")
                .push_bind(id)
                .push(")");
        }
        page.push(" ORDER BY at DESC, id DESC LIMIT ")
            .push_bind(limit);
        Ok(page.build_query_as().fetch_all(&self.pool).await?)
    }

    /// The lines per level in each of `parts` equal parts of the filter's
    /// period. Part 0 is the oldest.
    #[reads]
    pub async fn count_log_lines(&self, filter: &LogFilter, parts: i32) -> Result<Vec<LogCount>> {
        let step = (filter.until - filter.since).num_milliseconds() as f64 / 1000.0;
        let mut count = QueryBuilder::new("SELECT least(floor(extract(epoch FROM at - ");
        count.push_bind(filter.since);
        count
            .push(")::float8 / ")
            .push_bind(step / f64::from(parts));
        count.push(")::int, ").push_bind(parts - 1);
        count.push(") AS part, level, count(*) AS lines FROM ochna_monitor_logs");
        filter.push(&mut count);
        count.push(" GROUP BY 1, 2");
        Ok(count.build_query_as().fetch_all(&self.pool).await?)
    }

    #[reads]
    pub async fn alerts(&self) -> Result<Vec<AlertRow>> {
        alerts(&self.pool).await
    }

    /// Open events first, then the latest closed ones.
    #[reads]
    pub async fn alert_events(&self, limit: i64) -> Result<Vec<AlertEventRow>> {
        Ok(sqlx::query_as(
            "SELECT e.id, e.alert_id, a.metric, a.op, a.threshold, a.window_minutes, \
                    e.opened_at, e.resolved_at, e.value \
             FROM ochna_monitor_alert_events e JOIN ochna_monitor_alerts a ON a.id = e.alert_id \
             ORDER BY (e.resolved_at IS NULL) DESC, e.opened_at DESC LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?)
    }
}

#[served(Session)]
impl OpenSession {
    pub async fn count_alerts(&mut self) -> Result<i64> {
        Ok(
            sqlx::query_scalar("SELECT count(*) FROM ochna_monitor_alerts")
                .fetch_one(self.conn())
                .await?,
        )
    }

    pub async fn add_alert(&mut self, new: &NewAlertRow) -> Result<AlertRow> {
        let sql = format!(
            "INSERT INTO ochna_monitor_alerts (id, metric, op, threshold, window_minutes, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING {ALERT}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(Uuid::new_v4())
            .bind(&new.metric)
            .bind(&new.op)
            .bind(new.threshold)
            .bind(new.window_minutes)
            .bind(new.created_by)
            .fetch_one(self.conn())
            .await?)
    }

    /// Change a rule and start it over: its open event is closed. `None` when
    /// there is no such rule.
    pub async fn change_alert(
        &mut self,
        id: Uuid,
        change: &AlertChange,
    ) -> Result<Option<AlertRow>> {
        let sql = format!(
            "UPDATE ochna_monitor_alerts SET op = coalesce($2, op), \
                    threshold = coalesce($3, threshold), \
                    window_minutes = coalesce($4, window_minutes), \
                    enabled = coalesce($5, enabled), \
                    firing_since = NULL, last_value = NULL, checked_at = NULL \
             WHERE id = $1 RETURNING {ALERT}"
        );
        let changed = sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .bind(&change.op)
            .bind(change.threshold)
            .bind(change.window_minutes)
            .bind(change.enabled)
            .fetch_optional(self.conn())
            .await?;
        close_alert_event(self.conn(), id).await?;
        Ok(changed)
    }

    /// Delete a rule with its events. Returns what it was.
    pub async fn drop_alert(&mut self, id: Uuid) -> Result<Option<AlertRow>> {
        let sql = format!("DELETE FROM ochna_monitor_alerts WHERE id = $1 RETURNING {ALERT}");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(self.conn())
            .await?)
    }
}

/// The pass over the whole cluster, which one copy makes at a time. Nothing
/// of it is kept without [`Self::commit`].
pub struct OpenPass {
    tx: Transaction<'static, Postgres>,
}

#[served(MonitoringPass)]
impl OpenPass {
    /// Seconds since the last sample of `node_id`, if there was one today.
    pub async fn last_sample(&mut self, node_id: &str) -> Result<Option<f64>> {
        Ok(sqlx::query_scalar(
            "SELECT extract(epoch FROM now() - max(at))::float8 FROM ochna_monitor_samples \
             WHERE node_id = $1 AND at > now() - interval '1 day'",
        )
        .bind(node_id)
        .fetch_one(&mut *self.tx)
        .await?)
    }

    pub async fn database_load(&mut self) -> Result<DatabaseLoad> {
        Ok(sqlx::query_as(
            "SELECT pg_database_size(current_database()) AS size_bytes, \
                    (SELECT count(*) FROM pg_stat_activity \
                     WHERE backend_type = 'client backend') AS connections, \
                    current_setting('max_connections')::int AS max_connections, \
                    (SELECT count(*) FROM ochna_jobs WHERE status = 'working') AS jobs",
        )
        .fetch_one(&mut *self.tx)
        .await?)
    }

    /// Deliveries of the last `secs` seconds. `None` when publishing was never
    /// turned on.
    pub async fn publishing_load(&mut self, secs: f64) -> Result<Option<PublishingLoad>> {
        let on: bool = sqlx::query_scalar("SELECT to_regclass('ochna_omni_attempts') IS NOT NULL")
            .fetch_one(&mut *self.tx)
            .await?;
        if !on {
            return Ok(None);
        }
        let load = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE a.outcome = 'sent') AS sent, \
                    count(*) FILTER (WHERE a.outcome = 'failed') AS failed, \
                    (SELECT count(*) FROM ochna_omni_deliveries WHERE state = 'queued') AS waiting \
             FROM (SELECT outcome, finished_at FROM ochna_omni_attempts ORDER BY id DESC LIMIT 10000) a \
             WHERE a.finished_at > now() - make_interval(secs => $1)",
        )
        .bind(secs)
        .fetch_one(&mut *self.tx)
        .await?;
        Ok(Some(load))
    }

    /// See [`PostgresConnector::add_sample`].
    pub async fn add_sample(&mut self, sample: &Sample) -> Result<()> {
        add_sample(&mut *self.tx, sample).await
    }

    /// See [`PostgresConnector::measured`].
    pub async fn measured(
        &mut self,
        secs: i64,
        parts: usize,
    ) -> Result<(Vec<Covered>, Vec<Measured>)> {
        measured(&mut self.tx, secs, parts, None).await
    }

    pub async fn alerts(&mut self) -> Result<Vec<AlertRow>> {
        alerts(&mut *self.tx).await
    }

    /// The rule began to fire.
    pub async fn open_alert_event(&mut self, alert: Uuid, value: f64) -> Result<()> {
        sqlx::query(
            "INSERT INTO ochna_monitor_alert_events (alert_id, value) VALUES ($1, $2) \
             ON CONFLICT DO NOTHING",
        )
        .bind(alert)
        .bind(value)
        .execute(&mut *self.tx)
        .await?;
        Ok(())
    }

    /// The rule fires no more.
    pub async fn close_alert_event(&mut self, alert: Uuid) -> Result<()> {
        close_alert_event(&mut *self.tx, alert).await
    }

    /// Keep what a rule was compared with.
    pub async fn set_alert_checked(
        &mut self,
        alert: Uuid,
        value: Option<f64>,
        firing: bool,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_monitor_alerts SET last_value = $2, checked_at = now(), \
             firing_since = CASE WHEN $3 THEN coalesce(firing_since, now()) END WHERE id = $1",
        )
        .bind(alert)
        .bind(value)
        .bind(firing)
        .execute(&mut *self.tx)
        .await?;
        Ok(())
    }

    /// Delete log lines older than `days` or beyond the newest `max_lines`,
    /// and samples and closed alert events older than twice `days`.
    pub async fn delete_old(&mut self, days: i32, max_lines: i64) -> Result<()> {
        sqlx::query("DELETE FROM ochna_monitor_logs WHERE at < now() - make_interval(days => $1)")
            .bind(days)
            .execute(&mut *self.tx)
            .await?;
        sqlx::query(
            "DELETE FROM ochna_monitor_logs \
             WHERE id <= (SELECT max(id) FROM ochna_monitor_logs) - $1",
        )
        .bind(max_lines)
        .execute(&mut *self.tx)
        .await?;
        for sql in [
            "DELETE FROM ochna_monitor_samples WHERE at < now() - make_interval(days => $1 * 2)",
            "DELETE FROM ochna_monitor_alert_events \
             WHERE resolved_at < now() - make_interval(days => $1 * 2)",
        ] {
            sqlx::query(sql).bind(days).execute(&mut *self.tx).await?;
        }
        Ok(())
    }

    /// Merge samples older than two days into one per node and half hour.
    pub async fn merge_old_samples(&mut self) -> Result<()> {
        sqlx::query(
            "WITH old AS ( \
                 DELETE FROM ochna_monitor_samples \
                 WHERE NOT compacted \
                   AND at < date_bin('30 minutes', now() - interval '2 days', 'epoch'::timestamptz) \
                 RETURNING *, date_bin('30 minutes', at, 'epoch'::timestamptz) AS slot \
             ), numbers AS ( \
                 SELECT slot, node_id, e.key, \
                        CASE WHEN e.key LIKE 'g\\_%' THEN (array_agg(e.value::float8 ORDER BY at DESC))[1] \
                             ELSE sum(e.value::float8) END AS n \
                 FROM old, jsonb_each_text(metrics) e GROUP BY 1, 2, 3 \
             ) \
             INSERT INTO ochna_monitor_samples (at, node_id, role, secs, metrics, status, compacted) \
             SELECT o.slot, o.node_id, max(o.role), sum(o.secs), \
                    coalesce((SELECT jsonb_object_agg(n.key, n.n) FROM numbers n \
                              WHERE n.slot = o.slot AND n.node_id = o.node_id), '{}'), \
                    (array_agg(o.status ORDER BY o.at DESC))[1], true \
             FROM old o GROUP BY o.slot, o.node_id \
             ON CONFLICT DO NOTHING",
        )
        .execute(&mut *self.tx)
        .await?;
        Ok(())
    }

    pub async fn commit(self) -> Result<()> {
        Ok(self.tx.commit().await?)
    }
}
