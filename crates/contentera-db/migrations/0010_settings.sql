-- Runtime settings of the API layer and auth (ADR-030). The registry of
-- known keys, their types and defaults is in the code (contentera_core::settings);
-- a key without a row has its default.
CREATE TABLE IF NOT EXISTS ochna_settings (
    key        text        PRIMARY KEY CHECK (key ~ '^[a-z]+\.[a-z_]+$'),
    value      jsonb       NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    -- the person or agent owner who set it last (NULL: a change set's author unknown)
    updated_by uuid        NULL
);
