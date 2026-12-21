//! Opt-in local inference. Only an installed, non-cloud Ollama model on loopback.
use axum::{
    Json,
    body::Body,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use contentera_auth::Accountability;
use contentera_changeset::AuthorKind;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

use super::change_sets::author_of;
use crate::{
    error::ApiError,
    extract::{ApiJson, Authed},
};

fn configured(who: &Accountability, headers: &HeaderMap) -> Option<String> {
    if !who.app_access || !matches!(author_of(who, headers).kind, AuthorKind::User) {
        return None;
    }
    let users = std::env::var("CONTENTERA_LOCAL_MODEL_USERS").ok()?;
    let user = who.user_id.to_string();
    if !users.split(',').any(|id| id.trim() == user) {
        return None;
    }
    std::env::var("CONTENTERA_LOCAL_MODEL")
        .ok()
        .filter(|s| !s.trim().is_empty() && !s.to_lowercase().contains("cloud"))
}

pub(super) async fn available(Authed(who): Authed, headers: HeaderMap) -> Json<Value> {
    Json(json!({"model": configured(&who, &headers)}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Turn {
    system: String,
    messages: Vec<Value>,
    tools: Vec<Tool>,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Tool {
    name: String,
    description: String,
    input_schema: Value,
}

pub(super) async fn complete(
    Authed(who): Authed,
    headers: HeaderMap,
    ApiJson(turn): ApiJson<Turn>,
) -> Result<Response, ApiError> {
    let model = configured(&who, &headers).ok_or_else(|| {
        ApiError::http(
            StatusCode::FORBIDDEN,
            "model_disabled",
            "Local model access is not enabled for this user",
        )
    })?;
    let failed = || {
        ApiError::http(
            StatusCode::BAD_GATEWAY,
            "model_unavailable",
            "Local model unavailable. Check the Ollama service and model.",
        )
    };
    let local = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|_| failed())?;
    let info: Value = local
        .post("http://127.0.0.1:11434/api/show")
        .json(&json!({"model": model}))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| failed())?
        .json()
        .await
        .map_err(|_| failed())?;
    if info.get("remote_host").is_some()
        || info.get("remote_model").is_some()
        || !info["capabilities"]
            .as_array()
            .is_some_and(|caps| caps.iter().any(|v| v == "tools"))
    {
        return Err(failed());
    }
    let response = local
        .post("http://127.0.0.1:11434/v1/messages")
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": model, "stream": true, "max_tokens": 4096,
            "system": turn.system, "messages": turn.messages, "tools": turn.tools,
        }))
        .send()
        .await
        .map_err(|_| failed())?;
    if !response.status().is_success() {
        return Err(failed());
    }
    let chunks = futures_util::stream::try_unfold(response, |mut response| async move {
        response
            .chunk()
            .await
            .map(|chunk| chunk.map(|bytes| (bytes, response)))
    });
    Ok((
        [
            ("content-type", "text/event-stream"),
            ("cache-control", "no-store"),
            ("x-accel-buffering", "no"),
        ],
        Body::from_stream(chunks),
    )
        .into_response())
}
