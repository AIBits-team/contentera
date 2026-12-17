-- Capability scopes (ADR-020): allow and deny patterns over capability names
-- that narrow what an agent may try through the capability framework, on top
-- of its role. NULL = no scope (everything the role allows).

ALTER TABLE ochna_agents ADD COLUMN IF NOT EXISTS capability_scope jsonb NULL;
