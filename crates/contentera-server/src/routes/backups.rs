//! `/backups`: the plan, the backups and what was done with them (DC13), for
//! administrators who are people. Restoring and deleting need a password
//! sign-in within the last five minutes.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    routing::{get, post, put},
};
use chrono::{DateTime, Utc};
use contentera_audit::{ActivityRecord, Actor};
use contentera_auth::{Accountability, bearer_from_header};
use contentera_connect::{
    Database, Session,
    backup::records::{PlanRow, RunRow},
};
use contentera_query::QueryError;
use serde::Deserialize;
use serde_json::{Value, json};

use super::data;
use crate::{
    backups::{RUNS_READ, plan},
    error::ApiError,
    extract::{ApiJson, HumanAdmin},
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/backups", get(overview).post(back_up))
        .route("/backups/plan", put(set_plan))
        .route("/backups/{name}", axum::routing::delete(remove))
        .route("/backups/{name}/check", post(check))
        .route("/backups/{name}/restore", post(restore))
}

/// What the Health screen shows.
pub(super) struct BackupState {
    pub trouble: Option<&'static str>,
    pub last: Option<DateTime<Utc>>,
}

pub(super) async fn state(db: &Database) -> Result<BackupState, QueryError> {
    let (plan, known) = (db.backup_plan().await?, db.backups().await?);
    let runs = db.backup_runs(RUNS_READ).await?;
    Ok(BackupState {
        trouble: plan::trouble(&plan, &known, &runs, Utc::now()),
        last: known.first().map(|b| b.taken_at),
    })
}

async fn overview(_a: HumanAdmin, State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let db = st.auth.db();
    let plan = db.backup_plan().await?;
    let known = db.backups().await?;
    let runs = db.backup_runs(RUNS_READ).await?;
    let now = Utc::now();
    let Some(options) = &st.backups else {
        return Ok(data(json!({ "set_up": false, "plan": plan })));
    };
    Ok(data(json!({
        "set_up": true,
        "storage": options.describe(db.flex_available().is_some(), st.monitoring.secret_manager),
        "plan": plan,
        "trouble": plan::trouble(&plan, &known, &runs, now),
        "backups": known,
        "runs": runs,
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NewPlan {
    every: String,
    hour: i16,
    weekday: i16,
    keep_days: i32,
    keep_months: i32,
    check_weekly: bool,
}

impl NewPlan {
    fn checked(self) -> Result<PlanRow, ApiError> {
        let within = |field: &str, value: i32, min: i32, max: i32| {
            if (min..=max).contains(&value) {
                Ok(())
            } else {
                Err(ApiError::invalid_value(
                    field,
                    format!("{field} must be between {min} and {max}"),
                ))
            }
        };
        if !matches!(self.every.as_str(), "hour" | "day" | "week" | "never") {
            return Err(ApiError::invalid_value(
                "every",
                "every must be hour, day, week or never",
            ));
        }
        within("hour", self.hour.into(), 0, 23)?;
        within("weekday", self.weekday.into(), 1, 7)?;
        within("keep_days", self.keep_days, 1, 3650)?;
        within("keep_months", self.keep_months, 0, 120)?;
        Ok(PlanRow {
            every: self.every,
            hour: self.hour,
            weekday: self.weekday,
            keep_days: self.keep_days,
            keep_months: self.keep_months,
            check_weekly: self.check_weekly,
            updated_at: Utc::now(),
        })
    }
}

async fn set_plan(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    ApiJson(body): ApiJson<NewPlan>,
) -> Result<Json<Value>, ApiError> {
    let new = body.checked()?;
    let mut session = st.auth.db().session().await?;
    let plan = session.set_backup_plan(&new, who.user_id).await?;
    record(&mut session, &who, "backup.plan", "plan", json!(plan)).await?;
    session.commit().await?;
    Ok(data(json!(plan)))
}

async fn record(
    session: &mut Session,
    who: &Accountability,
    action: &'static str,
    item: &str,
    summary: Value,
) -> Result<(), ApiError> {
    let a = ActivityRecord::new(Actor::from(who), action)
        .item("$backups", item.to_string())
        .ip(who.ip.clone())
        .summary(summary);
    session
        .record(None, a)
        .await
        .map_err(|e| ApiError::internal(format!("activity log: {e}")))
}

type Asked = Result<(StatusCode, Json<Value>), ApiError>;

/// Leave it to the node that makes the backups. The answer is the run, which
/// `GET /backups` shows until it is done.
async fn ask(st: &AppState, who: &Accountability, kind: &'static str, name: Option<&str>) -> Asked {
    if st.backups.is_none() {
        return Err(ApiError::http(
            StatusCode::CONFLICT,
            "backups_not_set_up",
            "backups are not set up on this server",
        ));
    }
    let db = st.auth.db();
    if let Some(name) = name
        && !db.backups().await?.iter().any(|b| b.name == name)
    {
        return Err(ApiError::not_found("no such backup"));
    }
    let mut session = db.session().await?;
    let run: Option<RunRow> = session.ask_backup_run(kind, name, who.user_id).await?;
    let Some(run) = run else {
        return Err(ApiError::http(
            StatusCode::CONFLICT,
            "already_waiting",
            "this was asked for already and will start soon",
        ));
    };
    let action = match kind {
        "backup" => "backup.make",
        "check" => "backup.check",
        "restore" => "backup.restore",
        _ => "backup.delete",
    };
    let item = name.map_or_else(|| run.id.to_string(), str::to_string);
    record(&mut session, who, action, &item, json!({})).await?;
    session.commit().await?;
    Ok((StatusCode::ACCEPTED, data(json!(run))))
}

async fn back_up(HumanAdmin(who): HumanAdmin, State(st): State<AppState>) -> Asked {
    ask(&st, &who, "backup", None).await
}

async fn check(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(name): Path<String>,
) -> Asked {
    ask(&st, &who, "check", Some(&name)).await
}

async fn restore(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Asked {
    signed_in_just_now(&st, &headers).await?;
    ask(&st, &who, "restore", Some(&name)).await
}

async fn remove(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Asked {
    signed_in_just_now(&st, &headers).await?;
    ask(&st, &who, "delete", Some(&name)).await
}

async fn signed_in_just_now(st: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(bearer_from_header);
    if let Some(token) = token
        && st.auth.recent_admin(token).await.is_ok()
    {
        return Ok(());
    }
    Err(ApiError::http(
        StatusCode::FORBIDDEN,
        "password_needed",
        "sign in with your password again to do this",
    ))
}
