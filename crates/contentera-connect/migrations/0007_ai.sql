-- Connections to AI providers, their models and what was spent. A key is
-- never stored here in the clear: `secret` is sealed, or names an entry of
-- the Secret Manager. Never edit after release.

CREATE TABLE IF NOT EXISTS ochna_ai_connections (
    id            uuid        PRIMARY KEY,
    provider      text        NOT NULL,
    name          text        NOT NULL,
    address       text        NOT NULL,
    -- the format it speaks
    protocol      text        NOT NULL,
    secret        text        NULL,
    -- the last characters of the key, to recognize it
    key_hint      text        NULL,
    access        text        NOT NULL DEFAULT 'everyone'
        CHECK (access IN ('everyone', 'roles', 'owner')),
    roles         uuid[]      NOT NULL DEFAULT '{}',
    -- in billionths of a US dollar; NULL: no limit
    monthly_limit bigint      NULL CHECK (monthly_limit > 0),
    -- why it does not work
    trouble       text        NULL,
    checked_at    timestamptz NOT NULL DEFAULT now(),
    created_by    uuid        NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    key_set_at    timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS ochna_ai_models (
    connection        uuid    NOT NULL REFERENCES ochna_ai_connections ON DELETE CASCADE,
    model             text    NOT NULL,
    name              text    NOT NULL,
    enabled           boolean NOT NULL DEFAULT false,
    is_default        boolean NOT NULL DEFAULT false,
    tools             boolean NOT NULL DEFAULT true,
    context_tokens    bigint  NULL,
    max_output_tokens bigint  NULL,
    -- US dollars for a million tokens; NULL: not known
    price             jsonb   NULL,
    PRIMARY KEY (connection, model)
);
-- One model answers when nobody chose one.
CREATE UNIQUE INDEX IF NOT EXISTS ochna_ai_models_default_idx
    ON ochna_ai_models (is_default) WHERE is_default;

CREATE TABLE IF NOT EXISTS ochna_ai_usage (
    connection    uuid   NOT NULL REFERENCES ochna_ai_connections ON DELETE CASCADE,
    -- the first day of the month, in UTC
    month         date   NOT NULL,
    model         text   NOT NULL,
    requests      bigint NOT NULL DEFAULT 0,
    input_tokens  bigint NOT NULL DEFAULT 0,
    cached_tokens bigint NOT NULL DEFAULT 0,
    output_tokens bigint NOT NULL DEFAULT 0,
    -- in billionths of a US dollar, at the price of the day
    cost          bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (connection, month, model)
);
