//! The rules of a backup plan: when a backup is due, which ones may go and
//! what the Health screen says. Times are in UTC.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Days, Months, TimeDelta, Timelike, Utc};
use contentera_connect::backup::records::{BackupRow, PlanRow, RunRow};

/// How long a failed backup waits for the next try.
const RETRY: TimeDelta = TimeDelta::minutes(30);
/// How long a due backup may take before it counts as late.
const PATIENCE: TimeDelta = TimeDelta::hours(3);
const CHECK_EVERY: TimeDelta = TimeDelta::days(7);

/// The last moment up to `now` that the plan names. `None`: only by hand.
pub fn last_due(plan: &PlanRow, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let hour = now
        .with_minute(0)
        .and_then(|t| t.with_second(0))
        .and_then(|t| t.with_nanosecond(0))?;
    if plan.every == "hour" {
        return Some(hour);
    }
    let today = hour.with_hour(plan.hour.unsigned_abs().into())?;
    let back = match plan.every.as_str() {
        "day" => u64::from(today > now),
        "week" => {
            let weekday = now.weekday().number_from_monday() as i16;
            let days = (weekday - plan.weekday).rem_euclid(7).unsigned_abs();
            match days {
                0 if today > now => 7,
                n => n.into(),
            }
        }
        _ => return None,
    };
    today.checked_sub_days(Days::new(back))
}

/// Whether the plan wants a backup now. One made by hand counts too, and one
/// that was missed is made up for.
pub fn is_due(
    plan: &PlanRow,
    newest: Option<&BackupRow>,
    runs: &[RunRow],
    now: DateTime<Utc>,
) -> bool {
    let Some(due) = last_due(plan, now) else {
        return false;
    };
    let covered = newest.is_some_and(|b| b.taken_at >= due);
    !covered && !is_tried(runs, "backup", None, now)
}

/// Whether the same thing waits, is under way or failed a short while ago.
pub fn is_tried(runs: &[RunRow], kind: &str, backup: Option<&str>, now: DateTime<Utc>) -> bool {
    runs.iter()
        .filter(|r| r.kind == kind && (backup.is_none() || r.backup.as_deref() == backup))
        .any(|r| {
            r.finished_at
                .is_none_or(|end| r.state == "failed" && end > now - RETRY)
        })
}

/// The newest backup, when it is time for a test restore.
pub fn to_check<'a>(
    plan: &PlanRow,
    backups: &'a [BackupRow],
    now: DateTime<Utc>,
) -> Option<&'a BackupRow> {
    let last = backups.iter().filter_map(|b| b.checked_at).max();
    let time = plan.check_weekly && last.is_none_or(|t| now - t >= CHECK_EVERY);
    backups.first().filter(|_| time)
}

/// The backups that the plan does not keep, of a list with the newest first.
///
/// Kept are those of the last `keep_days` days, the last one of each of the
/// `keep_months` months before this one, the newest one, and the newest one
/// that a test restore proved good.
pub fn to_delete<'a>(plan: &PlanRow, backups: &'a [BackupRow], now: DateTime<Utc>) -> Vec<&'a str> {
    let month = |t: DateTime<Utc>| (t.year(), t.month());
    let young = now - TimeDelta::days(plan.keep_days.into());
    let first_month = now
        .checked_sub_months(Months::new(plan.keep_months.unsigned_abs()))
        .map(month);
    // The first one seen is the last one of its month.
    let mut of_month = BTreeMap::new();
    for b in backups {
        of_month.entry(month(b.taken_at)).or_insert(&b.name);
    }
    let proven = backups
        .iter()
        .find(|b| b.checked_at.is_some() && b.check_error.is_none());
    let keep = |b: &BackupRow| {
        let monthly = plan.keep_months > 0
            && first_month.is_some_and(|first| month(b.taken_at) >= first)
            && of_month[&month(b.taken_at)] == &b.name;
        b.taken_at >= young || monthly || proven.is_some_and(|p| p.name == b.name)
    };
    backups
        .iter()
        .skip(1)
        .filter(|b| !keep(b))
        .map(|b| b.name.as_str())
        .collect()
}

/// What is wrong with the backups, if anything.
pub fn trouble(
    plan: &PlanRow,
    backups: &[BackupRow],
    runs: &[RunRow],
    now: DateTime<Utc>,
) -> Option<&'static str> {
    let last = |kind: &str| {
        runs.iter()
            .find(|r| r.kind == kind && r.finished_at.is_some())
    };
    let newest = backups.first();
    if last("backup").is_some_and(|r| r.state == "failed") {
        return Some("backup_failed");
    }
    // The newest one is what a restore would use.
    if last("check").is_some_and(|r| r.state == "failed")
        || newest.is_some_and(|b| b.check_error.is_some())
    {
        return Some("backup_check_failed");
    }
    // Everything up to the moment before the last ones must be covered.
    let wanted = last_due(plan, now - PATIENCE)?.max(plan.updated_at);
    let late = now - wanted >= PATIENCE && newest.is_none_or(|b| b.taken_at < wanted);
    late.then_some("backup_late")
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use uuid::Uuid;

    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        format!("{text}:00Z").parse().unwrap()
    }

    fn plan(every: &str) -> PlanRow {
        PlanRow {
            every: every.into(),
            hour: 2,
            weekday: 3,
            keep_days: 14,
            keep_months: 12,
            check_weekly: true,
            updated_at: at("2026-01-01T00:00"),
        }
    }

    fn backup(taken: &str) -> BackupRow {
        BackupRow {
            name: taken.into(),
            taken_at: at(taken),
            finished_at: at(taken),
            version: String::new(),
            bytes: 0,
            parts: Value::Null,
            checked_at: None,
            check_error: None,
        }
    }

    fn run(state: &str, finished: Option<&str>) -> RunRow {
        RunRow {
            id: Uuid::nil(),
            kind: "backup".into(),
            state: state.into(),
            backup: None,
            asked_by: None,
            asked_at: at("2026-12-23T02:00"),
            started_at: None,
            finished_at: finished.map(at),
            error: None,
            result: None,
        }
    }

    #[test]
    fn a_plan_names_its_moments() {
        // 23 December 2026 is a Wednesday.
        for (every, now, due) in [
            ("hour", "2026-12-23T05:59", "2026-12-23T05:00"),
            ("day", "2026-12-23T05:59", "2026-12-23T02:00"),
            ("day", "2026-12-23T02:00", "2026-12-23T02:00"),
            ("day", "2026-12-23T01:59", "2026-12-22T02:00"),
            ("week", "2026-12-23T02:01", "2026-12-23T02:00"),
            ("week", "2026-12-23T01:59", "2026-12-16T02:00"),
            ("week", "2026-12-22T09:00", "2026-12-16T02:00"),
            ("week", "2027-01-02T09:00", "2026-12-30T02:00"),
        ] {
            assert_eq!(
                last_due(&plan(every), at(now)),
                Some(at(due)),
                "{every} {now}"
            );
        }
        assert_eq!(last_due(&plan("never"), at("2026-12-23T05:59")), None);
    }

    #[test]
    fn a_backup_is_due_once_and_made_up_for() {
        let now = at("2026-12-23T09:00");
        let due = |newest: Option<&str>, runs: &[RunRow]| {
            is_due(&plan("day"), newest.map(backup).as_ref(), runs, now)
        };
        assert!(due(None, &[]));
        assert!(due(Some("2026-12-22T02:01"), &[]));
        assert!(!due(Some("2026-12-23T02:01"), &[]));
        // Under way, and failed just now or a while ago.
        assert!(!due(None, &[run("running", None)]));
        assert!(!due(None, &[run("failed", Some("2026-12-23T08:45"))]));
        assert!(due(None, &[run("failed", Some("2026-12-23T08:15"))]));
        assert!(!is_due(&plan("never"), None, &[], now));
    }

    #[test]
    fn the_last_good_backup_always_stays() {
        let now = at("2026-12-23T09:00");
        let mut backups = vec![
            backup("2026-12-23T02:00"),
            backup("2026-12-10T02:00"),
            backup("2026-12-08T02:00"),
            backup("2026-11-30T02:00"),
            backup("2026-11-29T02:00"),
            backup("2025-12-31T02:00"),
            backup("2025-11-30T02:00"),
        ];
        let gone = to_delete(&plan("day"), &backups, now);
        assert_eq!(
            gone,
            ["2026-12-08T02:00", "2026-11-29T02:00", "2025-11-30T02:00"]
        );

        // Nothing was backed up for years: the newest one and the newest one
        // that is known to be good stay.
        let mut short = plan("day");
        (short.keep_days, short.keep_months) = (1, 0);
        backups[1].checked_at = Some(now);
        backups[1].check_error = Some("damaged".into());
        backups[2].checked_at = Some(now);
        let later = at("2030-01-01T00:00");
        let gone = to_delete(&short, &backups, later);
        assert_eq!(gone.len(), 5);
        assert!(!gone.contains(&"2026-12-23T02:00") && !gone.contains(&"2026-12-08T02:00"));
        assert!(to_delete(&short, &[], later).is_empty());
    }

    #[test]
    fn the_newest_backup_is_tested_once_a_week() {
        let now = at("2026-12-23T09:00");
        let mut backups = vec![backup("2026-12-23T02:00"), backup("2026-12-15T02:00")];
        let name = |b: &[BackupRow], p: &PlanRow| to_check(p, b, now).map(|b| b.name.clone());
        let newest = Some("2026-12-23T02:00".to_string());
        assert_eq!(name(&backups, &plan("day")), newest);
        backups[1].checked_at = Some(at("2026-12-17T02:00"));
        assert_eq!(name(&backups, &plan("day")), None);
        backups[1].checked_at = Some(at("2026-12-16T02:00"));
        assert_eq!(name(&backups, &plan("day")), newest);
        let mut off = plan("day");
        off.check_weekly = false;
        assert_eq!(name(&backups, &off), None);
        assert_eq!(name(&[], &plan("day")), None);
    }

    #[test]
    fn trouble_is_reported() {
        let now = at("2026-12-23T09:00");
        let fresh = [backup("2026-12-23T02:00")];
        let old = [backup("2026-12-22T02:00")];
        let day = plan("day");
        assert_eq!(trouble(&day, &fresh, &[], now), None);
        assert_eq!(trouble(&day, &old, &[], now), Some("backup_late"));
        assert_eq!(trouble(&day, &[], &[], now), Some("backup_late"));
        // Not yet: it may still be running.
        assert_eq!(trouble(&day, &old, &[], at("2026-12-23T04:59")), None);
        assert_eq!(trouble(&plan("never"), &[], &[], now), None);
        // A plan that was just made is not late.
        let mut new = plan("day");
        new.updated_at = at("2026-12-23T08:00");
        assert_eq!(trouble(&new, &[], &[], now), None);

        let failed = [
            run("running", None),
            run("failed", Some("2026-12-23T02:10")),
        ];
        assert_eq!(trouble(&day, &fresh, &failed, now), Some("backup_failed"));
        let fixed = [run("done", Some("2026-12-23T03:10")), failed[1].clone()];
        assert_eq!(trouble(&day, &fresh, &fixed, now), None);
        let mut broken = fresh.clone();
        broken[0].check_error = Some("damaged".into());
        assert_eq!(
            trouble(&day, &broken, &[], now),
            Some("backup_check_failed")
        );
    }
}
