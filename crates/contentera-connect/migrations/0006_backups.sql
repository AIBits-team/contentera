-- Backup plans (DC13). The storage is the truth about which backups there
-- are; `ochna_backups` is a copy of what their manifests say, so that a list
-- does not have to read them all. Never edit after release.

-- The one plan. Times are in UTC.
CREATE TABLE IF NOT EXISTS ochna_backup_plan (
    one          boolean     PRIMARY KEY DEFAULT true CHECK (one),
    every        text        NOT NULL DEFAULT 'day'
        CHECK (every IN ('hour', 'day', 'week', 'never')),
    hour         smallint    NOT NULL DEFAULT 2 CHECK (hour BETWEEN 0 AND 23),
    -- 1 is Monday
    weekday      smallint    NOT NULL DEFAULT 1 CHECK (weekday BETWEEN 1 AND 7),
    keep_days    integer     NOT NULL DEFAULT 14 CHECK (keep_days BETWEEN 1 AND 3650),
    -- the last backup of a month is kept this many months; 0: not at all
    keep_months  integer     NOT NULL DEFAULT 12 CHECK (keep_months BETWEEN 0 AND 120),
    -- restore a backup into a temporary database once a week
    check_weekly boolean     NOT NULL DEFAULT true,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    updated_by   uuid        NULL
);
INSERT INTO ochna_backup_plan DEFAULT VALUES ON CONFLICT DO NOTHING;

CREATE TABLE IF NOT EXISTS ochna_backups (
    name        text        PRIMARY KEY,
    taken_at    timestamptz NOT NULL,
    finished_at timestamptz NOT NULL,
    version     text        NOT NULL,
    bytes       bigint      NOT NULL,
    parts       jsonb       NOT NULL,
    -- the last test restore, and why it failed
    checked_at  timestamptz NULL,
    check_error text        NULL
);
CREATE INDEX IF NOT EXISTS ochna_backups_taken_idx ON ochna_backups (taken_at DESC);

-- What was asked for or was due, and how it went.
CREATE TABLE IF NOT EXISTS ochna_backup_runs (
    id          uuid        PRIMARY KEY,
    kind        text        NOT NULL CHECK (kind IN ('backup', 'check', 'restore', 'delete')),
    state       text        NOT NULL DEFAULT 'waiting'
        CHECK (state IN ('waiting', 'running', 'done', 'failed')),
    -- the backup it is about; a new one gets its name when it is done
    backup      text        NULL,
    -- NULL: the plan
    asked_by    uuid        NULL,
    asked_at    timestamptz NOT NULL DEFAULT now(),
    started_at  timestamptz NULL,
    finished_at timestamptz NULL,
    error       text        NULL,
    -- the databases a restore made
    result      jsonb       NULL
);
-- One thing of a kind waits at a time for each backup.
CREATE UNIQUE INDEX IF NOT EXISTS ochna_backup_runs_waiting_idx
    ON ochna_backup_runs (kind, COALESCE(backup, '')) WHERE state = 'waiting';
CREATE INDEX IF NOT EXISTS ochna_backup_runs_asked_idx ON ochna_backup_runs (asked_at DESC);
