-- Enforced max_tokens_per_day (ADR-015 amendment): the agent's runtime reports
-- the model tokens it spent (`POST /agents/me/usage`); once today's total
-- reaches the limit, proposals and MCP tool calls are refused.
ALTER TABLE ochna_agent_usage ADD COLUMN IF NOT EXISTS tokens bigint NOT NULL DEFAULT 0;
ALTER TABLE ochna_agent_usage ADD COLUMN IF NOT EXISTS tokens_denied integer NOT NULL DEFAULT 0;
