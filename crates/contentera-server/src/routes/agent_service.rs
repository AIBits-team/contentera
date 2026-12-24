//! `/agent/service`: the assistant's second agent, a service beside
//! Contentera (`CONTENTERA_AGENT_SERVICE_URL`). The admin talks to it through
//! here, so that the service needs no public address and an agent's token goes
//! nowhere the administrator of this server did not choose. The service acts
//! on Contentera with that token, so permissions, change sets and budgets
//! apply to it as to any agent.

use std::time::Duration;

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use contentera_core::{Error, Result};
use reqwest::{Client, Url, redirect::Policy};
use serde_json::{Value, json};

use super::{data, parse_uuid};
use crate::{
    error::ApiError,
    extract::{ApiJson, AppAccess, Authed},
    state::AppState,
};

/// Longest wait for the next part of an answer. The service sends a sign of
/// life every 15 seconds.
const SILENCE: Duration = Duration::from_secs(60);

/// Where the service is.
#[derive(Debug, Clone)]
pub struct AgentService {
    base: Url,
    client: Client,
}

impl AgentService {
    pub fn new(address: &str) -> Result<Self> {
        let refused = |why: &str| Error::Config(format!("CONTENTERA_AGENT_SERVICE_URL {why}"));
        let base = Url::parse(address.trim()).map_err(|_| refused("is not a URL"))?;
        if !matches!(base.scheme(), "http" | "https") || base.path() != "/" {
            return Err(refused("must look like http://agent:8090"));
        }
        if !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(refused("must be only a scheme, a host and a port"));
        }
        let client = Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .read_timeout(SILENCE)
            .build()
            .map_err(|_| refused("cannot be used: the TLS setup of this machine failed"))?;
        Ok(AgentService { base, client })
    }

    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>) -> Result<Option<Self>> {
        get("CONTENTERA_AGENT_SERVICE_URL")
            .filter(|s| !s.trim().is_empty())
            .map(|s| Self::new(&s))
            .transpose()
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/agent/service", get(offered))
        .route("/agent/service/threads/{thread}/{action}", post(pass_on))
}

/// These requests last as long as the agent works.
pub(super) fn streams(path: &str) -> bool {
    path.starts_with("/agent/service/threads/")
}

async fn offered(_who: AppAccess, State(st): State<AppState>) -> Json<Value> {
    data(json!({ "available": st.agent_service.is_some() }))
}

/// One message to the agent, or the person's answer to it. The answer is the
/// service's own event stream.
async fn pass_on(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path((thread, action)): Path<(String, String)>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<Value>,
) -> std::result::Result<Response, ApiError> {
    if !who.is_agent() {
        return Err(ApiError::forbidden("send the token of an agent"));
    }
    let thread = parse_uuid(&thread, "conversation")?;
    if !matches!(action.as_str(), "messages" | "resume") {
        return Err(ApiError::not_found("no such route"));
    }
    let unavailable = |why: &str| {
        ApiError::http(
            StatusCode::BAD_GATEWAY,
            "agent_service_unavailable",
            why.to_string(),
        )
    };
    let Some(service) = &st.agent_service else {
        return Err(ApiError::http(
            StatusCode::SERVICE_UNAVAILABLE,
            "agent_service_disabled",
            "no agent service is set up",
        ));
    };
    let to = service
        .base
        .join(&format!("v1/threads/{thread}/{action}"))
        .map_err(|_| unavailable("the agent service has no usable address"))?;
    let mut request = service.client.post(to).json(&body);
    if let Some(token) = headers.get(header::AUTHORIZATION) {
        request = request.header(header::AUTHORIZATION, token);
    }
    let answer = request.send().await.map_err(|e| {
        tracing::warn!(error = %e.without_url(), "the agent service did not answer");
        unavailable("the agent service does not answer")
    })?;
    let kind = answer.headers().get(header::CONTENT_TYPE);
    let is = |what: &str| {
        kind.and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with(what))
    };
    // Its refusals have the shape of ours. Anything else is not the service.
    let kind = if answer.status().is_success() && is("text/event-stream") {
        "text/event-stream"
    } else if !answer.status().is_success() && is("application/json") {
        "application/json"
    } else {
        return Err(unavailable(
            "something else answers at the address of the agent service",
        ));
    };
    Ok((
        answer.status(),
        [
            ("content-type", kind),
            ("cache-control", "no-store"),
            ("x-accel-buffering", "no"),
        ],
        Body::from_stream(answer.bytes_stream()),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_is_a_plain_origin() {
        for good in [
            "http://agent:8090",
            "https://agent.example.com/",
            " http://127.0.0.1:1 ",
        ] {
            assert!(AgentService::new(good).is_ok(), "{good}");
        }
        for bad in [
            "agent:8090",
            "ftp://agent",
            "http://agent/v1",
            "http://me:secret@agent",
            "http://agent/?x=1",
        ] {
            let said = AgentService::new(bad).unwrap_err().to_string();
            assert!(said.contains("CONTENTERA_AGENT_SERVICE_URL"), "{said}");
            assert!(!said.contains("secret"), "{said}");
        }
    }
}
