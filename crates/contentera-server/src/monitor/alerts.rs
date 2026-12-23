//! Alert rules: "when the response time over the last 5 minutes is above
//! 300 ms". One node evaluates them once per sampling interval; a rule that
//! starts to fire opens an event, and the event is closed when it stops.

use std::collections::hash_map::{Entry, HashMap};

use contentera_connect::monitoring::MonitoringPass;
use contentera_query::QueryError;

use super::series::{self, Bucket};

/// The periods a rule can look back over, in minutes.
pub const WINDOWS: [i32; 3] = [5, 15, 60];
/// Most rules there can be.
pub const MAX_RULES: i64 = 100;

fn fires(op: &str, value: f64, threshold: f64) -> bool {
    match op {
        "below" => value < threshold,
        _ => value > threshold,
    }
}

/// Compare every enabled rule with what was measured.
pub(super) async fn evaluate(pass: &mut MonitoringPass) -> Result<(), QueryError> {
    let mut windows: HashMap<i32, Bucket> = HashMap::new();
    for rule in pass.alerts().await?.into_iter().filter(|r| r.enabled) {
        let Some(metric) = series::find(&rule.metric) else {
            continue;
        };
        if let Entry::Vacant(slot) = windows.entry(rule.window_minutes) {
            let secs = i64::from(rule.window_minutes) * 60;
            slot.insert(series::fill(1, pass.measured(secs, 1).await?).remove(0));
        }
        // Nothing measured: the rule stays as it is.
        let Ok(value) = metric.judge(&windows[&rule.window_minutes]) else {
            continue;
        };
        let firing = value.is_some_and(|v| fires(&rule.op, v, rule.threshold));
        match (rule.firing_since, value.filter(|_| firing)) {
            (None, Some(v)) => {
                pass.open_alert_event(rule.id, v).await?;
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
                pass.close_alert_event(rule.id).await?;
                tracing::info!(metric = metric.id, "alert ended");
            }
            _ => {}
        }
        pass.set_alert_checked(rule.id, value, firing).await?;
    }
    Ok(())
}
