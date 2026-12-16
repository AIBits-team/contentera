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
//! A counter is one row per agent and UTC day, updated with a single
//! `INSERT ... ON CONFLICT DO UPDATE ... WHERE used < limit`: the row lock
//! serialises concurrent callers, so the limit is exact. A new day is a new
//! row: counters "reset" at 00:00 UTC without a job.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sqlx::Row;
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

    fn limit_column(self) -> &'static str {
        self.field()
    }

    fn used_column(self) -> &'static str {
        match self {
            Budget::Proposals => "proposals",
            Budget::ToolCalls => "tool_calls",
            Budget::Tokens => "tokens",
        }
    }

    fn denied_column(self) -> &'static str {
        match self {
            Budget::Proposals => "proposals_denied",
            Budget::ToolCalls => "tool_calls_denied",
            Budget::Tokens => "tokens_denied",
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
        if budget == Budget::Tokens {
            return Err(AuthError::Internal(
                "tokens are reported, not consumed per call".into(),
            ));
        }
        let (limit_col, used, denied) = (
            budget.limit_column(),
            budget.used_column(),
            budget.denied_column(),
        );
        // `a` is the agent (its limits), `d` the UTC day. The upsert's WHERE
        // is evaluated under the row lock against the latest row version.
        let sql = format!(
            "WITH a AS (SELECT {limit_col}::bigint AS lim, max_tokens_per_day AS tok \
                        FROM ochna_agents WHERE id = $1), \
                  d AS (SELECT (now() AT TIME ZONE 'UTC')::date AS day), \
                  ins AS ( \
                    INSERT INTO ochna_agent_usage (agent_id, day, {used}) \
                    SELECT $1::uuid, d.day, 1 FROM a, d \
                     WHERE (a.lim IS NULL OR a.lim >= 1) AND (a.tok IS NULL OR a.tok >= 1) \
                    ON CONFLICT (agent_id, day) DO UPDATE \
                       SET {used} = ochna_agent_usage.{used} + 1 \
                       WHERE ((SELECT lim FROM a) IS NULL \
                              OR ochna_agent_usage.{used} < (SELECT lim FROM a)) \
                         AND ((SELECT tok FROM a) IS NULL \
                              OR ochna_agent_usage.tokens < (SELECT tok FROM a)) \
                    RETURNING {used}::bigint AS used, {denied}::bigint AS denied) \
             SELECT (SELECT count(*) FROM a) AS found, (SELECT lim FROM a) AS lim, \
                    (SELECT tok FROM a) AS tok, \
                    (SELECT used FROM ins) AS used, (SELECT denied FROM ins) AS denied"
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(agent_id)
            .fetch_one(self.pool())
            .await?;
        if row.try_get::<i64, _>("found")? == 0 {
            return Err(AuthError::NotFound("agent"));
        }
        let limit: Option<i64> = row.try_get("lim")?;
        let tokens_limit: Option<i64> = row.try_get("tok")?;
        let resets_at = next_reset(Utc::now());
        if let Some(used) = row.try_get::<Option<i64>, _>("used")? {
            return Ok(BudgetOutcome::Granted(BudgetUse {
                budget,
                limit,
                used,
                denied_today: row.try_get::<Option<i64>, _>("denied")?.unwrap_or(0),
                resets_at,
            }));
        }
        // Spent: count the refusal against the budget that refused (the
        // tokens first: when they are gone, nothing else matters) and report
        // today's numbers. `$2` is the token limit.
        let sql = format!(
            "INSERT INTO ochna_agent_usage (agent_id, day, tokens_denied, {denied}) \
             VALUES ($1, (now() AT TIME ZONE 'UTC')::date, \
                     CASE WHEN $2::bigint <= 0 THEN 1 ELSE 0 END, \
                     CASE WHEN $2::bigint <= 0 THEN 0 ELSE 1 END) \
             ON CONFLICT (agent_id, day) DO UPDATE SET \
                tokens_denied = ochna_agent_usage.tokens_denied \
                    + CASE WHEN ochna_agent_usage.tokens >= $2::bigint THEN 1 ELSE 0 END, \
                {denied} = ochna_agent_usage.{denied} \
                    + CASE WHEN ochna_agent_usage.tokens >= $2::bigint THEN 0 ELSE 1 END \
             RETURNING {used}::bigint AS used, {denied}::bigint AS denied, \
                       tokens, tokens_denied::bigint AS tokens_denied, \
                       (tokens >= $2::bigint) IS TRUE AS by_tokens"
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(agent_id)
            .bind(tokens_limit)
            .fetch_one(self.pool())
            .await?;
        if row.try_get::<bool, _>("by_tokens")? {
            return Ok(BudgetOutcome::Exceeded(BudgetUse {
                budget: Budget::Tokens,
                limit: tokens_limit,
                used: row.try_get("tokens")?,
                denied_today: row.try_get("tokens_denied")?,
                resets_at,
            }));
        }
        Ok(BudgetOutcome::Exceeded(BudgetUse {
            budget,
            limit,
            used: row.try_get("used")?,
            denied_today: row.try_get("denied")?,
            resets_at,
        }))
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
        let row = sqlx::query(
            "WITH a AS (SELECT max_tokens_per_day AS tok FROM ochna_agents WHERE id = $1), \
                  ins AS ( \
                    INSERT INTO ochna_agent_usage (agent_id, day, tokens) \
                    SELECT $1::uuid, (now() AT TIME ZONE 'UTC')::date, $2 FROM a \
                    ON CONFLICT (agent_id, day) DO UPDATE \
                       SET tokens = ochna_agent_usage.tokens + $2 \
                    RETURNING tokens, tokens_denied::bigint AS tokens_denied) \
             SELECT (SELECT count(*) FROM a) AS found, (SELECT tok FROM a) AS tok, \
                    (SELECT tokens FROM ins) AS tokens, \
                    (SELECT tokens_denied FROM ins) AS tokens_denied",
        )
        .bind(agent_id)
        .bind(tokens)
        .fetch_one(self.pool())
        .await?;
        if row.try_get::<i64, _>("found")? == 0 {
            return Err(AuthError::NotFound("agent"));
        }
        Ok(BudgetUse {
            budget: Budget::Tokens,
            limit: row.try_get("tok")?,
            used: row.try_get::<Option<i64>, _>("tokens")?.unwrap_or(0),
            denied_today: row.try_get::<Option<i64>, _>("tokens_denied")?.unwrap_or(0),
            resets_at: next_reset(Utc::now()),
        })
    }

    /// Today's usage of each agent in `ids` (zeros for an agent that has not
    /// used anything today).
    pub async fn agent_usage(&self, ids: &[Uuid]) -> Result<HashMap<Uuid, AgentUsage>> {
        let now = Utc::now();
        let rows = sqlx::query(
            "SELECT agent_id, day, proposals, tool_calls, proposals_denied, tool_calls_denied, \
                    tokens, tokens_denied \
             FROM ochna_agent_usage \
             WHERE agent_id = ANY($1) AND day = (now() AT TIME ZONE 'UTC')::date",
        )
        .bind(ids)
        .fetch_all(self.pool())
        .await?;
        let mut out: HashMap<Uuid, AgentUsage> =
            ids.iter().map(|id| (*id, AgentUsage::empty(now))).collect();
        for r in rows {
            let id: Uuid = r.try_get("agent_id")?;
            out.insert(
                id,
                AgentUsage {
                    day: r.try_get("day")?,
                    resets_at: next_reset(now),
                    proposals: i64::from(r.try_get::<i32, _>("proposals")?),
                    tool_calls: i64::from(r.try_get::<i32, _>("tool_calls")?),
                    proposals_denied: i64::from(r.try_get::<i32, _>("proposals_denied")?),
                    tool_calls_denied: i64::from(r.try_get::<i32, _>("tool_calls_denied")?),
                    tokens: r.try_get("tokens")?,
                    tokens_denied: i64::from(r.try_get::<i32, _>("tokens_denied")?),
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
