//! Agents, whom they act for, and what they used of their daily budgets.

use chrono::{DateTime, NaiveDate, Utc};
use contentera_connect_macros::served;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow};
use uuid::Uuid;

use super::{
    Result, has_code,
    tokens::{TOKEN_STATE, TokenState},
};
use crate::PostgresConnector;

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct AgentRow {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub owner_user_id: Uuid,
    pub status: String,
    pub autonomy_level: String,
    pub cap_role_id: Option<Uuid>,
    pub max_runs_per_day: Option<i32>,
    pub max_tokens_per_day: Option<i64>,
    pub max_tool_calls_per_day: Option<i32>,
    pub capability_scope: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const AGENT: &str = "id, name, description, owner_user_id, status, autonomy_level, cap_role_id, \
     max_runs_per_day, max_tokens_per_day, max_tool_calls_per_day, capability_scope, \
     created_at, updated_at";

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct NewAgentRow<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub owner_user_id: Uuid,
    pub autonomy_level: &'a str,
    pub cap_role_id: Option<Uuid>,
    pub max_runs_per_day: Option<i32>,
    pub max_tokens_per_day: Option<i64>,
    pub max_tool_calls_per_day: Option<i32>,
}

/// `None` keeps what is stored, `Some(None)` clears it.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct AgentChange<'a> {
    #[serde(borrow)]
    pub name: Option<&'a str>,
    #[serde(borrow)]
    pub description: Option<&'a str>,
    pub owner_user_id: Option<Uuid>,
    #[serde(borrow)]
    pub status: Option<&'a str>,
    #[serde(borrow)]
    pub autonomy_level: Option<&'a str>,
    #[serde(with = "contentera_core::twice")]
    pub cap_role_id: Option<Option<Uuid>>,
    #[serde(with = "contentera_core::twice")]
    pub max_runs_per_day: Option<Option<i32>>,
    #[serde(with = "contentera_core::twice")]
    pub max_tokens_per_day: Option<Option<i64>>,
    #[serde(with = "contentera_core::twice")]
    pub max_tool_calls_per_day: Option<Option<i32>>,
    #[serde(with = "contentera_core::twice")]
    pub capability_scope: Option<Option<Value>>,
}

/// What became of an agent that should be stored.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum AgentWrite {
    Stored(Box<AgentRow>),
    /// There is no such agent.
    Missing,
    NoSuchOwner,
    NoSuchRole,
}

fn written(result: sqlx::Result<Option<AgentRow>>) -> Result<AgentWrite> {
    match result {
        Ok(Some(agent)) => Ok(AgentWrite::Stored(Box::new(agent))),
        Ok(None) => Ok(AgentWrite::Missing),
        Err(e) if has_code(&e, &["23503", "23001"]) => {
            let role = e
                .as_database_error()
                .and_then(|e| e.constraint())
                .is_some_and(|c| c.contains("cap_role"));
            Ok(if role {
                AgentWrite::NoSuchRole
            } else {
                AgentWrite::NoSuchOwner
            })
        }
        Err(e) => Err(e.into()),
    }
}

/// An agent with whom it acts for and the rights of both roles.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct AgentRightsRow {
    pub agent_id: Uuid,
    pub agent_status: String,
    pub autonomy_level: String,
    pub cap_role_id: Option<Uuid>,
    pub cap_admin: bool,
    pub cap_app: bool,
    pub owner_id: Uuid,
    pub owner_status: String,
    /// The owner's.
    pub role_id: Option<Uuid>,
    pub owner_admin: bool,
    pub owner_app: bool,
}

/// `a` is the agent, `u` the owner, `r` the owner's role, `c` the cap role.
const RIGHTS: &str = "a.id AS agent_id, a.status AS agent_status, \
     a.autonomy_level, a.cap_role_id, \
     COALESCE(c.admin_access, false) AS cap_admin, COALESCE(c.app_access, false) AS cap_app, \
     u.id AS owner_id, u.status AS owner_status, u.role_id, \
     COALESCE(r.admin_access, false) AS owner_admin, COALESCE(r.app_access, false) AS owner_app";

const RIGHTS_FROM: &str = "JOIN ochna_users u ON u.id = a.owner_user_id \
     LEFT JOIN ochna_roles r ON r.id = u.role_id \
     LEFT JOIN ochna_roles c ON c.id = a.cap_role_id";

#[derive(Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct AgentTokenRow {
    #[sqlx(flatten)]
    pub token: TokenState,
    #[sqlx(flatten)]
    pub agent: AgentRightsRow,
}

/// What an agent does a limited number of times a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Counted {
    Proposals,
    ToolCalls,
}

impl Counted {
    /// Columns: the agent's limit, the number used, the number refused.
    fn columns(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Counted::Proposals => ("max_runs_per_day", "proposals", "proposals_denied"),
            Counted::ToolCalls => ("max_tool_calls_per_day", "tool_calls", "tool_calls_denied"),
        }
    }
}

/// A budget today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow, serde::Serialize, serde::Deserialize)]
pub struct Spent {
    /// `None` is unlimited.
    pub limit: Option<i64>,
    pub used: i64,
    pub denied: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Counting {
    Granted(Spent),
    /// The limit is reached.
    Refused(Spent),
    /// The agent's model tokens are used up.
    OutOfTokens(Spent),
}

/// An agent's counters of one UTC day.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct AgentUsageRow {
    pub agent_id: Uuid,
    pub day: NaiveDate,
    pub proposals: i32,
    pub tool_calls: i32,
    pub proposals_denied: i32,
    pub tool_calls_denied: i32,
    pub tokens: i64,
    pub tokens_denied: i32,
}

#[derive(FromRow)]
struct CountedRow {
    found: i64,
    lim: Option<i64>,
    tok: Option<i64>,
    used: Option<i64>,
    denied: Option<i64>,
}

#[derive(FromRow)]
struct RefusedRow {
    used: i64,
    denied: i64,
    tokens: i64,
    tokens_denied: i64,
    by_tokens: bool,
}

#[served(Database)]
impl PostgresConnector {
    #[reads]
    pub async fn agent(&self, id: Uuid) -> Result<Option<AgentRow>> {
        let sql = format!("SELECT {AGENT} FROM ochna_agents WHERE id = $1");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// All agents, or those of one owner, by name.
    #[reads]
    pub async fn agents(&self, owner: Option<Uuid>) -> Result<Vec<AgentRow>> {
        let sql = format!(
            "SELECT {AGENT} FROM ochna_agents \
             WHERE $1::uuid IS NULL OR owner_user_id = $1 ORDER BY lower(name), created_at"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(owner)
            .fetch_all(&self.pool)
            .await?)
    }

    pub async fn add_agent(&self, new: NewAgentRow<'_>) -> Result<AgentWrite> {
        let sql = format!(
            "INSERT INTO ochna_agents (name, description, owner_user_id, autonomy_level, \
             cap_role_id, max_runs_per_day, max_tokens_per_day, max_tool_calls_per_day) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING {AGENT}"
        );
        let added = sqlx::query_as(AssertSqlSafe(sql))
            .bind(new.name)
            .bind(new.description)
            .bind(new.owner_user_id)
            .bind(new.autonomy_level)
            .bind(new.cap_role_id)
            .bind(new.max_runs_per_day)
            .bind(new.max_tokens_per_day)
            .bind(new.max_tool_calls_per_day)
            .fetch_optional(&self.pool)
            .await;
        written(added)
    }

    pub async fn change_agent(&self, id: Uuid, change: AgentChange<'_>) -> Result<AgentWrite> {
        let sql = format!(
            "UPDATE ochna_agents SET name = COALESCE($2, name), \
             description = COALESCE($3, description), \
             owner_user_id = COALESCE($4, owner_user_id), \
             status = COALESCE($5, status), \
             autonomy_level = COALESCE($6, autonomy_level), \
             cap_role_id = CASE WHEN $7 THEN $8 ELSE cap_role_id END, \
             max_runs_per_day = CASE WHEN $9 THEN $10 ELSE max_runs_per_day END, \
             max_tokens_per_day = CASE WHEN $11 THEN $12 ELSE max_tokens_per_day END, \
             max_tool_calls_per_day = CASE WHEN $13 THEN $14 ELSE max_tool_calls_per_day END, \
             capability_scope = CASE WHEN $15 THEN $16 ELSE capability_scope END, \
             updated_at = now() \
             WHERE id = $1 RETURNING {AGENT}"
        );
        let changed = sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .bind(change.name)
            .bind(change.description)
            .bind(change.owner_user_id)
            .bind(change.status)
            .bind(change.autonomy_level)
            .bind(change.cap_role_id.is_some())
            .bind(change.cap_role_id.flatten())
            .bind(change.max_runs_per_day.is_some())
            .bind(change.max_runs_per_day.flatten())
            .bind(change.max_tokens_per_day.is_some())
            .bind(change.max_tokens_per_day.flatten())
            .bind(change.max_tool_calls_per_day.is_some())
            .bind(change.max_tool_calls_per_day.flatten())
            .bind(change.capability_scope.is_some())
            .bind(change.capability_scope.flatten())
            .fetch_optional(&self.pool)
            .await;
        written(changed)
    }

    /// Delete an agent with its tokens. `false` when there is no such agent.
    pub async fn drop_agent(&self, id: Uuid) -> Result<bool> {
        let done = sqlx::query("DELETE FROM ochna_agents WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() > 0)
    }

    #[reads]
    pub async fn agent_rights(&self, id: Uuid) -> Result<Option<AgentRightsRow>> {
        let sql = format!("SELECT {RIGHTS} FROM ochna_agents a {RIGHTS_FROM} WHERE a.id = $1");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// An agent's token with the agent.
    #[reads]
    pub async fn agent_token(&self, hash: &[u8]) -> Result<Option<AgentTokenRow>> {
        let sql = format!(
            "SELECT {TOKEN_STATE}, {RIGHTS} FROM ochna_agent_tokens t \
             JOIN ochna_agents a ON a.id = t.agent_id {RIGHTS_FROM} WHERE t.token_hash = $1"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(hash)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// Count one use for today (UTC) unless the limit is reached; refusals
    /// are counted too. The limit is exact, however many ask at once. `None`
    /// when there is no such agent.
    pub async fn count_agent_use(&self, agent: Uuid, what: Counted) -> Result<Option<Counting>> {
        let (limit, used, denied) = what.columns();
        // `a` is the agent (its limits), `d` the UTC day. The upsert's WHERE
        // is evaluated under the row lock against the latest row version.
        let sql = format!(
            "WITH a AS (SELECT {limit}::bigint AS lim, max_tokens_per_day AS tok \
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
        let row: CountedRow = sqlx::query_as(AssertSqlSafe(sql))
            .bind(agent)
            .fetch_one(&self.pool)
            .await?;
        if row.found == 0 {
            return Ok(None);
        }
        if let Some(used) = row.used {
            return Ok(Some(Counting::Granted(Spent {
                limit: row.lim,
                used,
                denied: row.denied.unwrap_or(0),
            })));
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
        let refused: RefusedRow = sqlx::query_as(AssertSqlSafe(sql))
            .bind(agent)
            .bind(row.tok)
            .fetch_one(&self.pool)
            .await?;
        Ok(Some(if refused.by_tokens {
            Counting::OutOfTokens(Spent {
                limit: row.tok,
                used: refused.tokens,
                denied: refused.tokens_denied,
            })
        } else {
            Counting::Refused(Spent {
                limit: row.lim,
                used: refused.used,
                denied: refused.denied,
            })
        }))
    }

    /// Add model tokens to today's, also past the limit. `None` when there
    /// is no such agent.
    pub async fn add_agent_tokens(&self, agent: Uuid, tokens: i64) -> Result<Option<Spent>> {
        Ok(sqlx::query_as(
            "WITH a AS (SELECT max_tokens_per_day AS tok FROM ochna_agents WHERE id = $1), \
                  ins AS ( \
                    INSERT INTO ochna_agent_usage (agent_id, day, tokens) \
                    SELECT $1::uuid, (now() AT TIME ZONE 'UTC')::date, $2 FROM a \
                    ON CONFLICT (agent_id, day) DO UPDATE \
                       SET tokens = ochna_agent_usage.tokens + $2 \
                    RETURNING tokens, tokens_denied::bigint AS denied) \
             SELECT a.tok AS \"limit\", ins.tokens AS used, ins.denied FROM a, ins",
        )
        .bind(agent)
        .bind(tokens)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Today's counters of these agents; one that did nothing yet is absent.
    #[reads]
    pub async fn agent_usage(&self, agents: &[Uuid]) -> Result<Vec<AgentUsageRow>> {
        Ok(sqlx::query_as(
            "SELECT agent_id, day, proposals, tool_calls, proposals_denied, tool_calls_denied, \
             tokens, tokens_denied FROM ochna_agent_usage \
             WHERE agent_id = ANY($1) AND day = (now() AT TIME ZONE 'UTC')::date",
        )
        .bind(agents)
        .fetch_all(&self.pool)
        .await?)
    }
}
