//! `/monitoring`: the cluster's health, metric history, service logs and
//! alert rules (ADR-033), for administrators. Changing an alert rule is for
//! administrators who are people.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::get,
};
use chrono::{Duration, Utc};
use contentera_audit::{ActivityRecord, Actor};
use contentera_auth::Accountability;
use contentera_connect::{
    Session,
    monitoring::{AlertChange, AlertRow, LogFilter, NewAlertRow},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{activity::timestamp, data, parse_uuid};
use crate::{
    error::ApiError,
    extract::{Admin, ApiJson, ApiQuery, HumanAdmin},
    monitor::{
        alerts, health,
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
    let db = st.auth.db();
    let nodes = health::nodes(db, opts.interval).await?;
    let services = health::services(db, &nodes, range.secs).await?;
    let dependencies = health::dependencies(&nodes);
    let events = db.alert_events(10).await?;
    let open: Vec<_> = events.iter().filter(|e| e.resolved_at.is_none()).collect();
    let backups = match &st.backups {
        Some(_) => Some(super::backups::state(db).await?),
        None => None,
    };
    let trouble = backups.as_ref().and_then(|b| b.trouble);
    let (status, issues) = health::verdict(&services, &dependencies, &open, trouble);
    let buckets = series::load(db, range.secs * 2, range.buckets * 2, None).await?;
    let tiles: Vec<_> = TILES
        .iter()
        .filter_map(|id| series::find(id))
        .map(|m| m.series(&buckets))
        .collect();
    let (_, now) = buckets.split_at(range.buckets);
    let of = |id: &str| series::find(id).and_then(|m| m.over(now));
    let max = db.max_connections().await?;
    let (tools, agents) = db.agent_activity(CALLS_READ).await?;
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
        // `null`: backups are not set up.
        "backups": backups.map(|b| json!({ "last": b.last })),
        "alerts": events,
        "agents": { "tools": tools, "agents": agents },
    })))
}

/// Capability calls looked at, newest first, for the agent overview.
const CALLS_READ: i64 = 50_000;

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
    let db = st.auth.db();
    let buckets = series::load(db, range.secs * 2, range.buckets * 2, None).await?;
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

fn log_filter(q: &LogsQuery) -> Result<LogFilter, ApiError> {
    let time = |raw: &Option<String>, what| raw.as_deref().map(|t| timestamp(t, what)).transpose();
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
        text: text(&q.q).map(|s| s.trim().to_string()),
        role: text(&q.service),
        trace: text(&q.trace),
        since,
        until,
    })
}

async fn logs(
    _a: Admin,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<LogsQuery>,
) -> Result<Json<Value>, ApiError> {
    let filter = log_filter(&q)?;
    let limit = q.limit.unwrap_or(LOG_PAGE);
    if !(1..=LOG_PAGE_MAX).contains(&limit) {
        return Err(ApiError::http(
            StatusCode::BAD_REQUEST,
            "limit_exceeded",
            format!("limit must be between 1 and {LOG_PAGE_MAX}"),
        ));
    }
    let db = st.auth.db();
    let mut rows = db.log_lines(&filter, q.before, limit + 1).await?;
    let more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    let lines: Vec<_> = rows
        .into_iter()
        .map(|l| {
            json!({
                "id": l.id,
                "at": l.at,
                "node_id": l.node_id,
                "service": l.role,
                "level": l.level,
                "target": l.target,
                "message": l.message,
                "trace_id": l.trace_id,
                "fields": l.fields,
            })
        })
        .collect();
    let mut body = json!({
        "data": lines,
        "meta": { "more": more, "stored": st.monitoring.enabled },
    });
    // The chart covers the whole period, so only the first page carries it.
    if q.before.is_none() {
        let step = (filter.until - filter.since).num_milliseconds() as f64
            / 1000.0
            / f64::from(VOLUME_BARS);
        let mut bars = vec![json!({ "error": 0, "warn": 0, "info": 0 }); VOLUME_BARS as usize];
        for c in db.count_log_lines(&filter, VOLUME_BARS).await? {
            bars[c.part.max(0) as usize][c.level] = json!(c.lines);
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
    let db = st.auth.db();
    let rules = db.alerts().await?;
    let events = db.alert_events(50).await?;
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
    session: &mut Session,
    who: &Accountability,
    action: &'static str,
    rule: &AlertRow,
) -> Result<(), ApiError> {
    let a = ActivityRecord::new(Actor::from(who), action)
        .item("$alerts", rule.id.to_string())
        .ip(who.ip.clone())
        .summary(json!({
            "metric": rule.metric,
            "op": rule.op,
            "threshold": rule.threshold,
            "window_minutes": rule.window_minutes,
            "enabled": rule.enabled,
        }));
    session
        .record(None, a)
        .await
        .map_err(|e| ApiError::internal(format!("activity log: {e}")))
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
    let mut session = st.auth.db().session().await?;
    let count = session.count_alerts().await?;
    if count >= alerts::MAX_RULES {
        return Err(ApiError::http(
            StatusCode::CONFLICT,
            "too_many_alerts",
            format!("there can be at most {} alerts", alerts::MAX_RULES),
        ));
    }
    let rule = session
        .add_alert(&NewAlertRow {
            metric: b.metric,
            op,
            threshold,
            window_minutes: window,
            created_by: who.user_id,
        })
        .await?;
    record(&mut session, &who, "alert.create", &rule).await?;
    session.commit().await?;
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
    let change = AlertChange {
        op: b.op.map(checked_op).transpose()?,
        threshold: b.threshold.map(checked_threshold).transpose()?,
        window_minutes: b.window_minutes.map(checked_window).transpose()?,
        enabled: b.enabled,
    };
    let mut session = st.auth.db().session().await?;
    let rule = session
        .change_alert(id, &change)
        .await?
        .ok_or_else(|| ApiError::not_found("no such alert"))?;
    record(&mut session, &who, "alert.update", &rule).await?;
    session.commit().await?;
    Ok(data(rule))
}

async fn delete_alert(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = parse_uuid(&id, "alert")?;
    let mut session = st.auth.db().session().await?;
    let rule = session
        .drop_alert(id)
        .await?
        .ok_or_else(|| ApiError::not_found("no such alert"))?;
    record(&mut session, &who, "alert.delete", &rule).await?;
    session.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
