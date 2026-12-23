//! Agents (ADR-010): principals that act on behalf of an owner, with their
//! own permission cap, autonomy level and short-lived tokens.
//!
//! * An agent token (`contentera_agt_...`) is checked against the database on
//!   every request, like an API token: revoking it, pausing the agent,
//!   suspending or deleting the owner, or changing the owner's or cap role
//!   all take effect on the next request. Permission edits reach every node
//!   through the existing `NOTIFY ochna_auth` reload.
//! * The resulting [`Accountability`] carries the owner as `user_id` /
//!   `role_id` and the agent in `agent_id`, `on_behalf_of`, `autonomy` and
//!   `agent_cap`; [`crate::PolicySnapshot::resolve`] intersects the two roles.

use chrono::{DateTime, Utc};
use contentera_connect::accounts::{
    AgentChange, AgentRightsRow, AgentWrite, NewAgentRow, NewTokenRow, TokenOf,
};
use uuid::Uuid;

use crate::{
    accountability::{Accountability, AgentCap, AutonomyLevel},
    error::{AuthError, Result},
    models::{
        Agent, AgentStatus, AgentTokenInfo, AgentUpdate, CreatedAgentToken, NewAgent, UserStatus,
    },
    service::AuthService,
    tokens::{agent_token_display_prefix, generate_agent_token, hash_token, is_agent_token},
};

fn stored_agent(written: AgentWrite) -> Result<Agent> {
    match written {
        AgentWrite::Stored(agent) => (*agent).try_into(),
        AgentWrite::Missing => Err(AuthError::NotFound("agent")),
        AgentWrite::NoSuchOwner => Err(AuthError::NotFound("user")),
        AgentWrite::NoSuchRole => Err(AuthError::NotFound("role")),
    }
}

fn validate_agent_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AuthError::invalid("agent name must be 1 to 100 characters"));
    }
    if name.chars().any(char::is_control) {
        return Err(AuthError::invalid("agent name contains control characters"));
    }
    Ok(name.to_string())
}

fn validate_description(d: &str) -> Result<String> {
    let d = d.trim();
    if d.chars().count() > 2000 {
        return Err(AuthError::invalid(
            "agent description must be at most 2000 characters",
        ));
    }
    Ok(d.to_string())
}

fn validate_budgets(runs: Option<i32>, tokens: Option<i64>, calls: Option<i32>) -> Result<()> {
    if runs.is_some_and(|v| v < 0) || tokens.is_some_and(|v| v < 0) || calls.is_some_and(|v| v < 0)
    {
        return Err(AuthError::invalid("budgets must not be negative"));
    }
    Ok(())
}

impl AuthService {
    // ----------------------------------------------------------------- agents

    pub async fn create_agent(&self, new: NewAgent) -> Result<Agent> {
        let name = validate_agent_name(&new.name)?;
        let description = validate_description(&new.description)?;
        validate_budgets(
            new.max_runs_per_day,
            new.max_tokens_per_day,
            new.max_tool_calls_per_day,
        )?;
        let new = NewAgentRow {
            name: &name,
            description: &description,
            owner_user_id: new.owner_user_id,
            autonomy_level: new.autonomy_level.as_str(),
            cap_role_id: new.cap_role_id,
            max_runs_per_day: new.max_runs_per_day,
            max_tokens_per_day: new.max_tokens_per_day,
            max_tool_calls_per_day: new.max_tool_calls_per_day,
        };
        stored_agent(self.db.add_agent(new).await?)
    }

    pub async fn update_agent(&self, id: Uuid, upd: AgentUpdate) -> Result<Agent> {
        let name = upd.name.as_deref().map(validate_agent_name).transpose()?;
        let description = upd
            .description
            .as_deref()
            .map(validate_description)
            .transpose()?;
        validate_budgets(
            upd.max_runs_per_day.flatten(),
            upd.max_tokens_per_day.flatten(),
            upd.max_tool_calls_per_day.flatten(),
        )?;
        let change = AgentChange {
            name: name.as_deref(),
            description: description.as_deref(),
            owner_user_id: upd.owner_user_id,
            status: upd.status.map(AgentStatus::as_str),
            autonomy_level: upd.autonomy_level.map(AutonomyLevel::as_str),
            cap_role_id: upd.cap_role_id,
            max_runs_per_day: upd.max_runs_per_day,
            max_tokens_per_day: upd.max_tokens_per_day,
            max_tool_calls_per_day: upd.max_tool_calls_per_day,
            capability_scope: None,
        };
        stored_agent(self.db.change_agent(id, change).await?)
    }

    /// Set (or clear, `None`) an agent's capability scope (ADR-020).
    pub async fn set_capability_scope(
        &self,
        id: Uuid,
        scope: Option<crate::CapabilityScope>,
    ) -> Result<Agent> {
        if let Some(s) = &scope {
            s.validate()?;
        }
        let scope = scope
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| AuthError::internal(e.to_string()))?;
        let change = AgentChange {
            capability_scope: Some(scope),
            ..Default::default()
        };
        stored_agent(self.db.change_agent(id, change).await?)
    }

    /// Pause an agent: its tokens are refused (403) from the next request on.
    pub async fn pause_agent(&self, id: Uuid) -> Result<Agent> {
        self.set_agent_status(id, AgentStatus::Paused).await
    }

    pub async fn resume_agent(&self, id: Uuid) -> Result<Agent> {
        self.set_agent_status(id, AgentStatus::Active).await
    }

    async fn set_agent_status(&self, id: Uuid, status: AgentStatus) -> Result<Agent> {
        self.update_agent(
            id,
            AgentUpdate {
                status: Some(status),
                ..Default::default()
            },
        )
        .await
    }

    /// Delete an agent and all its tokens.
    pub async fn delete_agent(&self, id: Uuid) -> Result<()> {
        if !self.db.drop_agent(id).await? {
            return Err(AuthError::NotFound("agent"));
        }
        Ok(())
    }

    pub async fn get_agent(&self, id: Uuid) -> Result<Agent> {
        let agent = self.db.agent(id).await?;
        agent.ok_or(AuthError::NotFound("agent"))?.try_into()
    }

    /// All agents, or those of one owner.
    pub async fn list_agents(&self, owner: Option<Uuid>) -> Result<Vec<Agent>> {
        let agents = self.db.agents(owner).await?;
        agents.into_iter().map(Agent::try_from).collect()
    }

    // ---------------------------------------------------------- agent tokens

    /// Create a token for an agent. Without `expires_at` it expires after
    /// [`AuthConfig::agent_token_ttl`](crate::AuthConfig::agent_token_ttl)
    /// (24 hours by default). The plaintext is returned once; only its sha256
    /// is stored.
    pub async fn create_agent_token(
        &self,
        agent_id: Uuid,
        name: &str,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<CreatedAgentToken> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 100 {
            return Err(AuthError::invalid("token name must be 1 to 100 characters"));
        }
        let now = Utc::now();
        if expires_at.is_some_and(|t| t <= now) {
            return Err(AuthError::invalid("expiry must be in the future"));
        }
        let ttl = chrono::Duration::from_std(self.cfg.agent_token_ttl)
            .map_err(|_| AuthError::Config("agent token ttl is too large".into()))?;
        let expires_at = expires_at.unwrap_or(now + ttl);
        let token = generate_agent_token()?;
        let hash = hash_token(token.expose());
        let prefix = agent_token_display_prefix(token.expose());
        let stored = self
            .db
            .add_token(
                TokenOf::Agent,
                NewTokenRow {
                    owner_id: agent_id,
                    name,
                    hash: &hash,
                    prefix: &prefix,
                    expires_at: Some(expires_at),
                },
            )
            .await?;
        Ok(CreatedAgentToken {
            info: stored.ok_or(AuthError::NotFound("agent"))?.into(),
            token,
        })
    }

    /// Revoke one token of an agent (idempotent). Effective on the next request.
    pub async fn revoke_agent_token(&self, agent_id: Uuid, token_id: Uuid) -> Result<()> {
        let revoked = self
            .db
            .revoke_token(TokenOf::Agent, token_id, Some(agent_id));
        if !revoked.await? {
            return Err(AuthError::NotFound("agent token"));
        }
        Ok(())
    }

    pub async fn list_agent_tokens(&self, agent_id: Uuid) -> Result<Vec<AgentTokenInfo>> {
        let tokens = self.db.tokens(TokenOf::Agent, agent_id).await?;
        Ok(tokens.into_iter().map(AgentTokenInfo::from).collect())
    }

    /// Verify an `contentera_agt_...` token against the current database state.
    ///
    /// * unknown or revoked token, or owner not active: `TokenInvalid` (401);
    /// * expired token: `TokenExpired` (401);
    /// * paused agent: `Forbidden` (403).
    pub(crate) async fn verify_agent_token(&self, token: &str) -> Result<Accountability> {
        if !is_agent_token(token) || token.len() > 256 {
            return Err(AuthError::TokenInvalid);
        }
        let hash = hash_token(token);
        let found = self
            .db
            .agent_token(&hash)
            .await?
            .ok_or(AuthError::TokenInvalid)?;
        Self::check_token(&found.token, &hash)?;
        let who = agent_accountability(found.agent, AuthError::TokenInvalid)?;
        self.token_used(TokenOf::Agent, &found.token).await;
        Ok(who)
    }

    /// The accountability an agent acts with right now, without a token: the
    /// same resolution as a verified agent token (owner's role intersected
    /// with the cap role, autonomy level from the account), re-read from the
    /// database. Used where an agent's earlier request is carried out later,
    /// such as applying a change set the agent proposed.
    ///
    /// * unknown agent: `NotFound("agent")`;
    /// * owner not active, or paused agent: `Forbidden`.
    pub async fn agent_accountability(&self, agent_id: Uuid) -> Result<Accountability> {
        let agent = self.db.agent_rights(agent_id).await?;
        agent_accountability(
            agent.ok_or(AuthError::NotFound("agent"))?,
            AuthError::Forbidden,
        )
    }
}

/// An inactive owner gives `owner_inactive`, a paused agent `Forbidden`.
fn agent_accountability(a: AgentRightsRow, owner_inactive: AuthError) -> Result<Accountability> {
    if a.owner_status.parse::<UserStatus>()? != UserStatus::Active {
        return Err(owner_inactive);
    }
    if a.agent_status.parse::<AgentStatus>()? != AgentStatus::Active {
        return Err(AuthError::Forbidden);
    }
    let cap = AgentCap {
        owner_admin: a.owner_admin,
        cap_role_id: a.cap_role_id,
        cap_admin: a.cap_role_id.is_some() && a.cap_admin,
    };
    Ok(Accountability {
        user_id: a.owner_id,
        role_id: a.role_id,
        // Only when both roles are admin roles (never through the owner alone).
        admin: a.owner_admin && cap.cap_admin,
        app_access: (a.owner_admin || a.owner_app)
            && (a.cap_role_id.is_none() || a.cap_admin || a.cap_app),
        ip: None,
        agent_id: Some(a.agent_id),
        on_behalf_of: Some(a.owner_id),
        autonomy: Some(a.autonomy_level.parse()?),
        agent_cap: Some(cap),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_and_budget_rules() {
        assert_eq!(validate_agent_name("  Bot ").unwrap(), "Bot");
        assert!(validate_agent_name(" ").is_err());
        assert!(validate_agent_name(&"x".repeat(101)).is_err());
        assert!(validate_agent_name("a\tb").is_err());
        assert!(validate_description(&"d".repeat(2001)).is_err());
        assert!(validate_budgets(Some(0), Some(0), Some(0)).is_ok());
        assert!(validate_budgets(Some(-1), None, None).is_err());
        assert!(validate_budgets(None, Some(-1), None).is_err());
        assert!(validate_budgets(None, None, Some(-1)).is_err());
    }
}
