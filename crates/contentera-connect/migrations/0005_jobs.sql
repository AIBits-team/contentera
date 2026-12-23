-- Long jobs (ADR-031): an MCP capability of effect `job` (an import, a bulk
-- update) is stored here, executed by a `worker` node and followed with the
-- MCP tasks extension (`tasks/get`) from any node. The row is the truth; NATS
-- JetStream only wakes a worker up. Never edit after release.

CREATE TABLE IF NOT EXISTS ochna_jobs (
    -- the task id: random, unguessable
    id              uuid        PRIMARY KEY,
    capability      text        NOT NULL,
    title           text        NOT NULL DEFAULT '',
    -- the arguments the worker runs the capability with
    input           jsonb       NOT NULL,
    -- who started it: the change set author its writes are proposed as
    author          jsonb       NOT NULL,
    -- the user (or the agent) who may follow it
    owner_id        uuid        NOT NULL,
    status          text        NOT NULL DEFAULT 'working'
        CHECK (status IN ('working', 'completed', 'failed', 'cancelled')),
    status_message  text        NULL,
    -- completed: the tool result (`result`) or the tool error (`error`)
    result          jsonb       NULL,
    error           jsonb       NULL,
    -- failed: why
    failure         text        NULL,
    cancel_requested boolean    NOT NULL DEFAULT false,
    attempts        integer     NOT NULL DEFAULT 0,
    max_attempts    integer     NOT NULL DEFAULT 3 CHECK (max_attempts > 0),
    -- the worker running it and until when its lease holds
    lease_owner     text        NULL,
    lease_until     timestamptz NULL,
    catalogue_version bigint    NOT NULL DEFAULT 0,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    started_at      timestamptz NULL,
    finished_at     timestamptz NULL,
    expires_at      timestamptz NULL
);

-- What workers claim: unfinished jobs, oldest first.
CREATE INDEX IF NOT EXISTS ochna_jobs_open_idx
    ON ochna_jobs (created_at) WHERE status = 'working';
CREATE INDEX IF NOT EXISTS ochna_jobs_expires_idx
    ON ochna_jobs (expires_at) WHERE expires_at IS NOT NULL;
