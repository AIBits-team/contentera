//! Reading the platforms' numbers (ADR-034): which channel is due, who reads
//! it, and what came back.

use contentera_connect_macros::served;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use super::Result;
use crate::{PostgresConnector, session::OpenSession};

/// A channel with numbers to read.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct DueChannel {
    pub id: Uuid,
    pub kind: String,
    /// What its bucket holds now.
    pub tokens: f64,
    /// The channel's own cap of reads per month.
    pub cap: Option<i32>,
    /// The numbers of the account are due too.
    pub account_due: bool,
    /// Reads made this month.
    pub used: i64,
}

/// A delivery whose numbers are due.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct DueReading {
    pub delivery_id: Uuid,
    pub external_id: String,
    pub sent_at: DateTime<Utc>,
    /// Failed reads in a row.
    pub failures: i32,
}

/// One number that a platform reported.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Reading<'a> {
    pub metric: &'a str,
    pub value: i64,
    /// The platform's own name for it.
    pub platform_metric: &'a str,
}

/// What decides whether a delivery may be read again now.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct ReadingState {
    pub channel_id: Uuid,
    pub kind: String,
    pub metrics_status: String,
    pub state: String,
    pub external_id: Option<String>,
    pub unpublished_at: Option<DateTime<Utc>>,
    pub last_at: Option<DateTime<Utc>>,
}

#[served(Database)]
impl PostgresConnector {
    /// Plan the first reading, `first` after sending, of every delivery on a
    /// channel of `kinds` that was sent within `window` and has no plan yet.
    pub async fn plan_readings(
        &self,
        kinds: &[String],
        first: Duration,
        window: Duration,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO ochna_omni_metric_schedule (delivery_id, channel_id, next_at) \
             SELECT d.id, d.channel_id, d.sent_at + make_interval(secs => $2) \
             FROM ochna_omni_deliveries d JOIN ochna_omni_channels c ON c.id = d.channel_id \
             WHERE d.state = 'sent' AND d.external_id IS NOT NULL AND d.unpublished_at IS NULL \
               AND d.sent_at > now() - make_interval(secs => $3) AND c.kind = ANY($1) \
               AND NOT EXISTS (SELECT 1 FROM ochna_omni_metric_schedule s WHERE s.delivery_id = d.id) \
             ON CONFLICT DO NOTHING",
        )
        .bind(kinds)
        .bind(first.as_secs_f64())
        .bind(window.as_secs_f64())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Give a channel back without having read it, and leave it alone for
    /// `wait`.
    pub async fn postpone_readings(
        &self,
        channel: Uuid,
        node: &str,
        wait: Duration,
        error: &str,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_channels SET metrics_backoff_until = now() + make_interval(secs => $3), \
             metrics_error = $4, metrics_locked_by = NULL, metrics_locked_until = NULL \
             WHERE id = $1 AND metrics_locked_by = $2",
        )
        .bind(channel)
        .bind(node)
        .bind(wait.as_secs_f64())
        .bind(error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[served(Session)]
impl OpenSession {
    /// Hold the next channel with numbers to read that nobody reads and that
    /// has nothing to publish. `account_kinds` also report on the account.
    pub async fn due_channel(
        &mut self,
        account_kinds: &[String],
        skip: &[Uuid],
    ) -> Result<Option<DueChannel>> {
        Ok(sqlx::query_as(
            "SELECT c.id, c.kind, \
                    LEAST(c.burst::float8, c.bucket_tokens + GREATEST(0, EXTRACT(EPOCH FROM now() - c.bucket_updated_at)) \
                          * c.rate_per_minute / 60.0) AS tokens, \
                    c.metrics_monthly_reads AS cap, \
                    (c.kind = ANY($1) AND (c.account_metrics_next_at IS NULL OR c.account_metrics_next_at <= now())) AS account_due, \
                    COALESCE((SELECT u.reads::int8 FROM ochna_omni_metric_usage u WHERE u.channel_id = c.id \
                              AND u.month = date_trunc('month', now() AT TIME ZONE 'UTC')::date), 0) AS used \
             FROM ochna_omni_channels c \
             WHERE c.status = 'active' AND c.metrics_status = 'ok' \
               AND (c.backoff_until IS NULL OR c.backoff_until <= now()) \
               AND (c.metrics_backoff_until IS NULL OR c.metrics_backoff_until <= now()) \
               AND (c.metrics_locked_until IS NULL OR c.metrics_locked_until <= now()) \
               AND NOT (c.id = ANY($2)) \
               AND NOT EXISTS (SELECT 1 FROM ochna_omni_deliveries d WHERE d.channel_id = c.id \
                    AND (d.state = 'sending' OR (d.state = 'queued' AND d.next_attempt_at <= now()))) \
               AND ((c.kind = ANY($1) AND (c.account_metrics_next_at IS NULL OR c.account_metrics_next_at <= now())) \
                    OR EXISTS (SELECT 1 FROM ochna_omni_metric_schedule s WHERE s.channel_id = c.id \
                               AND NOT s.done AND s.next_at <= now())) \
             ORDER BY c.id \
             FOR NO KEY UPDATE OF c SKIP LOCKED LIMIT 1",
        )
        .bind(account_kinds)
        .bind(skip)
        .fetch_optional(self.conn())
        .await?)
    }

    /// Stop reading posts that are older than the platform reports on.
    pub async fn end_old_readings(&mut self, channel: Uuid, age: Duration) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_metric_schedule s SET done = true, \
             last_error = 'older than the platform reports metrics for' \
             FROM ochna_omni_deliveries d WHERE d.id = s.delivery_id AND s.channel_id = $1 \
               AND NOT s.done AND d.sent_at < now() - make_interval(secs => $2)",
        )
        .bind(channel)
        .bind(age.as_secs_f64())
        .execute(self.conn())
        .await?;
        Ok(())
    }

    pub async fn due_readings(&mut self, channel: Uuid, limit: i64) -> Result<Vec<DueReading>> {
        Ok(sqlx::query_as(
            "SELECT s.delivery_id, d.external_id, d.sent_at, s.failures \
             FROM ochna_omni_metric_schedule s JOIN ochna_omni_deliveries d ON d.id = s.delivery_id \
             WHERE s.channel_id = $1 AND NOT s.done AND s.next_at <= now() \
               AND d.external_id IS NOT NULL AND d.sent_at IS NOT NULL \
             ORDER BY s.next_at, s.delivery_id \
             FOR UPDATE OF s SKIP LOCKED LIMIT $2",
        )
        .bind(channel)
        .bind(limit)
        .fetch_all(self.conn())
        .await?)
    }

    /// Only `node` reads this channel for the time `lease`.
    pub async fn lease_readings(
        &mut self,
        channel: Uuid,
        node: &str,
        lease: Duration,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_channels SET metrics_locked_by = $2, \
             metrics_locked_until = now() + make_interval(secs => $3) WHERE id = $1",
        )
        .bind(channel)
        .bind(node)
        .bind(lease.as_secs_f64())
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// `false` when `node` does not hold the channel any more; its numbers
    /// must not be recorded then.
    pub async fn release_readings(&mut self, channel: Uuid, node: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE ochna_omni_channels SET metrics_locked_by = NULL, metrics_locked_until = NULL \
             WHERE id = $1 AND metrics_locked_by = $2",
        )
        .bind(channel)
        .bind(node)
        .execute(self.conn())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn count_reads(&mut self, channel: Uuid, reads: i32) -> Result<()> {
        sqlx::query(
            "INSERT INTO ochna_omni_metric_usage (channel_id, month, reads) \
             VALUES ($1, date_trunc('month', now() AT TIME ZONE 'UTC')::date, $2) \
             ON CONFLICT (channel_id, month) DO UPDATE SET reads = ochna_omni_metric_usage.reads + EXCLUDED.reads",
        )
        .bind(channel)
        .bind(reads)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Keep the latest number of a delivery, and its history when it changed.
    pub async fn add_reading(
        &mut self,
        channel: Uuid,
        delivery: Uuid,
        reading: Reading<'_>,
    ) -> Result<()> {
        sqlx::query(
            "WITH prev AS (SELECT value FROM ochna_omni_metric_latest WHERE delivery_id = $1 AND metric = $2), \
             up AS (INSERT INTO ochna_omni_metric_latest (delivery_id, metric, value, platform_metric, captured_at) \
                    VALUES ($1, $2, $3, $4, now()) \
                    ON CONFLICT (delivery_id, metric) DO UPDATE SET value = EXCLUDED.value, \
                    platform_metric = EXCLUDED.platform_metric, captured_at = EXCLUDED.captured_at) \
             INSERT INTO ochna_omni_metric_snapshots (channel_id, delivery_id, metric, value, platform_metric) \
             SELECT $5, $1, $2, $3, $4 WHERE NOT EXISTS (SELECT 1 FROM prev WHERE value = $3)",
        )
        .bind(delivery)
        .bind(reading.metric)
        .bind(reading.value)
        .bind(reading.platform_metric)
        .bind(channel)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Keep a number of the account when it changed.
    pub async fn add_account_reading(&mut self, channel: Uuid, reading: Reading<'_>) -> Result<()> {
        sqlx::query(
            "INSERT INTO ochna_omni_metric_snapshots (channel_id, delivery_id, metric, value, platform_metric) \
             SELECT $1, NULL, $2, $3, $4 WHERE NOT EXISTS ( \
               SELECT 1 FROM (SELECT value FROM ochna_omni_metric_snapshots \
                              WHERE channel_id = $1 AND delivery_id IS NULL AND metric = $2 \
                              ORDER BY captured_at DESC, id DESC LIMIT 1) l WHERE l.value = $3)",
        )
        .bind(channel)
        .bind(reading.metric)
        .bind(reading.value)
        .bind(reading.platform_metric)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// The numbers were read. `next` is when to read them again, `None` ends
    /// it.
    pub async fn set_reading_done(
        &mut self,
        delivery: Uuid,
        step: i16,
        next: Option<DateTime<Utc>>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_metric_schedule SET step = $2, next_at = COALESCE($3, next_at), \
             last_at = now(), failures = 0, last_error = NULL, done = $3 IS NULL WHERE delivery_id = $1",
        )
        .bind(delivery)
        .bind(step)
        .bind(next)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// The platform has no numbers for this delivery: stop asking.
    pub async fn end_reading(&mut self, delivery: Uuid, error: &str) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_metric_schedule SET done = true, last_at = now(), last_error = $2 \
             WHERE delivery_id = $1",
        )
        .bind(delivery)
        .bind(error)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Try a failed reading again after `wait`; `None` ends it.
    pub async fn set_reading_failed(
        &mut self,
        delivery: Uuid,
        failures: i32,
        error: &str,
        wait: Option<Duration>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_metric_schedule SET failures = $2, last_error = $3, \
             next_at = now() + make_interval(secs => COALESCE($4, 0)), done = $4 IS NULL WHERE delivery_id = $1",
        )
        .bind(delivery)
        .bind(failures)
        .bind(error)
        .bind(wait.map(|w| w.as_secs_f64()))
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Read nothing from this channel for the time `wait`.
    pub async fn pause_readings(&mut self, channel: Uuid, wait: Duration) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_channels SET metrics_backoff_until = now() + make_interval(secs => $2) \
             WHERE id = $1",
        )
        .bind(channel)
        .bind(wait.as_secs_f64())
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Read the account again after `wait`. `error` is kept when there is one.
    pub async fn plan_account_reading(
        &mut self,
        channel: Uuid,
        wait: Duration,
        error: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_channels SET account_metrics_next_at = now() + make_interval(secs => $2), \
             metrics_error = COALESCE($3, metrics_error) WHERE id = $1",
        )
        .bind(channel)
        .bind(wait.as_secs_f64())
        .bind(error)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// The platform refuses to give numbers. `false` when that was known.
    pub async fn refuse_readings(&mut self, channel: Uuid, error: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE ochna_omni_channels SET metrics_status = 'unavailable', metrics_error = $2 \
             WHERE id = $1 AND metrics_status = 'ok'",
        )
        .bind(channel)
        .bind(error)
        .execute(self.conn())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// The delivery is held until the session ends.
    pub async fn lock_reading(&mut self, delivery: Uuid) -> Result<Option<ReadingState>> {
        Ok(sqlx::query_as(
            "SELECT d.channel_id, c.kind, c.metrics_status, d.state, d.external_id, d.unpublished_at, s.last_at \
             FROM ochna_omni_deliveries d JOIN ochna_omni_channels c ON c.id = d.channel_id \
             LEFT JOIN ochna_omni_metric_schedule s ON s.delivery_id = d.id \
             WHERE d.id = $1 FOR UPDATE OF d",
        )
        .bind(delivery)
        .fetch_optional(self.conn())
        .await?)
    }

    /// Read a delivery's numbers at the next pass.
    pub async fn read_soon(&mut self, delivery: Uuid, channel: Uuid) -> Result<()> {
        sqlx::query(
            "INSERT INTO ochna_omni_metric_schedule (delivery_id, channel_id, next_at) VALUES ($1, $2, now()) \
             ON CONFLICT (delivery_id) DO UPDATE SET next_at = now(), done = false, failures = 0",
        )
        .bind(delivery)
        .bind(channel)
        .execute(self.conn())
        .await?;
        Ok(())
    }
}
