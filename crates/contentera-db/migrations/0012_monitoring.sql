-- Built-in monitoring (ADR-033): what each node measured, its log lines, and
-- the alert rules. Nothing here holds content, credentials or client
-- addresses. Never edit after release.

-- One row per node and sampling interval. `metrics` holds only the numbers
-- that are not zero: counters as the increase since the previous sample,
-- gauges (keys starting with `g_`) as they were at `at`.
CREATE TABLE IF NOT EXISTS ochna_monitor_samples (
    at        timestamptz NOT NULL,
    node_id   text        NOT NULL,
    role      text        NOT NULL,
    -- seconds the counters cover
    secs      real        NOT NULL,
    metrics   jsonb       NOT NULL DEFAULT '{}'::jsonb,
    -- what the node said about itself and its dependencies
    status    jsonb       NOT NULL DEFAULT '{}'::jsonb,
    -- several samples merged into one, once they are two days old
    compacted boolean     NOT NULL DEFAULT false,
    PRIMARY KEY (at, node_id)
);

CREATE TABLE IF NOT EXISTS ochna_monitor_logs (
    id       bigserial   PRIMARY KEY,
    at       timestamptz NOT NULL,
    node_id  text        NOT NULL,
    role     text        NOT NULL,
    level    text        NOT NULL CHECK (level IN ('error', 'warn', 'info')),
    target   text        NOT NULL,
    message  text        NOT NULL,
    trace_id text        NULL,
    fields   jsonb       NOT NULL DEFAULT '{}'::jsonb
);
CREATE INDEX IF NOT EXISTS ochna_monitor_logs_at_idx
    ON ochna_monitor_logs (at DESC, id DESC);
CREATE INDEX IF NOT EXISTS ochna_monitor_logs_trace_idx
    ON ochna_monitor_logs (trace_id) WHERE trace_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS ochna_monitor_alerts (
    id             uuid             PRIMARY KEY,
    metric         text             NOT NULL,
    op             text             NOT NULL CHECK (op IN ('above', 'below')),
    threshold      double precision NOT NULL,
    window_minutes integer          NOT NULL CHECK (window_minutes IN (5, 15, 60)),
    enabled        boolean          NOT NULL DEFAULT true,
    -- set while the rule fires
    firing_since   timestamptz      NULL,
    last_value     double precision NULL,
    checked_at     timestamptz      NULL,
    created_at     timestamptz      NOT NULL DEFAULT now(),
    created_by     uuid             NULL
);

-- Every time a rule fired.
CREATE TABLE IF NOT EXISTS ochna_monitor_alert_events (
    id          bigserial        PRIMARY KEY,
    alert_id    uuid             NOT NULL REFERENCES ochna_monitor_alerts (id) ON DELETE CASCADE,
    opened_at   timestamptz      NOT NULL DEFAULT now(),
    resolved_at timestamptz      NULL,
    value       double precision NOT NULL
);
CREATE INDEX IF NOT EXISTS ochna_monitor_alert_events_idx
    ON ochna_monitor_alert_events (opened_at DESC);
-- A rule has at most one open event.
CREATE UNIQUE INDEX IF NOT EXISTS ochna_monitor_alert_events_open_idx
    ON ochna_monitor_alert_events (alert_id) WHERE resolved_at IS NULL;

-- Two rules to start with; administrators change or delete them.
INSERT INTO ochna_monitor_alerts (id, metric, op, threshold, window_minutes) VALUES
    ('00000000-0000-4000-8000-000000000001', 'error_rate', 'above', 5, 5),
    ('00000000-0000-4000-8000-000000000002', 'latency_p95', 'above', 1000, 15)
ON CONFLICT DO NOTHING;
