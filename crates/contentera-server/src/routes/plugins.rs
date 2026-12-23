//! Explicit dispatch only. No ambient access to collections or application state.
use super::{change_sets::author_of, data};
use crate::{
    error::ApiError,
    extract::{ApiJson, HumanAdmin},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use contentera_plugin::{Error, Kind, Package, isolated};
use serde::Deserialize;
use serde_json::Value;

pub fn routes() -> Router<AppState> {
    Router::new().route("/plugins/{name}/invoke", post(invoke))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    kind: Kind,
    input: Value,
}

async fn invoke(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<Request>,
) -> Result<Json<Value>, ApiError> {
    if !author_of(&who, &headers).kind.is_human() {
        return Err(ApiError::forbidden(
            "plugin invocation requires an administrator session",
        ));
    }
    let package = st
        .enforcer()
        .main()
        .plugin(&name)
        .await
        .map_err(|_| ApiError::internal("plugin registry unavailable"))?
        .ok_or_else(|| {
            ApiError::http(
                StatusCode::NOT_FOUND,
                "plugin_missing",
                "plugin is not installed",
            )
        })?;
    let plugin: Package = serde_json::from_value(package)
        .map_err(|_| ApiError::internal("plugin registry unavailable"))?;
    let result =
        isolated(move || plugin.invoke(request.kind, &request.input, &who.user_id.to_string()))
            .await
            .map_err(|e| match e {
                Error::Denied => ApiError::forbidden(e.to_string()),
                Error::Runtime => ApiError::http(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "plugin_unavailable",
                    e.to_string(),
                ),
                _ => ApiError::http(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "plugin_failed",
                    e.to_string(),
                ),
            })?;
    Ok(data(result))
}
