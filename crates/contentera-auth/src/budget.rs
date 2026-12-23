//! Daily agent budgets (ADR-015): atomic per-agent, per-UTC-day counters.
//!
//! Three budgets are enforced, all configured on the agent:
//!
//! * `max_runs_per_day`: change set proposals (`POST /change-sets`,
//!   `POST /change-sets/{id}/undo`, the MCP tool `propose_changes`); one run is
//!   one proposal, whatever its outcome;
//! * `max_tool_calls_per_day`: MCP `tools/call` requests of any tool;
//! * `max_tokens_per_day`: model tokens. They are spent in the agent's own
//!   runtime, which reports them ([`AuthService::record_agent_tokens`],
//!   `POST /agents/me/usage`). A report is always recorded (the tokens are
//!   already spent); once today's total reaches the limit, every proposal and
//!   tool call is refused until the next UTC day, as for the other budgets.
//!
//! The counters are kept per agent and UTC day, so they "reset" at 00:00 UTC
//! without a job. A limit is exact, however many calls arrive at once.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use contentera_connect::accounts::{Counted, Counting, Spent};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    error::{AuthError, Result},
    service::AuthService,
};

/// What is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Budget {
    /// Change set proposals (`max_runs_per_day`).
    Proposals,
    /// MCP tool calls (`max_tool_calls_per_day`).
    ToolCalls,
    /// Model tokens reported by the agent's runtime (`max_tokens_per_day`).
    /// Not consumed per call: it gates the two budgets above.
    Tokens,
}

impl Budget {
    /// The name of the agent field that configures this budget.
    pub fn field(self) -> &'static str {
        match self {
            Budget::Proposals => "max_runs_per_day",
            Budget::ToolCalls => "max_tool_calls_per_day",
            Budget::Tokens => "max_tokens_per_day",
        }
    }
}

/// One budget after a [`AuthService::consume_agent_budget`] call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BudgetUse {
    pub budget: Budget,
    /// The agent's limit; `None` = unlimited.
    pub limit: Option<i64>,
    /// Used today, this call included when it was granted.
    pub used: i64,
    /// Calls refused today because the budget was spent (this one included
    /// when it was refused).
    pub denied_today: i64,
    pub resets_at: DateTime<Utc>,
}

impl BudgetUse {
    fn new(budget: Budget, spent: Spent) -> Self {
        BudgetUse {
            budget,
            limit: spent.limit,
            used: spent.used,
            denied_today: spent.denied,
            resets_at: next_reset(Utc::now()),
        }
    }
}

/// The answer to [`AuthService::consume_agent_budget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetOutcome {
    Granted(BudgetUse),
    Exceeded(BudgetUse),
}

/// An agent's usage today, for the admin endpoints and the agent panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentUsage {
    /// The UTC day the counters are for.
    pub day: NaiveDate,
    pub resets_at: DateTime<Utc>,
    pub proposals: i64,
    pub tool_calls: i64,
    pub proposals_denied: i64,
    pub tool_calls_denied: i64,
    /// Model tokens reported today.
    pub tokens: i64,
    /// Calls refused today because the token budget was spent.
    pub tokens_denied: i64,
}

/// 00:00 UTC of the day after `now`.
pub fn next_reset(now: DateTime<Utc>) -> DateTime<Utc> {
    let tomorrow = now.date_naive().succ_opt().unwrap_or(now.date_naive());
    tomorrow.and_hms_opt(0, 0, 0).unwrap_or_default().and_utc()
}

impl AgentUsage {
    fn empty(now: DateTime<Utc>) -> Self {
        AgentUsage {
            day: now.date_naive(),
            resets_at: next_reset(now),
            proposals: 0,
            tool_calls: 0,
            proposals_denied: 0,
            tool_calls_denied: 0,
            tokens: 0,
            tokens_denied: 0,
        }
    }
}

impl AuthService {
    /// Count one use of `budget` for `agent_id`, atomically, unless today's
    /// limit is already spent or the agent has reported its daily token budget
    /// (`max_tokens_per_day`) as used up; that refusal names
    /// [`Budget::Tokens`]. Refusals are counted too (`denied_today`).
    /// `NotFound("agent")` for an unknown agent; `budget` must be a counted
    /// budget (tokens are reported with [`AuthService::record_agent_tokens`]).
    pub async fn consume_agent_budget(
        &self,
        agent_id: Uuid,
        budget: Budget,
    ) -> Result<BudgetOutcome> {
        let what = match budget {
            Budget::Proposals => Counted::Proposals,
            Budget::ToolCalls => Counted::ToolCalls,
            Budget::Tokens => {
                return Err(AuthError::internal(
                    "tokens are reported, not consumed per call",
                ));
            }
        };
        let counting = self.db.count_agent_use(agent_id, what).await?;
        Ok(match counting.ok_or(AuthError::NotFound("agent"))? {
            Counting::Granted(s) => BudgetOutcome::Granted(BudgetUse::new(budget, s)),
            Counting::Refused(s) => BudgetOutcome::Exceeded(BudgetUse::new(budget, s)),
            Counting::OutOfTokens(s) => BudgetOutcome::Exceeded(BudgetUse::new(Budget::Tokens, s)),
        })
    }

    /// Record `tokens` model tokens the agent's runtime reports it spent
    /// today. Always recorded, even past the limit (they are spent); the
    /// answer says where the agent stands against `max_tokens_per_day`.
    /// `NotFound("agent")` for an unknown agent, `InvalidInput` for a
    /// negative count.
    pub async fn record_agent_tokens(&self, agent_id: Uuid, tokens: i64) -> Result<BudgetUse> {
        if tokens < 0 {
            return Err(AuthError::InvalidInput(
                "tokens must be zero or more".into(),
            ));
        }
        let spent = self.db.add_agent_tokens(agent_id, tokens).await?;
        Ok(BudgetUse::new(
            Budget::Tokens,
            spent.ok_or(AuthError::NotFound("agent"))?,
        ))
    }

    /// Today's usage of each agent in `ids` (zeros for an agent that has not
    /// used anything today).
    pub async fn agent_usage(&self, ids: &[Uuid]) -> Result<HashMap<Uuid, AgentUsage>> {
        let now = Utc::now();
        let mut out: HashMap<Uuid, AgentUsage> =
            ids.iter().map(|id| (*id, AgentUsage::empty(now))).collect();
        for r in self.db.agent_usage(ids).await? {
            out.insert(
                r.agent_id,
                AgentUsage {
                    day: r.day,
                    resets_at: next_reset(now),
                    proposals: r.proposals.into(),
                    tool_calls: r.tool_calls.into(),
                    proposals_denied: r.proposals_denied.into(),
                    tool_calls_denied: r.tool_calls_denied.into(),
                    tokens: r.tokens,
                    tokens_denied: r.tokens_denied.into(),
                },
            );
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reset_is_the_next_utc_midnight() {
        let now: DateTime<Utc> = "2026-12-08T23:59:59Z".parse().unwrap();
        assert_eq!(next_reset(now).to_rfc3339(), "2026-12-09T00:00:00+00:00");
        let now: DateTime<Utc> = "2026-12-31T00:00:00Z".parse().unwrap();
        assert_eq!(next_reset(now).to_rfc3339(), "2027-01-01T00:00:00+00:00");
    }

    #[test]
    fn budgets_name_their_agent_field() {
        assert_eq!(Budget::Proposals.field(), "max_runs_per_day");
        assert_eq!(Budget::ToolCalls.field(), "max_tool_calls_per_day");
        assert_eq!(Budget::Tokens.field(), "max_tokens_per_day");
    }
}
