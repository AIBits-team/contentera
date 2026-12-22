-- GraphQL persisted queries (ADR-030): documents stored by an administrator
-- and run by their sha256 hash or name. With graphql.persisted_queries_only
-- they are the only queries callers who are not administrators may run.
CREATE TABLE IF NOT EXISTS ochna_graphql_persisted_queries (
    id          uuid        PRIMARY KEY,
    name        text        NOT NULL UNIQUE CHECK (name ~ '^[A-Za-z][A-Za-z0-9_-]{0,99}$'),
    -- lower-case hex sha256 of the query text, as clients send it
    sha256      text        NOT NULL UNIQUE CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    query       text        NOT NULL,
    description text        NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    created_by  uuid        NULL
);
