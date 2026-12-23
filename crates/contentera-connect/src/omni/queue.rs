//! What a worker does with a delivery: take it, and record how it went. Every
//! copy of the server works on the same queue.
//!
//! A worker holds a delivery for a limited time ([`Lease`]). One whose time is
//! over cannot change it any more.

use contentera_connect_macros::served;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use super::Result;
use crate::{PostgresConnector, session::OpenSession};

/// A delivery whose worker did not report a result.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct LostDelivery {
    pub id: Uuid,
    pub post_id: Uuid,
    pub channel_id: Uuid,
    pub attempt: i32,
    /// `queued` again, or `failed` when it was the last attempt.
    pub state: String,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct DueDelivery {
    pub id: Uuid,
    pub post_id: Uuid,
    pub channel_id: Uuid,
    /// Its time is too long ago.
    pub expired: bool,
}

/// How much a channel may send right now.
#[derive(Debug, Clone, Copy, FromRow, serde::Serialize, serde::Deserialize)]
pub struct Bucket {
    pub tokens: f64,
    pub rate_per_minute: i32,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct StartedDelivery {
    pub attempt: i32,
    pub idempotency_key: String,
    /// An earlier attempt may have reached the platform.
    pub ambiguous: bool,
    pub first_ambiguous_at: Option<DateTime<Utc>>,
    pub started_at: DateTime<Utc>,
}

/// One attempt of one worker.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Lease<'a> {
    pub delivery: Uuid,
    pub attempt: i32,
    pub node: &'a str,
}

/// How an attempt ended.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct AttemptEnd<'a> {
    pub outcome: &'a str,
    pub http_status: Option<u16>,
    #[serde(borrow)]
    pub error_class: Option<&'a str>,
    #[serde(borrow)]
    pub message: Option<&'a str>,
}

/// A failed attempt that counts.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct CountedFailure<'a> {
    /// No attempt is left.
    pub last: bool,
    /// Before the next attempt.
    pub wait: Duration,
    /// The platform may have accepted the post in the attempt that began then.
    pub unknown_since: Option<DateTime<Utc>>,
    pub class: &'a str,
    pub message: &'a str,
}

/// What a delivery sends.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct DeliveryContent {
    pub title: Option<String>,
    pub body: String,
    /// The tracked link when there is one.
    pub link: Option<String>,
    pub media: Value,
}

#[served(Database)]
impl PostgresConnector {
    #[reads]
    pub async fn delivery_content(
        &self,
        post: Uuid,
        delivery: Uuid,
    ) -> Result<Option<DeliveryContent>> {
        Ok(sqlx::query_as(
            "SELECT p.title, p.body, COALESCE(l.public_url, p.link) AS link, p.media \
             FROM ochna_omni_posts p LEFT JOIN ochna_omni_links l ON l.delivery_id = $2 \
             WHERE p.id = $1",
        )
        .bind(post)
        .bind(delivery)
        .fetch_optional(&self.pool)
        .await?)
    }
}

#[served(Session)]
impl OpenSession {
    /// Take back the deliveries whose lease ran out.
    pub async fn recover_deliveries(&mut self) -> Result<Vec<LostDelivery>> {
        let lost: Vec<LostDelivery> = sqlx::query_as(
            "UPDATE ochna_omni_deliveries d SET \
               failures = failures + 1, \
               state = CASE WHEN failures + 1 >= max_attempts THEN 'failed' ELSE 'queued' END, \
               ambiguous = true, \
               first_ambiguous_at = COALESCE(first_ambiguous_at, \
                   (SELECT a.started_at FROM ochna_omni_attempts a \
                     WHERE a.delivery_id = d.id AND a.attempt = d.attempt ORDER BY a.id DESC LIMIT 1), now()), \
               next_attempt_at = now(), locked_by = NULL, locked_until = NULL, \
               last_error_class = 'lease_expired', \
               last_error = 'a worker took this delivery and did not report a result (crash or timeout); the post may have been published', \
               last_error_at = now(), updated_at = now() \
             WHERE state = 'sending' AND locked_until < now() \
             RETURNING id, post_id, channel_id, attempt, state",
        )
        .fetch_all(self.conn())
        .await?;
        for d in &lost {
            let end = AttemptEnd {
                outcome: "unknown_outcome",
                http_status: None,
                error_class: Some("lease_expired"),
                message: Some("no result was recorded"),
            };
            self.end_attempt(d.id, d.attempt, end).await?;
        }
        Ok(lost)
    }

    /// The next delivery that is due and that no other worker looks at, on a
    /// channel that may send and is not one of `skip`.
    pub async fn due_delivery(&mut self, skip: &[Uuid]) -> Result<Option<DueDelivery>> {
        Ok(sqlx::query_as(
            "SELECT d.id, d.post_id, d.channel_id, d.deadline < now() AS expired \
             FROM ochna_omni_deliveries d JOIN ochna_omni_channels c ON c.id = d.channel_id \
             WHERE d.state = 'queued' AND d.next_attempt_at <= now() AND c.status = 'active' \
               AND (c.backoff_until IS NULL OR c.backoff_until <= now()) \
               AND NOT (d.channel_id = ANY($1)) \
             ORDER BY d.next_attempt_at, d.created_at \
             FOR UPDATE OF d SKIP LOCKED LIMIT 1",
        )
        .bind(skip)
        .fetch_optional(self.conn())
        .await?)
    }

    /// Give up a delivery that waited too long.
    pub async fn expire_delivery(&mut self, id: Uuid) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_deliveries SET state = 'failed', last_error_class = 'expired', \
             last_error = 'the scheduled time is too long ago; the post was not published', \
             last_error_at = now(), updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Hold the channel's bucket, which every copy shares. `None` when
    /// another worker holds it. It never waits, because two workers that lock
    /// channels in different orders could wait for each other.
    pub async fn lock_bucket(&mut self, channel: Uuid) -> Result<Option<Bucket>> {
        Ok(sqlx::query_as(
            "SELECT LEAST(burst::float8, bucket_tokens + GREATEST(0, EXTRACT(EPOCH FROM now() - bucket_updated_at)) \
                    * rate_per_minute / 60.0) AS tokens, rate_per_minute \
             FROM ochna_omni_channels WHERE id = $1 FOR NO KEY UPDATE SKIP LOCKED",
        )
        .bind(channel)
        .fetch_optional(self.conn())
        .await?)
    }

    pub async fn set_bucket(&mut self, channel: Uuid, tokens: f64) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_channels SET bucket_tokens = $2, bucket_updated_at = now() WHERE id = $1",
        )
        .bind(channel)
        .bind(tokens)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Whether any worker is calling the platform for this channel.
    pub async fn is_channel_sending(&mut self, channel: Uuid) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM ochna_omni_deliveries WHERE channel_id = $1 AND state = 'sending')",
        )
        .bind(channel)
        .fetch_one(self.conn())
        .await?)
    }

    pub async fn postpone_delivery(&mut self, id: Uuid, wait: Duration) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_deliveries SET next_attempt_at = now() + make_interval(secs => $2), \
             updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(wait.as_secs_f64())
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Give a delivery to `node` for one attempt, which has to end within
    /// `lease`.
    pub async fn start_delivery(
        &mut self,
        id: Uuid,
        node: &str,
        lease: Duration,
    ) -> Result<StartedDelivery> {
        let started: StartedDelivery = sqlx::query_as(
            "UPDATE ochna_omni_deliveries SET state = 'sending', attempt = attempt + 1, locked_by = $2, \
             locked_until = now() + make_interval(secs => $3), updated_at = now() \
             WHERE id = $1 \
             RETURNING attempt, idempotency_key, ambiguous, first_ambiguous_at, now() AS started_at",
        )
        .bind(id)
        .bind(node)
        .bind(lease.as_secs_f64())
        .fetch_one(self.conn())
        .await?;
        sqlx::query(
            "INSERT INTO ochna_omni_attempts (delivery_id, attempt, node, outcome) VALUES ($1, $2, $3, 'started')",
        )
        .bind(id)
        .bind(started.attempt)
        .bind(node)
        .execute(self.conn())
        .await?;
        Ok(started)
    }

    pub async fn end_attempt(
        &mut self,
        delivery: Uuid,
        attempt: i32,
        end: AttemptEnd<'_>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_attempts SET finished_at = now(), outcome = $3, http_status = $4, \
             error_class = $5, message = $6 WHERE delivery_id = $1 AND attempt = $2 AND outcome = 'started'",
        )
        .bind(delivery)
        .bind(attempt)
        .bind(end.outcome)
        .bind(end.http_status.map(i32::from))
        .bind(end.error_class)
        .bind(end.message)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// The platform has the post. It counts whoever holds the delivery now.
    /// `false` when another attempt was recorded as sent before.
    pub async fn set_delivery_sent(
        &mut self,
        id: Uuid,
        external_id: &str,
        url: Option<&str>,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE ochna_omni_deliveries SET state = 'sent', external_id = $2, external_url = $3, sent_at = now(), \
             locked_by = NULL, locked_until = NULL, ambiguous = false, last_error_class = NULL, last_error = NULL, \
             updated_at = now() WHERE id = $1 AND state <> 'sent'",
        )
        .bind(id)
        .bind(external_id)
        .bind(url)
        .execute(self.conn())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Queue a delivery again without counting the attempt as a failure.
    /// `false` when the lease is over.
    pub async fn release_delivery(
        &mut self,
        lease: Lease<'_>,
        wait: Duration,
        class: &str,
        message: &str,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE ochna_omni_deliveries SET state = 'queued', next_attempt_at = now() + make_interval(secs => $4), \
             locked_by = NULL, locked_until = NULL, last_error_class = $5, last_error = $6, \
             last_error_at = now(), updated_at = now() \
             WHERE id = $1 AND state = 'sending' AND attempt = $2 AND locked_by = $3",
        )
        .bind(lease.delivery)
        .bind(lease.attempt)
        .bind(lease.node)
        .bind(wait.as_secs_f64())
        .bind(class)
        .bind(message)
        .execute(self.conn())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Give up a delivery. `false` when the lease is over.
    pub async fn fail_delivery(
        &mut self,
        lease: Lease<'_>,
        class: &str,
        message: &str,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE ochna_omni_deliveries SET state = 'failed', locked_by = NULL, locked_until = NULL, \
             last_error_class = $4, last_error = $5, last_error_at = now(), updated_at = now() \
             WHERE id = $1 AND state = 'sending' AND attempt = $2 AND locked_by = $3",
        )
        .bind(lease.delivery)
        .bind(lease.attempt)
        .bind(lease.node)
        .bind(class)
        .bind(message)
        .execute(self.conn())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// How often a delivery failed so far, and how often it may. It is held
    /// until the session ends. `None` when the lease is over.
    pub async fn lock_failures(&mut self, lease: Lease<'_>) -> Result<Option<(i32, i32)>> {
        Ok(sqlx::query_as(
            "SELECT failures, max_attempts FROM ochna_omni_deliveries \
             WHERE id = $1 AND state = 'sending' AND attempt = $2 AND locked_by = $3 FOR UPDATE",
        )
        .bind(lease.delivery)
        .bind(lease.attempt)
        .bind(lease.node)
        .fetch_optional(self.conn())
        .await?)
    }

    /// Count a failure of a delivery held with
    /// [`lock_failures`](Self::lock_failures).
    pub async fn count_delivery_failure(
        &mut self,
        id: Uuid,
        failure: CountedFailure<'_>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_deliveries SET failures = failures + 1, \
             state = CASE WHEN $2 THEN 'failed' ELSE 'queued' END, \
             next_attempt_at = now() + make_interval(secs => $3), locked_by = NULL, locked_until = NULL, \
             first_ambiguous_at = CASE WHEN ambiguous THEN first_ambiguous_at ELSE COALESCE($4, first_ambiguous_at) END, \
             ambiguous = ambiguous OR $4 IS NOT NULL, \
             last_error_class = $5, last_error = $6, last_error_at = now(), updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(failure.last)
        .bind(failure.wait.as_secs_f64())
        .bind(failure.unknown_since)
        .bind(failure.class)
        .bind(failure.message)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// A call to the platform worked: forget earlier failures.
    pub async fn set_channel_working(&mut self, id: Uuid) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_channels SET consecutive_failures = 0, backoff_until = NULL, last_ok_at = now(), \
             last_error = NULL WHERE id = $1",
        )
        .bind(id)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Send nothing on this channel for at least `wait`.
    pub async fn pause_channel(&mut self, id: Uuid, wait: Duration) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_channels SET backoff_until = GREATEST(COALESCE(backoff_until, now()), \
             now() + make_interval(secs => $2)) WHERE id = $1",
        )
        .bind(id)
        .bind(wait.as_secs_f64())
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Keep what went wrong. `refused`: the platform does not accept the
    /// credentials, so nothing is sent until they are replaced.
    pub async fn set_channel_error(&mut self, id: Uuid, error: &str, refused: bool) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_channels SET \
             status = CASE WHEN $3 AND status = 'active' THEN 'credentials_invalid' ELSE status END, \
             last_error = $2, last_error_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(error)
        .bind(refused)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Returns how many calls failed in a row.
    pub async fn count_channel_failure(&mut self, id: Uuid) -> Result<i32> {
        Ok(sqlx::query_scalar(
            "UPDATE ochna_omni_channels SET consecutive_failures = consecutive_failures + 1 \
             WHERE id = $1 RETURNING consecutive_failures",
        )
        .bind(id)
        .fetch_one(self.conn())
        .await?)
    }
}
