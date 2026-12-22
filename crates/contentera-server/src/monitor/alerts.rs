//! Alert rules: "when the response time over the last 5 minutes is above
//! 300 ms". One node evaluates them once per sampling interval; a rule that
//! starts to fire opens an event, and the event is closed when it stops.

use std::collections::hash_map::{Entry, HashMap};

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

use super::series::{self, Bucket};

/// The periods a rule can look back over, in minutes.
pub const WINDOWS: [i32; 3] = [5, 15, 60];
/// Most rules there can be.
pub const MAX_RULES: i64 = 100;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Rule {
    pub id: Uuid,
    pub metric: String,
    /// `above` or `below`.
    pub op: String,
    pub threshold: f64,
    pub window_minutes: i32,
    pub enabled: bool,
    pub firing_since: Option<DateTime<Utc>>,
    pub last_value: Option<f64>,
    pub checked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

pub(crate) const COLUMNS: &str = "id, metric, op, threshold, window_minutes, enabled, \
     firing_since, last_value, checked_at, created_at";

/// One time a rule fired.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AlertEvent {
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

pub async fn list(conn: &mut PgConnection) -> Result<Vec<Rule>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM ochna_monitor_alerts ORDER BY created_at, id"
    )))
    .fetch_all(conn)
    .await
}

/// Open events first, then the latest closed ones.
pub async fn events(conn: &mut PgConnection, limit: i64) -> Result<Vec<AlertEvent>, sqlx::Error> {
    sqlx::query_as(
        "SELECT e.id, e.alert_id, a.metric, a.op, a.threshold, a.window_minutes, \
                e.opened_at, e.resolved_at, e.value \
         FROM ochna_monitor_alert_events e JOIN ochna_monitor_alerts a ON a.id = e.alert_id \
         ORDER BY (e.resolved_at IS NULL) DESC, e.opened_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(conn)
    .await
}

fn fires(op: &str, value: f64, threshold: f64) -> bool {
    match op {
        "below" => value < threshold,
        _ => value > threshold,
    }
}

/// Close the open event of `rule`, if it has one.
pub(crate) async fn resolve(conn: &mut PgConnection, rule: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ochna_monitor_alert_events SET resolved_at = now() \
         WHERE alert_id = $1 AND resolved_at IS NULL",
    )
    .bind(rule)
    .execute(conn)
    .await?;
    Ok(())
}

/// Compare every enabled rule with what was measured.
pub(super) async fn evaluate(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    let mut windows: HashMap<i32, Bucket> = HashMap::new();
    for rule in list(conn).await?.into_iter().filter(|r| r.enabled) {
        let Some(metric) = series::find(&rule.metric) else {
            continue;
        };
        if let Entry::Vacant(slot) = windows.entry(rule.window_minutes) {
            let secs = i64::from(rule.window_minutes) * 60;
            slot.insert(series::load(conn, secs, 1, None).await?.remove(0));
        }
        // Nothing measured: the rule stays as it is.
        let Ok(value) = metric.judge(&windows[&rule.window_minutes]) else {
            continue;
        };
        let firing = value.is_some_and(|v| fires(&rule.op, v, rule.threshold));
        match (rule.firing_since, value.filter(|_| firing)) {
            (None, Some(v)) => {
                sqlx::query(
                    "INSERT INTO ochna_monitor_alert_events (alert_id, value) VALUES ($1, $2) \
                     ON CONFLICT DO NOTHING",
                )
                .bind(rule.id)
                .bind(v)
                .execute(&mut *conn)
                .await?;
                tracing::warn!(
                    metric = metric.id,
                    value = v,
                    op = rule.op,
                    threshold = rule.threshold,
                    window_minutes = rule.window_minutes,
                    "alert started"
                );
            }
            (Some(_), None) => {
                resolve(conn, rule.id).await?;
                tracing::info!(metric = metric.id, "alert ended");
            }
            _ => {}
        }
        sqlx::query(
            "UPDATE ochna_monitor_alerts SET last_value = $2, checked_at = now(), \
             firing_since = CASE WHEN $3 THEN coalesce(firing_since, now()) END WHERE id = $1",
        )
        .bind(rule.id)
        .bind(value)
        .bind(firing)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
