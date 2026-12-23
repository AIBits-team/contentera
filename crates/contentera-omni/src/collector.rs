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

use chrono::Utc;
use contentera_connect::{
    Session,
    omni::{DueReading, Reading},
};
use uuid::Uuid;

use crate::{
    Caller, Omni, Result,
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

struct Batch {
    channel_id: Uuid,
    due: Vec<DueReading>,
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
        // Every recently sent delivery of a reading kind gets its schedule row.
        if !post_kinds.is_empty() {
            let (first, last) = (SCHEDULE[0], SCHEDULE[SCHEDULE.len() - 1]);
            self.db.plan_readings(&post_kinds, first, last).await?;
        }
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

    /// Lease one channel with something due, take a token and pick its batch.
    async fn claim_metrics(
        &self,
        node: &str,
        account_kinds: &[String],
        seen: &mut Vec<Uuid>,
    ) -> Result<Option<Batch>> {
        loop {
            // A session that is dropped changes nothing.
            let mut session = self.db.session().await?;
            let Some(channel) = session.due_channel(account_kinds, seen).await? else {
                return Ok(None);
            };
            seen.push(channel.id);
            let Some(kind) = Kind::parse(&channel.kind) else {
                continue;
            };
            let support = Adapters::metrics_support(kind);
            if channel.tokens < 1.0 {
                // Publishing needs the token more; try in a later pass.
                continue;
            }
            let cap = channel
                .cap
                .map(|n| n.max(0) as i64)
                .or(support.default_monthly_reads.map(i64::from));
            let mut left = cap.map(|c| (c - channel.used).max(0));
            if left == Some(0) {
                continue;
            }
            // Posts past the platform's age limit cannot be read: stop them.
            if let Some(age) = support.max_post_age {
                session.end_old_readings(channel.id, age).await?;
            }
            let mut limit = support.batch.max(1) as i64;
            if let Some(l) = left {
                limit = limit.min(l);
            }
            let due = if support.post.is_empty() {
                Vec::new()
            } else {
                session.due_readings(channel.id, limit).await?
            };
            if let Some(l) = left.as_mut() {
                *l -= due.len() as i64;
            }
            let account = channel.account_due && left.is_none_or(|l| l > 0);
            if due.is_empty() && !account {
                session.commit().await?;
                continue;
            }
            session.set_bucket(channel.id, channel.tokens - 1.0).await?;
            session
                .lease_readings(channel.id, node, self.cfg.lease)
                .await?;
            session.commit().await?;
            return Ok(Some(Batch {
                channel_id: channel.id,
                due,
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
                let error = truncate(&e.to_string(), 300);
                self.db
                    .postpone_readings(batch.channel_id, node, Duration::from_secs(3600), &error)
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

        let mut session = self.db.session().await?;
        // Fenced: a node whose lease ran out records nothing.
        if !session.release_readings(batch.channel_id, node).await? {
            session.rollback().await?;
            return Ok(());
        }
        let reads = ids.len() + usize::from(account.is_some());
        if reads > 0 {
            session.count_reads(batch.channel_id, reads as i32).await?;
        }
        match posts {
            Some(Ok(found)) => record_posts(&mut session, &batch, found).await?,
            Some(Err(e)) => {
                self.record_error(&mut session, &batch, &e, adapter.classify_error(&e))
                    .await?
            }
            None => {}
        }
        match account {
            Some(Ok(values)) => {
                for v in &values {
                    session
                        .add_account_reading(batch.channel_id, reading(v))
                        .await?;
                }
                session
                    .plan_account_reading(batch.channel_id, ACCOUNT_INTERVAL, None)
                    .await?;
            }
            Some(Err(e)) => {
                let class = adapter.classify_error(&e);
                if e.credentials_invalid {
                    self.mark_unavailable(&mut session, batch.channel_id, &e)
                        .await?;
                } else {
                    let wait = match class {
                        ErrorClass::RateLimited { retry_after } => {
                            retry_after.unwrap_or(RATE_LIMIT_WAIT)
                        }
                        _ => Duration::from_secs(3600),
                    };
                    let error = truncate(&e.to_string(), 300);
                    session
                        .plan_account_reading(batch.channel_id, wait, Some(&error))
                        .await?;
                }
            }
            None => {}
        }
        session.commit().await?;
        Ok(())
    }

    async fn record_error(
        &self,
        session: &mut Session,
        batch: &Batch,
        e: &ChannelError,
        class: ErrorClass,
    ) -> Result<()> {
        if e.credentials_invalid {
            return self.mark_unavailable(session, batch.channel_id, e).await;
        }
        if let ErrorClass::RateLimited { retry_after } = class {
            session
                .pause_readings(batch.channel_id, retry_after.unwrap_or(RATE_LIMIT_WAIT))
                .await?;
            return Ok(());
        }
        let message = truncate(&e.to_string(), 300);
        for d in &batch.due {
            let failures = d.failures + 1;
            let wait = Duration::from_secs(3600 * (1u64 << (failures - 1).clamp(0, 4) as u32))
                .min(Duration::from_secs(24 * 3600));
            let again = (failures < MAX_FAILURES).then_some(wait);
            session
                .set_reading_failed(d.delivery_id, failures, &message, again)
                .await?;
        }
        Ok(())
    }

    async fn mark_unavailable(
        &self,
        session: &mut Session,
        channel_id: Uuid,
        e: &ChannelError,
    ) -> Result<()> {
        let message = truncate(
            &format!(
                "the platform refused the metrics read ({e}); connect the channel again with a token that may read statistics"
            ),
            500,
        );
        if session.refuse_readings(channel_id, &message).await? {
            self.log(
                session,
                &Caller::system(),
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

fn reading(v: &MetricValue) -> Reading<'_> {
    Reading {
        metric: v.metric.as_str(),
        value: i64::try_from(v.value).unwrap_or(i64::MAX),
        platform_metric: &v.platform_metric,
    }
}

async fn record_posts(session: &mut Session, batch: &Batch, found: Vec<PostMetrics>) -> Result<()> {
    let now = Utc::now();
    for d in &batch.due {
        let Some(pm) = found.iter().find(|p| p.external_id == d.external_id) else {
            // The platform no longer has it (deleted there) or reports nothing.
            session
                .end_reading(d.delivery_id, "the platform did not return this post")
                .await?;
            continue;
        };
        for v in &pm.values {
            session
                .add_reading(batch.channel_id, d.delivery_id, reading(v))
                .await?;
        }
        let age = (now - d.sent_at).to_std().unwrap_or_default();
        let next = next_step(age);
        let step = next.unwrap_or(SCHEDULE.len()) as i16;
        session
            .set_reading_done(d.delivery_id, step, next.map(|n| d.sent_at + SCHEDULE[n]))
            .await?;
    }
    Ok(())
}
