//! Agent budgets at the edge (ADR-015): REST and MCP both call
//! [`consume`], so a budget means the same on every protocol.
//!
//! The counters live in PostgreSQL (`ochna_agent_usage`) unless the node has
//! Valkey (`CONTENTERA_VALKEY_URL`, ADR-025): then every node counts in Valkey
//! with one atomic script per call, and the limits are still read from the
//! agent in PostgreSQL, so a changed limit applies on the next call.

use std::{collections::HashMap, sync::Arc};

use axum::http::StatusCode;
use contentera_audit::{ActivityRecord, Actor, AuditService, actions};
use contentera_auth::{Accountability, AgentUsage, AuthService, Budget, BudgetOutcome, BudgetUse};
use serde_json::json;
use uuid::Uuid;

use crate::{
    error::ApiError,
    valkey::{Limits, Unavailable, Valkey},
};

/// Where this node counts agent budgets.
#[derive(Clone, Default)]
pub struct Budgets {
    valkey: Option<Arc<Valkey>>,
}

impl Budgets {
    /// Count in PostgreSQL (the default).
    pub fn postgres() -> Self {
        Budgets { valkey: None }
    }

    /// Count in this Valkey.
    pub fn valkey(v: Arc<Valkey>) -> Self {
        Budgets { valkey: Some(v) }
    }

    /// `postgres` or `valkey`.
    pub fn store(&self) -> &'static str {
        if self.valkey.is_some() {
            "valkey"
        } else {
            "postgres"
        }
    }

    /// The Valkey connection, when budgets are counted there.
    pub fn valkey_connection(&self) -> Option<&Arc<Valkey>> {
        self.valkey.as_ref()
    }

    /// Count one use of `budget` for `agent` (see
    /// [`AuthService::consume_agent_budget`]).
    pub async fn consume(
        &self,
        auth: &AuthService,
        agent: Uuid,
        budget: Budget,
    ) -> Result<BudgetOutcome, ApiError> {
        let Some(v) = &self.valkey else {
            return Ok(auth.consume_agent_budget(agent, budget).await?);
        };
        let limits = limits(auth, agent).await?;
        v.consume(agent, budget, limits).await.map_err(unavailable)
    }

    /// Record tokens reported by the agent's runtime (see
    /// [`AuthService::record_agent_tokens`]).
    pub async fn record_tokens(
        &self,
        auth: &AuthService,
        agent: Uuid,
        tokens: i64,
    ) -> Result<BudgetUse, ApiError> {
        let Some(v) = &self.valkey else {
            return Ok(auth.record_agent_tokens(agent, tokens).await?);
        };
        if tokens < 0 {
            return Err(contentera_auth::AuthError::InvalidInput(
                "tokens must be zero or more".into(),
            )
            .into());
        }
        let limit = limits(auth, agent).await?.tokens;
        v.record_tokens(agent, tokens, limit)
            .await
            .map_err(unavailable)
    }

    /// Today's usage of each agent.
    pub async fn usage(
        &self,
        auth: &AuthService,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, AgentUsage>, ApiError> {
        match &self.valkey {
            None => Ok(auth.agent_usage(ids).await?),
            Some(v) => v.usage(ids).await.map_err(unavailable),
        }
    }
}

/// The agent's limits, read fresh (`NotFound("agent")` for an unknown one).
async fn limits(auth: &AuthService, agent: Uuid) -> Result<Limits, ApiError> {
    let a = auth.get_agent(agent).await?;
    Ok(Limits {
        proposals: a.max_runs_per_day.map(i64::from),
        tool_calls: a.max_tool_calls_per_day.map(i64::from),
        tokens: a.max_tokens_per_day,
    })
}

/// Valkey could not count: the call is refused (an agent must not run
/// unbudgeted), with a retryable `503`.
fn unavailable(e: Unavailable) -> ApiError {
    tracing::warn!(error = %e, "agent budget could not be counted");
    ApiError::http(
        StatusCode::SERVICE_UNAVAILABLE,
        "budget_store_unavailable",
        "agent budgets cannot be counted right now; retry shortly",
    )
    .with_details(json!({ "retry_after": 1 }))
}

/// The pseudo collection under which budget refusals are keyed (`item` = the
/// agent id).
pub const AGENT_COLLECTION: &str = "$agents";

/// The refusal as REST and MCP show it: `429 agent_budget_exceeded`, with the
/// budget, its limit, today's use and the reset time in `details`.
pub fn exceeded_error(u: &BudgetUse) -> ApiError {
    let what = match u.budget {
        Budget::Proposals => "change set proposals",
        Budget::ToolCalls => "tool calls",
        Budget::Tokens => "model tokens",
    };
    let limit = u.limit.unwrap_or(0);
    let retry_after = (u.resets_at - chrono::Utc::now()).num_seconds().max(1);
    ApiError::http(
        StatusCode::TOO_MANY_REQUESTS,
        "agent_budget_exceeded",
        format!(
            "this agent has used its daily budget of {limit} {what} ({}); it resets at {}",
            u.budget.field(),
            u.resets_at.to_rfc3339()
        ),
    )
    .with_details(json!({
        "budget": u.budget.field(),
        "limit": u.limit,
        "used": u.used,
        "resets_at": u.resets_at,
        "retry_after": retry_after,
    }))
}

/// Count one use of `budget` when `who` is an agent (people and API tokens
/// have no budget). Refusals are written to the activity log.
pub async fn consume(
    budgets: &Budgets,
    auth: &AuthService,
    audit: &AuditService,
    who: &Accountability,
    budget: Budget,
) -> Result<(), ApiError> {
    let Some(agent) = who.agent_id else {
        return Ok(());
    };
    match budgets.consume(auth, agent, budget).await? {
        BudgetOutcome::Granted(_) => Ok(()),
        BudgetOutcome::Exceeded(u) => {
            // The first refusal of the day, then every 100th: a runaway agent
            // must not fill the log.
            if u.denied_today == 1 || u.denied_today % 100 == 0 {
                let activity =
                    ActivityRecord::new(Actor::from(who), actions::AGENT_BUDGET_EXCEEDED)
                        .item(AGENT_COLLECTION, agent.to_string())
                        .ip(who.ip.clone())
                        .summary(json!({
                            "budget": u.budget.field(),
                            "limit": u.limit,
                            "used": u.used,
                            "denied_today": u.denied_today,
                        }));
                let logged = async {
                    let mut tx = audit.pool().begin().await?;
                    audit.record(&mut tx, activity, None).await?;
                    tx.commit()
                        .await
                        .map_err(contentera_audit::AuditError::from)
                }
                .await;
                if let Err(e) = logged {
                    tracing::warn!(error = %e, "could not record the budget refusal");
                }
            }
            Err(exceeded_error(&u))
        }
    }
}
