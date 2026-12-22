//! Agent administration (ADR-010): agents, their tokens, pause and resume.
//! Every agent comes with today's `usage` against its daily budgets
//! (ADR-015); `GET /agents/mine` lets an owner see their own agents.
//!
//! Administrators only (the [`HumanAdmin`] extractor comes first in every handler),
//! and never through an agent token: an agent cannot create or change agents
//! or mint tokens, even when it is itself an admin. The exceptions are the
//! agent's own `GET /agents/me` and `POST /agents/me/usage`, where its runtime
//! reads its budgets and reports the model tokens it spent.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use chrono::{DateTime, Utc};
use contentera_auth::{Agent, AgentStatus, AgentUpdate, AutonomyLevel, NewAgent};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{data, parse_uuid};
use crate::{
    error::ApiError,
    extract::{ApiJson, Authed, HumanAdmin},
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/agents", get(list_agents).post(create_agent))
        .route("/agents/mine", get(my_agents))
        .route("/agents/me", get(agent_me))
        .route("/agents/me/usage", post(report_usage))
        .route(
            "/agents/{id}",
            get(get_agent).patch(update_agent).delete(delete_agent),
        )
        .route(
            "/agents/{id}/tokens",
            get(list_agent_tokens).post(create_agent_token),
        )
        .route("/agents/{id}/tokens/{tid}", delete(revoke_agent_token))
        .route("/agents/{id}/pause", post(pause_agent))
        .route("/agents/{id}/resume", post(resume_agent))
}

/// The routes an agent's runtime calls about itself, served by the `agent`
/// role next to `/mcp`: who am I (with today's usage) and the token report.
pub fn runtime_routes() -> Router<AppState> {
    Router::new()
        .route("/agents/me", get(agent_me))
        .route("/agents/me/usage", post(report_usage))
}

/// `Option<Option<T>>` for PATCH bodies: absent = leave alone, `null` = clear.
fn nullable<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(d)?))
}

/// The agents with today's usage (daily counters, reset at 00:00 UTC) next to
/// their budgets.
async fn with_usage(st: &AppState, agents: Vec<Agent>) -> Result<Value, ApiError> {
    let ids: Vec<Uuid> = agents.iter().map(|a| a.id).collect();
    let mut usage = st.budgets.usage(&st.auth, &ids).await?;
    Ok(Value::Array(
        agents
            .iter()
            .map(|a| {
                let mut v = serde_json::to_value(a).unwrap_or(Value::Null);
                v["usage"] = serde_json::to_value(usage.remove(&a.id)).unwrap_or(Value::Null);
                v
            })
            .collect(),
    ))
}

async fn list_agents(_a: HumanAdmin, State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let agents = st.auth.list_agents(None).await?;
    Ok(data(with_usage(&st, agents).await?))
}

/// The caller's own agents (any signed-in person, read only): what the agent
/// panel shows. An agent token cannot ask.
async fn my_agents(
    Authed(who): Authed,
    State(st): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    if who.is_agent() {
        return Err(ApiError::forbidden("agents cannot list agents"));
    }
    let agents = st.auth.list_agents(Some(who.user_id)).await?;
    Ok(data(with_usage(&st, agents).await?))
}

/// The calling agent itself, with today's usage: what its runtime checks
/// before it spends model tokens. Agent credentials only.
async fn agent_me(
    Authed(who): Authed,
    State(st): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let Some(id) = who.agent_id else {
        return Err(ApiError::forbidden(
            "only an agent token can ask for /agents/me",
        ));
    };
    let agent = with_usage(&st, vec![st.auth.get_agent(id).await?]).await?;
    Ok(data(agent[0].clone()))
}

/// The most tokens one report may carry (a guard against a garbage number,
/// far above any single model call).
const MAX_TOKENS_PER_REPORT: i64 = 100_000_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UsageReportBody {
    /// Model tokens spent since the last report (input and output together).
    tokens: i64,
}

/// `POST /agents/me/usage`: the agent's runtime reports the model tokens it
/// spent (ADR-015). Always recorded, even past the limit (they are spent);
/// once today's total reaches `max_tokens_per_day`, proposals and MCP tool
/// calls answer `429 agent_budget_exceeded` until 00:00 UTC.
async fn report_usage(
    Authed(who): Authed,
    State(st): State<AppState>,
    ApiJson(b): ApiJson<UsageReportBody>,
) -> Result<Json<Value>, ApiError> {
    let Some(id) = who.agent_id else {
        return Err(ApiError::forbidden(
            "only an agent token reports token usage",
        ));
    };
    if !(0..=MAX_TOKENS_PER_REPORT).contains(&b.tokens) {
        return Err(ApiError::invalid_value(
            "tokens",
            format!("tokens must be between 0 and {MAX_TOKENS_PER_REPORT}"),
        ));
    }
    let u = st.budgets.record_tokens(&st.auth, id, b.tokens).await?;
    Ok(data(json!({
        "budget": u.budget.field(),
        "limit": u.limit,
        "used": u.used,
        "remaining": u.limit.map(|l| (l - u.used).max(0)),
        "exceeded": u.limit.is_some_and(|l| u.used >= l),
        "resets_at": u.resets_at,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateAgentBody {
    name: String,
    #[serde(default)]
    description: String,
    /// Defaults to the caller.
    #[serde(default)]
    owner_user_id: Option<Uuid>,
    #[serde(default)]
    autonomy_level: Option<AutonomyLevel>,
    #[serde(default)]
    cap_role_id: Option<Uuid>,
    #[serde(default)]
    max_runs_per_day: Option<i32>,
    #[serde(default)]
    max_tokens_per_day: Option<i64>,
    #[serde(default)]
    max_tool_calls_per_day: Option<i32>,
}

async fn create_agent(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    ApiJson(b): ApiJson<CreateAgentBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let agent = st
        .auth
        .create_agent(NewAgent {
            name: b.name,
            description: b.description,
            owner_user_id: b.owner_user_id.unwrap_or(who.user_id),
            autonomy_level: b.autonomy_level.unwrap_or_default(),
            cap_role_id: b.cap_role_id,
            max_runs_per_day: b.max_runs_per_day,
            max_tokens_per_day: b.max_tokens_per_day,
            max_tool_calls_per_day: b.max_tool_calls_per_day,
        })
        .await?;
    let agent = with_usage(&st, vec![agent]).await?;
    Ok((StatusCode::CREATED, data(agent[0].clone())))
}

async fn get_agent(
    _a: HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let id = parse_uuid(&id, "agent")?;
    let agent = with_usage(&st, vec![st.auth.get_agent(id).await?]).await?;
    Ok(data(agent[0].clone()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PatchAgentBody {
    name: Option<String>,
    description: Option<String>,
    owner_user_id: Option<Uuid>,
    status: Option<AgentStatus>,
    autonomy_level: Option<AutonomyLevel>,
    #[serde(default, deserialize_with = "nullable")]
    cap_role_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "nullable")]
    max_runs_per_day: Option<Option<i32>>,
    #[serde(default, deserialize_with = "nullable")]
    max_tokens_per_day: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    max_tool_calls_per_day: Option<Option<i32>>,
    /// Allow and deny patterns over capability names (ADR-020); `null`
    /// clears the scope.
    #[serde(default, deserialize_with = "nullable")]
    capability_scope: Option<Option<contentera_auth::CapabilityScope>>,
}

async fn update_agent(
    _a: HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
    ApiJson(b): ApiJson<PatchAgentBody>,
) -> Result<Json<Value>, ApiError> {
    let id = parse_uuid(&id, "agent")?;
    let upd = AgentUpdate {
        name: b.name,
        description: b.description,
        owner_user_id: b.owner_user_id,
        status: b.status,
        autonomy_level: b.autonomy_level,
        cap_role_id: b.cap_role_id,
        max_runs_per_day: b.max_runs_per_day,
        max_tokens_per_day: b.max_tokens_per_day,
        max_tool_calls_per_day: b.max_tool_calls_per_day,
    };
    if upd.is_empty() && b.capability_scope.is_none() {
        return Err(ApiError::invalid_operation("nothing to update"));
    }
    // Validate before anything is written.
    if let Some(Some(s)) = &b.capability_scope {
        s.validate()?;
    }
    let mut agent = if upd.is_empty() {
        st.auth.get_agent(id).await?
    } else {
        st.auth.update_agent(id, upd).await?
    };
    if let Some(scope) = b.capability_scope {
        agent = st.auth.set_capability_scope(id, scope).await?;
    }
    let agent = with_usage(&st, vec![agent]).await?;
    Ok(data(agent[0].clone()))
}

async fn delete_agent(
    _a: HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = parse_uuid(&id, "agent")?;
    st.auth.delete_agent(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn pause_agent(
    _a: HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let id = parse_uuid(&id, "agent")?;
    let agent = with_usage(&st, vec![st.auth.pause_agent(id).await?]).await?;
    Ok(data(agent[0].clone()))
}

async fn resume_agent(
    _a: HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let id = parse_uuid(&id, "agent")?;
    let agent = with_usage(&st, vec![st.auth.resume_agent(id).await?]).await?;
    Ok(data(agent[0].clone()))
}

async fn list_agent_tokens(
    _a: HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let id = parse_uuid(&id, "agent")?;
    st.auth.get_agent(id).await?; // 404 for an unknown agent
    Ok(data(st.auth.list_agent_tokens(id).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateAgentTokenBody {
    name: String,
    /// Defaults to now + `CONTENTERA_AGENT_TOKEN_TTL_SECS` (24 hours).
    #[serde(default)]
    expires_at: Option<DateTime<Utc>>,
}

async fn create_agent_token(
    _a: HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
    ApiJson(b): ApiJson<CreateAgentTokenBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let id = parse_uuid(&id, "agent")?;
    // Without an expiry: the setting auth.agent_token_ttl_secs (ADR-030).
    let ttl = st
        .setting_u64(contentera_core::settings::AUTH_AGENT_TOKEN_TTL)
        .await;
    let expires_at = b.expires_at.or_else(|| {
        Some(Utc::now() + chrono::Duration::seconds(i64::try_from(ttl).unwrap_or(86_400)))
    });
    let created = st.auth.create_agent_token(id, &b.name, expires_at).await?;
    let mut body = serde_json::to_value(&created.info)
        .map_err(|e| ApiError::internal(format!("serialise token: {e}")))?;
    // The only time the secret is ever shown.
    body["token"] = json!(created.token.expose());
    Ok((StatusCode::CREATED, data(body)))
}

async fn revoke_agent_token(
    _a: HumanAdmin,
    State(st): State<AppState>,
    Path((id, tid)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let id = parse_uuid(&id, "agent")?;
    let tid = parse_uuid(&tid, "token")?;
    st.auth.revoke_agent_token(id, tid).await?;
    Ok(StatusCode::NO_CONTENT)
}
