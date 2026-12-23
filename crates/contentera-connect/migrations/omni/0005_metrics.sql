-- Omni analytics (ADR-034): platform metrics per delivery and per channel.
ALTER TABLE ochna_omni_channels
    ADD COLUMN metrics_status text NOT NULL DEFAULT 'ok'
        CHECK (metrics_status IN ('ok', 'unavailable')),
    ADD COLUMN metrics_error text,
    ADD COLUMN metrics_backoff_until timestamptz,
    ADD COLUMN metrics_locked_by text,
    ADD COLUMN metrics_locked_until timestamptz,
    ADD COLUMN account_metrics_next_at timestamptz,
    ADD COLUMN metrics_monthly_reads integer
        CHECK (metrics_monthly_reads IS NULL OR metrics_monthly_reads >= 0);

-- When each sent delivery is read next. One row per delivery of a kind that
-- reads post metrics; `done` after the last step of the schedule.
CREATE TABLE ochna_omni_metric_schedule (
    delivery_id uuid PRIMARY KEY REFERENCES ochna_omni_deliveries(id) ON DELETE CASCADE,
    channel_id  uuid NOT NULL REFERENCES ochna_omni_channels(id) ON DELETE CASCADE,
    step        smallint NOT NULL DEFAULT 0,
    next_at     timestamptz NOT NULL,
    last_at     timestamptz,
    failures    integer NOT NULL DEFAULT 0,
    last_error  text,
    done        boolean NOT NULL DEFAULT false
);
CREATE INDEX ochna_omni_metric_schedule_due
    ON ochna_omni_metric_schedule (channel_id, next_at) WHERE NOT done;

-- Every change of a value (a read that finds the same value adds no row).
-- delivery_id NULL = an account metric of the channel.
CREATE TABLE ochna_omni_metric_snapshots (
    id              bigserial PRIMARY KEY,
    channel_id      uuid NOT NULL REFERENCES ochna_omni_channels(id) ON DELETE CASCADE,
    delivery_id     uuid REFERENCES ochna_omni_deliveries(id) ON DELETE CASCADE,
    captured_at     timestamptz NOT NULL DEFAULT now(),
    metric          text NOT NULL,
    value           bigint NOT NULL CHECK (value >= 0),
    platform_metric text NOT NULL
);
CREATE INDEX ochna_omni_metric_snapshots_delivery
    ON ochna_omni_metric_snapshots (delivery_id, metric, captured_at) WHERE delivery_id IS NOT NULL;
CREATE INDEX ochna_omni_metric_snapshots_account
    ON ochna_omni_metric_snapshots (channel_id, metric, captured_at) WHERE delivery_id IS NULL;

-- The latest value per delivery and metric: what lists and summaries read.
CREATE TABLE ochna_omni_metric_latest (
    delivery_id     uuid NOT NULL REFERENCES ochna_omni_deliveries(id) ON DELETE CASCADE,
    metric          text NOT NULL,
    value           bigint NOT NULL CHECK (value >= 0),
    platform_metric text NOT NULL,
    captured_at     timestamptz NOT NULL,
    PRIMARY KEY (delivery_id, metric)
);

-- Reads per channel and calendar month (UTC), for platforms that charge per read.
CREATE TABLE ochna_omni_metric_usage (
    channel_id uuid NOT NULL REFERENCES ochna_omni_channels(id) ON DELETE CASCADE,
    month      date NOT NULL,
    reads      integer NOT NULL DEFAULT 0 CHECK (reads >= 0),
    PRIMARY KEY (channel_id, month)
);
