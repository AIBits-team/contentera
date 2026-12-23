//! The metrics collector (ADR-034): reads the platforms' numbers for sent
//! deliveries on a decaying schedule, and account numbers once a day.
//!
//! * Each sent delivery of a kind that reads post metrics gets a schedule row
//!   ([`crate::metrics::SCHEDULE`]: 1 h, 6 h, 1 d, 3 d, 7 d and 30 d after
//!   `sent_at`), then collection stops.
//! * A channel is read by one node at a time (a lease on the channel row,
//!   `metrics_locked_by` / `metrics_locked_until`), one batch per claim.
//! * Publishing goes first: a channel with a delivery due or being sent is
//!   not read, and a read takes a token from the channel's shared bucket.
//! * A missing permission makes the channel `metrics_unavailable` (re-keying
//!   it clears that); a rate limit pauses reads only; other errors back off
//!   the batch and give up after [`MAX_FAILURES`].
//! * Platforms that charge per read stop at a monthly cap of reads.

use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{
    Omni, Result,
    adapters::Adapters,
    channel::{ChannelError, ErrorClass, Kind},
    http::truncate,
    metrics::{MetricValue, PostMetrics, SCHEDULE, next_step},
    service::actions,
};

/// Failed reads of one delivery before its collection stops.
pub(crate) const MAX_FAILURES: i32 = 5;
/// Channels read per pass of one node.
const CHANNELS_PER_PASS: usize = 16;
/// Wait after a rate limit without a hint.
const RATE_LIMIT_WAIT: Duration = Duration::from_secs(15 * 60);
/// Account metrics are read this often.
const ACCOUNT_INTERVAL: Duration = Duration::from_secs(24 * 3600);

fn secs(d: Duration) -> f64 {
    d.as_secs_f64()
}

/// The kinds that read post metrics and those that read account metrics.
pub(crate) fn metric_kinds() -> (Vec<String>, Vec<String>) {
    let of = |post: bool| {
        Kind::ALL
            .into_iter()
            .filter(|k| {
                let s = Adapters::metrics_support(*k);
                if post {
                    !s.post.is_empty()
                } else {
                    !s.account.is_empty()
                }
            })
            .map(|k| k.as_str().to_string())
            .collect::<Vec<_>>()
    };
    (of(true), of(false))
}

struct Due {
    delivery_id: Uuid,
    external_id: String,
    sent_at: DateTime<Utc>,
    failures: i32,
}

struct Batch {
    channel_id: Uuid,
    due: Vec<Due>,
    account: bool,
}

impl Omni {
    /// One collection pass. Returns the number of reads attempted (posts plus
    /// account reads). Safe to run on many nodes.
    pub async fn collect_metrics(&self, node: &str) -> Result<usize> {
        if !self.cfg.metrics {
            return Ok(0);
        }
        let (post_kinds, account_kinds) = metric_kinds();
        if post_kinds.is_empty() && account_kinds.is_empty() {
            return Ok(0);
        }
        self.seed_metric_schedule(&post_kinds).await?;
        let mut seen: Vec<Uuid> = Vec::new();
        let mut reads = 0;
        for _ in 0..CHANNELS_PER_PASS {
            let Some(batch) = self.claim_metrics(node, &account_kinds, &mut seen).await? else {
                break;
            };
            reads += batch.due.len() + usize::from(batch.account);
            self.run_metrics(node, batch).await?;
        }
        Ok(reads)
    }

    /// Give every recently sent delivery of a reading kind its schedule row.
    async fn seed_metric_schedule(&self, post_kinds: &[String]) -> Result<()> {
        if post_kinds.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO ochna_omni_metric_schedule (delivery_id, channel_id, next_at) \
             SELECT d.id, d.channel_id, d.sent_at + make_interval(secs => $2) \
             FROM ochna_omni_deliveries d JOIN ochna_omni_channels c ON c.id = d.channel_id \
             WHERE d.state = 'sent' AND d.external_id IS NOT NULL AND d.unpublished_at IS NULL \
               AND d.sent_at > now() - make_interval(secs => $3) AND c.kind = ANY($1) \
               AND NOT EXISTS (SELECT 1 FROM ochna_omni_metric_schedule s WHERE s.delivery_id = d.id) \
             ON CONFLICT DO NOTHING",
        )
        .bind(post_kinds)
        .bind(secs(SCHEDULE[0]))
        .bind(secs(SCHEDULE[SCHEDULE.len() - 1]))
        .execute(self.db.pool())
        .await?;
        Ok(())
    }

    /// Lease one channel with something due, take a token and pick its batch.
    async fn claim_metrics(
        &self,
        node: &str,
        account_kinds: &[String],
        seen: &mut Vec<Uuid>,
    ) -> Result<Option<Batch>> {
        loop {
            let mut tx = self.db.pool().begin().await?;
            #[allow(clippy::type_complexity)]
            let cand: Option<(Uuid, String, f64, Option<i32>, bool, i64)> = sqlx::query_as(
                "SELECT c.id, c.kind, \
                        LEAST(c.burst::float8, c.bucket_tokens + GREATEST(0, EXTRACT(EPOCH FROM now() - c.bucket_updated_at)) \
                              * c.rate_per_minute / 60.0), \
                        c.metrics_monthly_reads, \
                        (c.kind = ANY($1) AND (c.account_metrics_next_at IS NULL OR c.account_metrics_next_at <= now())), \
                        COALESCE((SELECT u.reads::int8 FROM ochna_omni_metric_usage u WHERE u.channel_id = c.id \
                                  AND u.month = date_trunc('month', now() AT TIME ZONE 'UTC')::date), 0) \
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
            .bind(&*seen)
            .fetch_optional(&mut *tx)
            .await?;
            let Some((channel_id, kind, tokens, cap, account_due, used)) = cand else {
                tx.commit().await?;
                return Ok(None);
            };
            seen.push(channel_id);
            let Some(kind) = Kind::parse(&kind) else {
                tx.commit().await?;
                continue;
            };
            let support = Adapters::metrics_support(kind);
            if tokens < 1.0 {
                // Publishing needs the token more; try in a later pass.
                tx.commit().await?;
                continue;
            }
            let cap = cap
                .map(|n| n.max(0) as i64)
                .or(support.default_monthly_reads.map(i64::from));
            let mut left = cap.map(|c| (c - used).max(0));
            if left == Some(0) {
                tx.commit().await?;
                continue;
            }
            // Posts past the platform's age limit cannot be read: stop them.
            if let Some(age) = support.max_post_age {
                sqlx::query(
                    "UPDATE ochna_omni_metric_schedule s SET done = true, \
                     last_error = 'older than the platform reports metrics for' \
                     FROM ochna_omni_deliveries d WHERE d.id = s.delivery_id AND s.channel_id = $1 \
                       AND NOT s.done AND d.sent_at < now() - make_interval(secs => $2)",
                )
                .bind(channel_id)
                .bind(secs(age))
                .execute(&mut *tx)
                .await?;
            }
            let mut limit = support.batch.max(1) as i64;
            if let Some(l) = left {
                limit = limit.min(l);
            }
            let due: Vec<(Uuid, String, DateTime<Utc>, i32)> = if support.post.is_empty() {
                Vec::new()
            } else {
                sqlx::query_as(
                    "SELECT s.delivery_id, d.external_id, d.sent_at, s.failures \
                     FROM ochna_omni_metric_schedule s JOIN ochna_omni_deliveries d ON d.id = s.delivery_id \
                     WHERE s.channel_id = $1 AND NOT s.done AND s.next_at <= now() \
                       AND d.external_id IS NOT NULL AND d.sent_at IS NOT NULL \
                     ORDER BY s.next_at, s.delivery_id \
                     FOR UPDATE OF s SKIP LOCKED LIMIT $2",
                )
                .bind(channel_id)
                .bind(limit)
                .fetch_all(&mut *tx)
                .await?
            };
            if let Some(l) = left.as_mut() {
                *l -= due.len() as i64;
            }
            let account = account_due && left.is_none_or(|l| l > 0);
            if due.is_empty() && !account {
                tx.commit().await?;
                continue;
            }
            sqlx::query(
                "UPDATE ochna_omni_channels SET bucket_tokens = $2, bucket_updated_at = now(), \
                 metrics_locked_by = $3, metrics_locked_until = now() + make_interval(secs => $4) \
                 WHERE id = $1",
            )
            .bind(channel_id)
            .bind(tokens - 1.0)
            .bind(node)
            .bind(secs(self.cfg.lease))
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            return Ok(Some(Batch {
                channel_id,
                due: due
                    .into_iter()
                    .map(|(delivery_id, external_id, sent_at, failures)| Due {
                        delivery_id,
                        external_id,
                        sent_at,
                        failures,
                    })
                    .collect(),
                account,
            }));
        }
    }

    /// Call the platform for one batch and record the outcome.
    async fn run_metrics(&self, node: &str, batch: Batch) -> Result<()> {
        let adapter = match self.load_adapter(batch.channel_id).await {
            Ok((a, _)) => a,
            Err(e) => {
                // A credential that cannot be loaded (vault, secret binding):
                // the channel's own delivery path reports it; pause reads.
                tracing::warn!(channel = %batch.channel_id, error = %e, "metrics: cannot load the channel");
                sqlx::query(
                    "UPDATE ochna_omni_channels SET metrics_backoff_until = now() + interval '1 hour', \
                     metrics_error = $3, metrics_locked_by = NULL, metrics_locked_until = NULL \
                     WHERE id = $1 AND metrics_locked_by = $2",
                )
                .bind(batch.channel_id)
                .bind(node)
                .bind(truncate(&e.to_string(), 300))
                .execute(self.db.pool())
                .await?;
                return Ok(());
            }
        };
        let ids: Vec<String> = batch.due.iter().map(|d| d.external_id.clone()).collect();
        let posts = if ids.is_empty() {
            None
        } else {
            Some(adapter.fetch_post_metrics(&ids).await)
        };
        let blocked = matches!(&posts, Some(Err(e)) if e.credentials_invalid
            || matches!(adapter.classify_error(e), ErrorClass::RateLimited { .. }));
        let account = if batch.account && !blocked {
            Some(adapter.fetch_account_metrics().await)
        } else {
            None
        };

        let mut tx = self.db.pool().begin().await?;
        // Fenced: a node whose lease ran out records nothing.
        let held: Option<(Uuid,)> = sqlx::query_as(
            "UPDATE ochna_omni_channels SET metrics_locked_by = NULL, metrics_locked_until = NULL \
             WHERE id = $1 AND metrics_locked_by = $2 RETURNING id",
        )
        .bind(batch.channel_id)
        .bind(node)
        .fetch_optional(&mut *tx)
        .await?;
        if held.is_none() {
            tx.rollback().await?;
            return Ok(());
        }
        let reads = ids.len() + usize::from(account.is_some());
        if reads > 0 {
            sqlx::query(
                "INSERT INTO ochna_omni_metric_usage (channel_id, month, reads) \
                 VALUES ($1, date_trunc('month', now() AT TIME ZONE 'UTC')::date, $2) \
                 ON CONFLICT (channel_id, month) DO UPDATE SET reads = ochna_omni_metric_usage.reads + EXCLUDED.reads",
            )
            .bind(batch.channel_id)
            .bind(reads as i32)
            .execute(&mut *tx)
            .await?;
        }
        match posts {
            Some(Ok(found)) => self.record_posts(&mut tx, &batch, found).await?,
            Some(Err(e)) => {
                self.record_error(&mut tx, &batch, &e, adapter.classify_error(&e))
                    .await?
            }
            None => {}
        }
        match account {
            Some(Ok(values)) => {
                for v in values {
                    record_account(&mut tx, batch.channel_id, &v).await?;
                }
                sqlx::query(
                    "UPDATE ochna_omni_channels SET account_metrics_next_at = now() + make_interval(secs => $2) \
                     WHERE id = $1",
                )
                .bind(batch.channel_id)
                .bind(secs(ACCOUNT_INTERVAL))
                .execute(&mut *tx)
                .await?;
            }
            Some(Err(e)) => {
                let class = adapter.classify_error(&e);
                if e.credentials_invalid {
                    self.mark_unavailable(&mut tx, batch.channel_id, &e).await?;
                } else {
                    let wait = match class {
                        ErrorClass::RateLimited { retry_after } => {
                            retry_after.unwrap_or(RATE_LIMIT_WAIT)
                        }
                        _ => Duration::from_secs(3600),
                    };
                    sqlx::query(
                        "UPDATE ochna_omni_channels SET account_metrics_next_at = now() + make_interval(secs => $2), \
                         metrics_error = $3 WHERE id = $1",
                    )
                    .bind(batch.channel_id)
                    .bind(secs(wait))
                    .bind(truncate(&e.to_string(), 300))
                    .execute(&mut *tx)
                    .await?;
                }
            }
            None => {}
        }
        tx.commit().await?;
        Ok(())
    }

    async fn record_posts(
        &self,
        tx: &mut PgConnection,
        batch: &Batch,
        found: Vec<PostMetrics>,
    ) -> Result<()> {
        let now = Utc::now();
        for d in &batch.due {
            let Some(pm) = found.iter().find(|p| p.external_id == d.external_id) else {
                // The platform no longer has it (deleted there) or reports nothing.
                sqlx::query(
                    "UPDATE ochna_omni_metric_schedule SET done = true, last_at = now(), \
                     last_error = 'the platform did not return this post' WHERE delivery_id = $1",
                )
                .bind(d.delivery_id)
                .execute(&mut *tx)
                .await?;
                continue;
            };
            for v in &pm.values {
                record_post_value(&mut *tx, batch.channel_id, d.delivery_id, v).await?;
            }
            let age = (now - d.sent_at).to_std().unwrap_or_default();
            match next_step(age) {
                Some(step) => {
                    sqlx::query(
                        "UPDATE ochna_omni_metric_schedule SET step = $2, \
                         next_at = $3, last_at = now(), failures = 0, last_error = NULL, done = false \
                         WHERE delivery_id = $1",
                    )
                    .bind(d.delivery_id)
                    .bind(step as i16)
                    .bind(d.sent_at + SCHEDULE[step])
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query(
                        "UPDATE ochna_omni_metric_schedule SET step = $2, last_at = now(), \
                         failures = 0, last_error = NULL, done = true WHERE delivery_id = $1",
                    )
                    .bind(d.delivery_id)
                    .bind(SCHEDULE.len() as i16)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
        Ok(())
    }

    async fn record_error(
        &self,
        tx: &mut PgConnection,
        batch: &Batch,
        e: &ChannelError,
        class: ErrorClass,
    ) -> Result<()> {
        if e.credentials_invalid {
            return self.mark_unavailable(tx, batch.channel_id, e).await;
        }
        if let ErrorClass::RateLimited { retry_after } = class {
            sqlx::query(
                "UPDATE ochna_omni_channels SET metrics_backoff_until = now() + make_interval(secs => $2) \
                 WHERE id = $1",
            )
            .bind(batch.channel_id)
            .bind(secs(retry_after.unwrap_or(RATE_LIMIT_WAIT)))
            .execute(&mut *tx)
            .await?;
            return Ok(());
        }
        let message = truncate(&e.to_string(), 300);
        for d in &batch.due {
            let failures = d.failures + 1;
            let wait = Duration::from_secs(3600 * (1u64 << (failures - 1).clamp(0, 4) as u32))
                .min(Duration::from_secs(24 * 3600));
            sqlx::query(
                "UPDATE ochna_omni_metric_schedule SET failures = $2, last_error = $3, \
                 next_at = now() + make_interval(secs => $4), done = $5 WHERE delivery_id = $1",
            )
            .bind(d.delivery_id)
            .bind(failures)
            .bind(&message)
            .bind(secs(wait))
            .bind(failures >= MAX_FAILURES)
            .execute(&mut *tx)
            .await?;
        }
        Ok(())
    }

    async fn mark_unavailable(
        &self,
        tx: &mut PgConnection,
        channel_id: Uuid,
        e: &ChannelError,
    ) -> Result<()> {
        let message = truncate(
            &format!(
                "the platform refused the metrics read ({e}); connect the channel again with a token that may read statistics"
            ),
            500,
        );
        let changed: Option<(Uuid,)> = sqlx::query_as(
            "UPDATE ochna_omni_channels SET metrics_status = 'unavailable', metrics_error = $2 \
             WHERE id = $1 AND metrics_status = 'ok' RETURNING id",
        )
        .bind(channel_id)
        .bind(&message)
        .fetch_optional(&mut *tx)
        .await?;
        if changed.is_some() {
            self.log_on(
                tx,
                contentera_audit::Actor::system(),
                None,
                actions::METRICS_UNAVAILABLE,
                crate::service::CHANNELS_COLLECTION,
                channel_id,
                serde_json::json!({ "status": e.status }),
            )
            .await?;
        }
        Ok(())
    }
}

fn as_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// Keep the latest value; add a snapshot row only when the value changed.
async fn record_post_value(
    tx: &mut PgConnection,
    channel_id: Uuid,
    delivery_id: Uuid,
    v: &MetricValue,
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
    .bind(delivery_id)
    .bind(v.metric.as_str())
    .bind(as_i64(v.value))
    .bind(&v.platform_metric)
    .bind(channel_id)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

async fn record_account(tx: &mut PgConnection, channel_id: Uuid, v: &MetricValue) -> Result<()> {
    sqlx::query(
        "INSERT INTO ochna_omni_metric_snapshots (channel_id, delivery_id, metric, value, platform_metric) \
         SELECT $1, NULL, $2, $3, $4 WHERE NOT EXISTS ( \
           SELECT 1 FROM (SELECT value FROM ochna_omni_metric_snapshots \
                          WHERE channel_id = $1 AND delivery_id IS NULL AND metric = $2 \
                          ORDER BY captured_at DESC, id DESC LIMIT 1) l WHERE l.value = $3)",
    )
    .bind(channel_id)
    .bind(v.metric.as_str())
    .bind(as_i64(v.value))
    .bind(&v.platform_metric)
    .execute(&mut *tx)
    .await?;
    Ok(())
}
