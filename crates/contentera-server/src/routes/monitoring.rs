//! `/monitoring`: the cluster's health, metric history, service logs and
//! alert rules (ADR-033), for administrators. Changing an alert rule is for
//! administrators who are people.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::get,
};
use chrono::{DateTime, Duration, Utc};
use contentera_audit::{ActivityRecord, Actor};
use contentera_auth::Accountability;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

use super::{activity::timestamp, data, parse_uuid};
use crate::{
    audit::audit_error,
    error::ApiError,
    extract::{Admin, ApiJson, ApiQuery, HumanAdmin},
    monitor::{
        alerts::{self, Rule},
        health,
        series::{self, METRICS, RANGES, Range},
    },
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/monitoring/health", get(health_view))
        .route("/monitoring/metrics", get(metrics))
        .route("/monitoring/logs", get(logs))
        .route("/monitoring/alerts", get(list_alerts).post(create_alert))
        .route(
            "/monitoring/alerts/{id}",
            axum::routing::patch(update_alert).delete(delete_alert),
        )
}

fn db(e: sqlx::Error) -> ApiError {
    contentera_core::Error::from(e).into()
}

fn range(raw: Option<&str>) -> Result<Range, ApiError> {
    Range::parse(raw.unwrap_or("24h"))
        .ok_or_else(|| ApiError::invalid_value("range", "range must be one of 1h, 24h, 7d"))
}

/// The metrics the Health screen opens with.
const TILES: [&str; 4] = ["requests", "latency_p95", "error_rate", "tool_calls"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HealthQuery {
    range: Option<String>,
}

async fn health_view(
    _a: Admin,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<HealthQuery>,
) -> Result<Json<Value>, ApiError> {
    let range = range(q.range.as_deref())?;
    let opts = &st.monitoring;
    let mut conn = st.schema.pool().acquire().await.map_err(db)?;
    let nodes = health::nodes(&mut conn, opts.interval.as_secs_f64())
        .await
        .map_err(db)?;
    let services = health::services(&mut conn, &nodes, range.secs)
        .await
        .map_err(db)?;
    let dependencies = health::dependencies(&nodes);
    let events = alerts::events(&mut conn, 10).await.map_err(db)?;
    let open: Vec<_> = events.iter().filter(|e| e.resolved_at.is_none()).collect();
    let (status, issues) = health::verdict(&services, &dependencies, &open);
    let buckets = series::load(&mut conn, range.secs * 2, range.buckets * 2, None)
        .await
        .map_err(db)?;
    let tiles: Vec<_> = TILES
        .iter()
        .filter_map(|id| series::find(id))
        .map(|m| m.series(&buckets))
        .collect();
    let (_, now) = buckets.split_at(range.buckets);
    let of = |id: &str| series::find(id).and_then(|m| m.over(now));
    let max: i32 = sqlx::query_scalar("SELECT current_setting('max_connections')::int")
        .fetch_one(&mut *conn)
        .await
        .map_err(db)?;
    let agents = agents(&mut conn).await.map_err(db)?;
    Ok(data(json!({
        "enabled": opts.enabled,
        "generated_at": Utc::now(),
        "interval_secs": opts.interval.as_secs(),
        "retention_days": opts.retention_days,
        "range": range.name,
        "step_secs": range.secs / range.buckets as i64,
        "status": status,
        "issues": issues,
        "metrics": tiles,
        "services": services,
        "dependencies": dependencies,
        "database": {
            "connections": of("db_connections"),
            "max_connections": max,
            "size_bytes": of("db_size"),
        },
        "alerts": events,
        "agents": agents,
    })))
}

/// Capability calls looked at, newest first, for the agent overview.
const CALLS_READ: i64 = 50_000;

#[derive(Debug, Serialize, sqlx::FromRow)]
struct ToolUse {
    name: String,
    calls: i64,
    /// Refused or failed.
    unsuccessful: i64,
    p95_ms: Option<f64>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct AgentUse {
    id: Uuid,
    name: String,
    calls: i64,
    unsuccessful: i64,
    /// Calls it may make per day, if limited.
    max_calls_per_day: Option<i32>,
}

/// What agents did in the last 24 hours, from the activity log.
async fn agents(conn: &mut PgConnection) -> Result<Value, sqlx::Error> {
    const CALLS: &str = "WITH calls AS (SELECT * FROM ( \
             SELECT at, actor_kind, actor_id, summary->>'capability' AS tool, \
                    summary->>'outcome' NOT IN ('ok', 'change_set') AS bad, \
                    (summary->>'duration_ms')::float8 AS ms \
             FROM ochna_activity WHERE action = 'capability.invoke' \
             ORDER BY id DESC LIMIT $1) c WHERE at > now() - interval '1 day')";
    let tools: Vec<ToolUse> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{CALLS} SELECT coalesce(tool, '') AS name, count(*) AS calls, \
                count(*) FILTER (WHERE bad) AS unsuccessful, \
                percentile_cont(0.95) WITHIN GROUP (ORDER BY ms) AS p95_ms \
         FROM calls GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 5"
    )))
    .bind(CALLS_READ)
    .fetch_all(&mut *conn)
    .await?;
    let by_agent: Vec<AgentUse> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{CALLS} SELECT a.id, a.name, count(*) AS calls, \
                count(*) FILTER (WHERE bad) AS unsuccessful, \
                a.max_tool_calls_per_day AS max_calls_per_day \
         FROM calls JOIN ochna_agents a ON a.id = actor_id AND actor_kind = 'agent' \
         GROUP BY a.id ORDER BY 3 DESC, 2 LIMIT 5"
    )))
    .bind(CALLS_READ)
    .fetch_all(&mut *conn)
    .await?;
    Ok(json!({ "tools": tools, "agents": by_agent }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MetricsQuery {
    range: Option<String>,
    /// Only this area.
    area: Option<String>,
}

async fn metrics(
    _a: Admin,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<MetricsQuery>,
) -> Result<Json<Value>, ApiError> {
    let range = range(q.range.as_deref())?;
    if let Some(a) = &q.area
        && !METRICS.iter().any(|m| m.area == a)
    {
        return Err(ApiError::invalid_value(
            "area",
            "area must be one of speed, agents, data, publishing",
        ));
    }
    let mut conn = st.schema.pool().acquire().await.map_err(db)?;
    let buckets = series::load(&mut conn, range.secs * 2, range.buckets * 2, None)
        .await
        .map_err(db)?;
    let list: Vec<_> = METRICS
        .iter()
        .filter(|m| q.area.as_deref().is_none_or(|a| a == m.area))
        .map(|m| m.series(&buckets))
        .collect();
    Ok(data(json!({
        "enabled": st.monitoring.enabled,
        "generated_at": Utc::now(),
        "range": range.name,
        "ranges": RANGES.map(|r| r.name),
        "step_secs": range.secs / range.buckets as i64,
        "metrics": list,
    })))
}

const LOG_PAGE: i64 = 100;
const LOG_PAGE_MAX: i64 = 500;
/// Bars of the volume chart.
const VOLUME_BARS: i32 = 48;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LogsQuery {
    /// Comma separated: `error`, `warn`, `info`.
    level: Option<String>,
    /// Text in the message, the source or a field.
    q: Option<String>,
    /// The role of the node.
    service: Option<String>,
    trace: Option<String>,
    since: Option<String>,
    until: Option<String>,
    /// Lines older than this one (its id).
    before: Option<i64>,
    limit: Option<i64>,
}

/// The conditions of a log query.
struct LogFilter {
    levels: Vec<String>,
    q: Option<String>,
    service: Option<String>,
    trace: Option<String>,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
}

impl LogFilter {
    fn read(q: &LogsQuery) -> Result<LogFilter, ApiError> {
        let time =
            |raw: &Option<String>, what| raw.as_deref().map(|t| timestamp(t, what)).transpose();
        let until = time(&q.until, "until")?.unwrap_or_else(Utc::now);
        let since = time(&q.since, "since")?.unwrap_or(until - Duration::hours(24));
        if since >= until {
            return Err(ApiError::invalid_value(
                "since",
                "since must be before until",
            ));
        }
        let mut levels = Vec::new();
        for l in q.level.as_deref().unwrap_or("error,warn,info").split(',') {
            match l.trim() {
                l @ ("error" | "warn" | "info") => levels.push(l.to_string()),
                _ => {
                    return Err(ApiError::invalid_value(
                        "level",
                        "level must list error, warn or info",
                    ));
                }
            }
        }
        let text = |v: &Option<String>| v.clone().filter(|s| !s.trim().is_empty());
        Ok(LogFilter {
            levels,
            // The text itself, not a pattern.
            q: text(&q.q).map(|s| {
                let s = s.trim().replace('\0', "");
                let s = s.replace('\\', "\\\\").replace('%', "\\%");
                format!("%{}%", s.replace('_', "\\_"))
            }),
            service: text(&q.service),
            trace: text(&q.trace),
            since,
            until,
        })
    }

    fn push(&self, b: &mut QueryBuilder<Postgres>) {
        b.push(" WHERE at >= ").push_bind(self.since);
        b.push(" AND at < ").push_bind(self.until);
        b.push(" AND level = ANY(").push_bind(self.levels.clone());
        b.push(")");
        if let Some(s) = &self.service {
            b.push(" AND role = ").push_bind(s.clone());
        }
        if let Some(t) = &self.trace {
            b.push(" AND trace_id = ").push_bind(t.clone());
        }
        if let Some(q) = &self.q {
            b.push(" AND (message ILIKE ").push_bind(q.clone());
            b.push(" OR target ILIKE ").push_bind(q.clone());
            b.push(" OR trace_id ILIKE ").push_bind(q.clone());
            b.push(" OR fields::text ILIKE ").push_bind(q.clone());
            b.push(")");
        }
    }
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct LogRow {
    id: i64,
    at: DateTime<Utc>,
    node_id: String,
    #[serde(rename = "service")]
    role: String,
    level: String,
    target: String,
    message: String,
    trace_id: Option<String>,
    fields: Value,
}

async fn logs(
    _a: Admin,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<LogsQuery>,
) -> Result<Json<Value>, ApiError> {
    let filter = LogFilter::read(&q)?;
    let limit = q.limit.unwrap_or(LOG_PAGE);
    if !(1..=LOG_PAGE_MAX).contains(&limit) {
        return Err(ApiError::http(
            StatusCode::BAD_REQUEST,
            "limit_exceeded",
            format!("limit must be between 1 and {LOG_PAGE_MAX}"),
        ));
    }
    let mut conn = st.schema.pool().acquire().await.map_err(db)?;
    let mut page = QueryBuilder::new(
        "SELECT id, at, node_id, role, level, target, message, trace_id, fields \
         FROM ochna_monitor_logs",
    );
    filter.push(&mut page);
    if let Some(id) = q.before {
        page.push(" AND (at, id) < (SELECT l.at, l.id FROM ochna_monitor_logs l WHERE l.id = ")
            .push_bind(id)
            .push(")");
    }
    page.push(" ORDER BY at DESC, id DESC LIMIT ")
        .push_bind(limit + 1);
    let mut rows: Vec<LogRow> = page
        .build_query_as()
        .fetch_all(&mut *conn)
        .await
        .map_err(db)?;
    let more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    let mut body = json!({
        "data": rows,
        "meta": { "more": more, "stored": st.monitoring.enabled },
    });
    // The chart covers the whole period, so only the first page carries it.
    if q.before.is_none() {
        let step = (filter.until - filter.since).num_milliseconds() as f64
            / 1000.0
            / f64::from(VOLUME_BARS);
        let mut volume = QueryBuilder::new("SELECT least(floor(extract(epoch FROM at - ");
        volume.push_bind(filter.since);
        volume.push(")::float8 / ").push_bind(step);
        volume.push(")::int, ").push_bind(VOLUME_BARS - 1);
        volume.push(") AS bar, level, count(*) FROM ochna_monitor_logs");
        filter.push(&mut volume);
        volume.push(" GROUP BY 1, 2");
        let counts: Vec<(i32, String, i64)> = volume
            .build_query_as()
            .fetch_all(&mut *conn)
            .await
            .map_err(db)?;
        let mut bars = vec![json!({ "error": 0, "warn": 0, "info": 0 }); VOLUME_BARS as usize];
        for (bar, level, n) in counts {
            bars[bar.max(0) as usize][level] = json!(n);
        }
        body["meta"]["volume"] = json!({
            "since": filter.since,
            "until": filter.until,
            "step_secs": step,
            "bars": bars,
        });
    }
    Ok(Json(body))
}

async fn list_alerts(_a: Admin, State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let mut conn = st.schema.pool().acquire().await.map_err(db)?;
    let rules = alerts::list(&mut conn).await.map_err(db)?;
    let events = alerts::events(&mut conn, 50).await.map_err(db)?;
    Ok(data(json!({ "rules": rules, "events": events })))
}

fn checked_threshold(v: f64) -> Result<f64, ApiError> {
    if v.is_finite() && v >= 0.0 {
        Ok(v)
    } else {
        Err(ApiError::invalid_value(
            "threshold",
            "threshold must be zero or more",
        ))
    }
}

fn checked_op(op: String) -> Result<String, ApiError> {
    if matches!(op.as_str(), "above" | "below") {
        Ok(op)
    } else {
        Err(ApiError::invalid_value("op", "op must be above or below"))
    }
}

fn checked_window(minutes: i32) -> Result<i32, ApiError> {
    if alerts::WINDOWS.contains(&minutes) {
        Ok(minutes)
    } else {
        Err(ApiError::invalid_value(
            "window_minutes",
            "window_minutes must be 5, 15 or 60",
        ))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NewAlert {
    metric: String,
    op: String,
    threshold: f64,
    window_minutes: i32,
}

/// Record a change of a rule in the activity log, in its transaction.
async fn record(
    st: &AppState,
    conn: &mut PgConnection,
    who: &Accountability,
    action: &'static str,
    rule: &Rule,
) -> Result<(), ApiError> {
    let a = ActivityRecord::new(Actor::from_accountability(who), action)
        .item("$alerts", rule.id.to_string())
        .ip(who.ip.clone())
        .summary(json!({
            "metric": rule.metric,
            "op": rule.op,
            "threshold": rule.threshold,
            "window_minutes": rule.window_minutes,
            "enabled": rule.enabled,
        }));
    st.audit
        .record(conn, a, None)
        .await
        .map(|_| ())
        .map_err(audit_error)
}

async fn create_alert(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    ApiJson(b): ApiJson<NewAlert>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if series::find(&b.metric).is_none() {
        return Err(ApiError::invalid_value("metric", "no such metric"));
    }
    let (op, threshold) = (checked_op(b.op)?, checked_threshold(b.threshold)?);
    let window = checked_window(b.window_minutes)?;
    let mut tx = st.schema.pool().begin().await.map_err(db)?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM ochna_monitor_alerts")
        .fetch_one(&mut *tx)
        .await
        .map_err(db)?;
    if count >= alerts::MAX_RULES {
        return Err(ApiError::http(
            StatusCode::CONFLICT,
            "too_many_alerts",
            format!("there can be at most {} alerts", alerts::MAX_RULES),
        ));
    }
    let rule: Rule = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ochna_monitor_alerts (id, metric, op, threshold, window_minutes, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING {}",
        alerts::COLUMNS
    )))
    .bind(Uuid::new_v4())
    .bind(&b.metric)
    .bind(&op)
    .bind(threshold)
    .bind(window)
    .bind(who.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    record(&st, &mut tx, &who, "alert.create", &rule).await?;
    tx.commit().await.map_err(db)?;
    Ok((StatusCode::CREATED, data(rule)))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AlertPatch {
    op: Option<String>,
    threshold: Option<f64>,
    window_minutes: Option<i32>,
    enabled: Option<bool>,
}

/// Change a rule. It starts over: an event that was open is closed, and the
/// next evaluation decides whether the rule fires as it is now.
async fn update_alert(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
    ApiJson(b): ApiJson<AlertPatch>,
) -> Result<Json<Value>, ApiError> {
    let id = parse_uuid(&id, "alert")?;
    let mut tx = st.schema.pool().begin().await.map_err(db)?;
    let rule: Rule = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE ochna_monitor_alerts SET op = coalesce($2, op), \
                threshold = coalesce($3, threshold), \
                window_minutes = coalesce($4, window_minutes), \
                enabled = coalesce($5, enabled), \
                firing_since = NULL, last_value = NULL, checked_at = NULL \
         WHERE id = $1 RETURNING {}",
        alerts::COLUMNS
    )))
    .bind(id)
    .bind(b.op.map(checked_op).transpose()?)
    .bind(b.threshold.map(checked_threshold).transpose()?)
    .bind(b.window_minutes.map(checked_window).transpose()?)
    .bind(b.enabled)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?
    .ok_or_else(|| ApiError::not_found("no such alert"))?;
    alerts::resolve(&mut tx, id).await.map_err(db)?;
    record(&st, &mut tx, &who, "alert.update", &rule).await?;
    tx.commit().await.map_err(db)?;
    Ok(data(rule))
}

async fn delete_alert(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = parse_uuid(&id, "alert")?;
    let mut tx = st.schema.pool().begin().await.map_err(db)?;
    let rule: Rule = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "DELETE FROM ochna_monitor_alerts WHERE id = $1 RETURNING {}",
        alerts::COLUMNS
    )))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?
    .ok_or_else(|| ApiError::not_found("no such alert"))?;
    record(&st, &mut tx, &who, "alert.delete", &rule).await?;
    tx.commit().await.map_err(db)?;
    Ok(StatusCode::NO_CONTENT)
}
