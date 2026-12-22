//! `/settings`: the runtime settings of the API layer and auth (ADR-030).
//!
//! Administrators read them (agents with administrator rights included, as
//! `settings.list` and `settings.get`); administrators who are people change
//! them here directly. Agents change them by proposing the change set
//! operation `settings.set` (capability `settings.set`); `auth.*` settings
//! are `security` class and always wait for a person.

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::get,
};
use contentera_core::settings;
use serde::Deserialize;
use serde_json::{Value, json};

use super::data;
use crate::{
    error::ApiError,
    extract::{Admin, ApiJson, ApiQuery, HumanAdmin},
    settings::{changed_by, def_of, record_set, store_in},
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/settings", get(list)).route(
        "/settings/{key}",
        get(get_one).put(put_one).delete(reset_one),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListQuery {
    /// Only this group (`rest`, `graphql`, `soap`, `auth`).
    group: Option<String>,
}

async fn list(
    _a: Admin,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> Result<Json<Value>, ApiError> {
    if let Some(g) = &q.group
        && !settings::groups().contains(&g.as_str())
    {
        return Err(ApiError::invalid_value(
            "group",
            format!(
                "unknown group '{g}' (expected one of {})",
                settings::groups().join(", ")
            ),
        ));
    }
    let mut out = Vec::new();
    for def in settings::ALL {
        if q.group.as_deref().is_none_or(|g| g == def.group()) {
            out.push(st.setting_view(def).await);
        }
    }
    Ok(data(out))
}

async fn get_one(
    _a: Admin,
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let def = def_of(&key)?;
    Ok(data(st.setting_view(def).await))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PutBody {
    value: Value,
}

async fn put_one(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(key): Path<String>,
    ApiJson(b): ApiJson<PutBody>,
) -> Result<Json<Value>, ApiError> {
    let def = def_of(&key)?;
    if b.value.is_null() {
        return Err(ApiError::invalid_value(
            "value",
            "value must not be null; DELETE /settings/{key} resets a setting to its default",
        ));
    }
    def.validate(&b.value)
        .map_err(|m| ApiError::invalid_value("value", m))?;
    write(&st, &who, def.key, Some(&b.value)).await?;
    Ok(data(st.setting_view(def).await))
}

async fn reset_one(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let def = def_of(&key)?;
    write(&st, &who, def.key, None).await?;
    Ok(data(st.setting_view(def).await))
}

async fn write(
    st: &AppState,
    who: &contentera_auth::Accountability,
    key: &str,
    value: Option<&Value>,
) -> Result<(), ApiError> {
    let mut tx = st
        .schema
        .pool()
        .begin()
        .await
        .map_err(contentera_core::Error::from)?;
    let before = store_in(&mut tx, key, value, changed_by(who))
        .await
        .map_err(contentera_core::Error::from)?;
    record_set(&st.audit, &mut tx, who, key, before.as_ref(), value, None)
        .await
        .map_err(|e| ApiError::internal(format!("activity log: {e}")))?;
    tx.commit().await.map_err(contentera_core::Error::from)?;
    st.settings.invalidate();
    tracing::info!(key, value = %json!(value), "setting changed");
    Ok(())
}
