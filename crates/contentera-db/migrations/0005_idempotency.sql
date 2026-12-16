-- Idempotency keys on writes (ADR-021). One row per (caller, method, path,
-- key): the request's fingerprint, the claim of the request executing it and,
-- once it has finished, the response to replay. Rows expire after the
-- retention period (24 h by default) and are deleted by a background task.
--
-- `scope` is SHA-256 of the caller, the method, the path and the key, so the
-- primary key stays small whatever the path length.
--
-- `state`:  in_flight - a request holds the claim (`token`) until `lease_until`;
--           done      - finished, `status`/`headers`/`body` are replayed;
--           lost      - finished with a transient failure after its write may
--                       have taken effect: a retry is told so instead of
--                       re-running it.
-- `effect`: none      - no write of the request has committed;
--           possible  - a write may have committed (written before a write
--                       outside this database, or for routes whose writes
--                       are not recorded in the activity log);
--           committed - set inside the transaction of a write, so it commits
--                       (or rolls back) with it.
--
-- Never edit this file once released, append a new migration.

CREATE TABLE IF NOT EXISTS ochna_idempotency (
    scope       bytea       PRIMARY KEY,
    principal   text        NOT NULL,
    method      text        NOT NULL,
    path        text        NOT NULL,
    key         text        NOT NULL,
    fingerprint bytea       NOT NULL,
    token       uuid        NOT NULL,
    state       text        NOT NULL DEFAULT 'in_flight',
    effect      text        NOT NULL DEFAULT 'none',
    status      smallint,
    headers     jsonb,
    body        bytea,
    created_at  timestamptz NOT NULL DEFAULT now(),
    lease_until timestamptz NOT NULL,
    expires_at  timestamptz NOT NULL,
    CONSTRAINT ochna_idempotency_state_valid CHECK (state IN ('in_flight', 'done', 'lost')),
    CONSTRAINT ochna_idempotency_effect_valid CHECK (effect IN ('none', 'possible', 'committed'))
);

CREATE INDEX IF NOT EXISTS ochna_idempotency_expires ON ochna_idempotency (expires_at);
