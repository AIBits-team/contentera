//! The delivery worker: claim, call the platform, record the result.
//!
//! Delivery protocol (ADR-014):
//!
//! 1. **Claim** (one transaction): pick a due `queued` delivery with
//!    `FOR UPDATE SKIP LOCKED`, take a token from its channel's bucket, set
//!    `state = 'sending'`, `attempt = attempt + 1`, a lease, and write an
//!    `attempts` row `started`. This is committed BEFORE the platform is
//!    called; the idempotency key was stored when the delivery was created.
//! 2. **Call** the platform with the key.
//! 3. **Record** the outcome fenced by `(state, attempt, locked_by)`.
//!
//! A worker that dies between 1 and 3 leaves a `sending` row whose lease
//! expires; [`Omni::reap`] returns it to `queued` marked `ambiguous` (the
//! platform may have accepted the post). An ambiguous delivery is resolved
//! before anything is sent again: by looking the post up (Facebook), by
//! repeating the call with the same idempotency key inside the platform's
//! window (Mastodon), or - when neither exists (Telegram) - by failing
//! with `outcome_unknown` so that a person decides.

use std::{sync::Arc, time::Duration};

use chrono::Utc;
use contentera_connect::{
    Session, Signals,
    omni::{AttemptEnd, CountedFailure, Lease},
};
use serde_json::{Value, json};
use tokio::{sync::Notify, task::JoinSet};
use uuid::Uuid;

use crate::{
    backoff::{bucket_wait, random_unit, rate_limit_delay, retry_delay},
    channel::{
        Channel, ChannelError, ErrorClass, Kind, Media, PublishRequest, Published, Transport,
    },
    error::{OmniError, Result},
    http::truncate,
    model::{Caller, Claimed},
    service::{DELIVERIES_COLLECTION, Omni, actions},
};

impl Omni {
    /// Return deliveries whose worker vanished to the queue as "outcome
    /// unknown" (or fail them when out of attempts). Returns how many.
    pub async fn reap(&self) -> Result<usize> {
        let mut session = self.db.session().await?;
        let lost = session.recover_deliveries().await?;
        for d in lost.iter().filter(|d| d.state == "failed") {
            self.log_failed(
                &mut session,
                d.id,
                json!({ "post": d.post_id, "channel": d.channel_id, "class": "lease_expired" }),
            )
            .await?;
        }
        session.commit().await?;
        if !lost.is_empty() {
            tracing::warn!(
                count = lost.len(),
                "recovered deliveries whose worker did not report a result"
            );
        }
        Ok(lost.len())
    }

    async fn log_failed(&self, session: &mut Session, id: Uuid, summary: Value) -> Result<()> {
        self.log(
            session,
            &Caller::system(),
            actions::DELIVERY_FAILED,
            DELIVERIES_COLLECTION,
            id,
            summary,
        )
        .await
    }

    /// Take the next due delivery, or `None`. See the module documentation.
    pub async fn claim_next(&self, node: &str) -> Result<Option<Claimed>> {
        let mut session = self.db.session().await?;
        let mut limited: Vec<Uuid> = Vec::new();
        for _ in 0..32 {
            let Some(due) = session.due_delivery(&limited).await? else {
                break;
            };
            let (id, channel_id) = (due.id, due.channel_id);
            if due.expired {
                session.expire_delivery(id).await?;
                self.log_failed(
                    &mut session,
                    id,
                    json!({ "post": due.post_id, "channel": channel_id, "class": "expired" }),
                )
                .await?;
                continue;
            }
            // Another worker that holds the channel takes care of it.
            let Some(bucket) = session.lock_bucket(channel_id).await? else {
                limited.push(channel_id);
                continue;
            };
            // One call at a time per channel (across all nodes): a platform
            // limit or outage is seen by the next claim, and order is kept.
            if session.is_channel_sending(channel_id).await? {
                limited.push(channel_id);
                continue;
            }
            if bucket.tokens < 1.0 {
                session.set_bucket(channel_id, bucket.tokens).await?;
                // Not before the bucket holds a token again.
                let wait = bucket_wait(bucket.tokens, bucket.rate_per_minute);
                session.postpone_delivery(id, wait).await?;
                limited.push(channel_id);
                continue;
            }
            session.set_bucket(channel_id, bucket.tokens - 1.0).await?;
            let started = session.start_delivery(id, node, self.cfg.lease).await?;
            session.commit().await?;
            return Ok(Some(Claimed {
                delivery_id: id,
                post_id: due.post_id,
                channel_id,
                attempt: started.attempt,
                node: node.to_string(),
                idempotency_key: started.idempotency_key,
                ambiguous: started.ambiguous,
                first_ambiguous_at: started.first_ambiguous_at,
                started_at: started.started_at,
            }));
        }
        session.commit().await?;
        Ok(None)
    }

    /// Run one claimed delivery to an outcome. Database errors are returned
    /// (the lease then recovers the row); platform errors are recorded.
    pub async fn process(&self, c: Claimed) -> Result<()> {
        let content = self.db.delivery_content(c.post_id, c.delivery_id).await?;
        let Some(content) = content else {
            return self
                .fail_plain(&c, "permanent", "the post no longer exists")
                .await;
        };
        let request = PublishRequest {
            title: content.title,
            idempotency_key: c.idempotency_key.clone(),
            text: content.body,
            link: content.link,
            media: serde_json::from_value::<Vec<Media>>(content.media).unwrap_or_default(),
        };
        let channel = self.load_adapter(c.channel_id).await;
        let (adapter, retry_unknown) = match channel {
            Ok(x) => x,
            Err(OmniError::NotFound(_)) => {
                return self
                    .fail_plain(&c, "permanent", "the channel no longer exists")
                    .await;
            }
            Err(OmniError::Invalid(_)) => {
                return self
                    .fail_plain(
                        &c,
                        "permanent",
                        "channel configuration is no longer allowed",
                    )
                    .await;
            }
            Err(e) => {
                // A vault problem is the operator's, not the platform's: wait, keep the delivery.
                tracing::error!(delivery = %c.delivery_id, error = %e, "cannot prepare the channel");
                return self
                    .defer(&c, Duration::from_secs(300), "vault", &e.to_string())
                    .await;
            }
        };

        if c.ambiguous {
            match self
                .resolve_unknown(&c, adapter.as_ref(), &request, retry_unknown)
                .await?
            {
                Resolution::Done => return Ok(()),
                Resolution::Proceed => {}
            }
        }

        let call = tokio::time::timeout(self.cfg.lease / 2, adapter.publish(&request)).await;
        let result = match call {
            Ok(r) => r,
            Err(_) => Err(ChannelError {
                transport: Some(Transport::NoAnswer),
                outcome_unknown: true,
                ..ChannelError::new("the call did not finish in time")
            }),
        };
        match result {
            Ok(p) => self.finish_success(&c, &p, false).await,
            Err(e) => {
                let class = adapter.classify_error(&e);
                self.finish_failure(&c, &e, class).await
            }
        }
    }

    pub(crate) async fn load_adapter(&self, channel_id: Uuid) -> Result<(Box<dyn Channel>, bool)> {
        let row = self
            .db
            .channel_secret(channel_id)
            .await?
            .ok_or(OmniError::NotFound("channel"))?;
        let kind = Kind::parse(&row.kind)
            .ok_or_else(|| OmniError::Internal("unknown channel kind".into()))?;
        let config = row.config;
        let stored = self.vault.load(channel_id, &row.credentials).await?;
        let creds = self.usable(kind, &config, &stored).await?;
        let retry = config["retry_unknown_outcome"].as_bool().unwrap_or(false);
        Ok((self.adapters.build(kind, &config, &creds)?, retry))
    }

    /// An earlier attempt may have created the post: find out before sending.
    async fn resolve_unknown(
        &self,
        c: &Claimed,
        adapter: &dyn Channel,
        request: &PublishRequest,
        retry_unknown: bool,
    ) -> Result<Resolution> {
        let caps = adapter.capabilities();
        let since = c.first_ambiguous_at.unwrap_or(c.started_at);
        if caps.can_lookup {
            return match adapter.find_existing(request, since).await {
                Ok(Some(found)) => {
                    self.finish_success(c, &found, true).await?;
                    Ok(Resolution::Done)
                }
                Ok(None) => Ok(Resolution::Proceed),
                Err(e) => {
                    let class = adapter.classify_error(&e);
                    self.finish_failure(c, &e, class).await?;
                    Ok(Resolution::Done)
                }
            };
        }
        if let Some(window) = caps.idempotency_window {
            let age = (Utc::now() - since).to_std().unwrap_or_default();
            if age <= window {
                // Same key: the platform returns the first post if there was one.
                return Ok(Resolution::Proceed);
            }
            self.fail_unknown_outcome(
                c,
                "an earlier attempt may have published this post, and the platform no longer remembers the idempotency key",
            )
            .await?;
            return Ok(Resolution::Done);
        }
        if retry_unknown {
            return Ok(Resolution::Proceed);
        }
        self.fail_unknown_outcome(
            c,
            "an earlier attempt may have published this post and the platform cannot tell; check the platform, then retry with allow_duplicate if it is missing",
        )
        .await?;
        Ok(Resolution::Done)
    }

    // ------------------------------------------------------------ results

    /// Record a published post. Not fenced: the post exists, whoever owns the
    /// lease now.
    pub(crate) async fn finish_success(
        &self,
        c: &Claimed,
        p: &Published,
        recovered: bool,
    ) -> Result<()> {
        let mut session = self.db.session().await?;
        let first = session
            .set_delivery_sent(c.delivery_id, &p.external_id, p.url.as_deref())
            .await?;
        let outcome = match (first, recovered) {
            (false, _) => "duplicate_suspected",
            (true, true) => "recovered",
            (true, false) => "sent",
        };
        let end = AttemptEnd {
            outcome,
            message: Some(&p.external_id),
            ..AttemptEnd::default()
        };
        session.end_attempt(c.delivery_id, c.attempt, end).await?;
        if first {
            self.log(
                &mut session,
                &Caller::system(),
                actions::DELIVERY_SENT,
                DELIVERIES_COLLECTION,
                c.delivery_id,
                json!({
                    "post": c.post_id, "channel": c.channel_id, "external_id": p.external_id,
                    "attempt": c.attempt, "recovered": recovered,
                }),
            )
            .await?;
        } else {
            // Another worker recorded a post for this delivery already: the
            // platform has two. Only possible when a lease expired during a call.
            tracing::error!(delivery = %c.delivery_id, "a delivery was published twice (lease expired during a call)");
        }
        session.set_channel_working(c.channel_id).await?;
        session.commit().await?;
        Ok(())
    }

    /// Record a failed call according to its class.
    pub(crate) async fn finish_failure(
        &self,
        c: &Claimed,
        e: &ChannelError,
        class: ErrorClass,
    ) -> Result<()> {
        let message = truncate(&e.message, 500);
        let mut session = self.db.session().await?;
        let owned: bool;
        let mut final_failure = false;
        match class {
            ErrorClass::RateLimited { retry_after } => {
                let delay = rate_limit_delay(retry_after.or(e.retry_after));
                owned = session
                    .release_delivery(lease(c), delay, "rate_limited", &message)
                    .await?;
                session.pause_channel(c.channel_id, delay).await?;
                session
                    .set_channel_error(c.channel_id, &message, false)
                    .await?;
            }
            _ if e.credentials_invalid => {
                owned = session
                    .release_delivery(lease(c), Duration::ZERO, "credentials_invalid", &message)
                    .await?;
                // Deliveries wait until someone replaces the credentials.
                session
                    .set_channel_error(c.channel_id, &message, true)
                    .await?;
            }
            ErrorClass::Permanent => {
                final_failure = true;
                owned = session
                    .fail_delivery(lease(c), "permanent", &message)
                    .await?;
            }
            ErrorClass::Retryable => {
                let before = session.lock_failures(lease(c)).await?;
                owned = before.is_some();
                if let Some((before, max)) = before {
                    final_failure = before + 1 >= max;
                    let failure = CountedFailure {
                        last: final_failure,
                        wait: self.retry_wait(before + 1),
                        unknown_since: e.outcome_unknown.then_some(c.started_at),
                        class: if final_failure {
                            "retries_exhausted"
                        } else {
                            "retryable"
                        },
                        message: &message,
                    };
                    session
                        .count_delivery_failure(c.delivery_id, failure)
                        .await?;
                    // The whole channel waits (an outage delays only this platform).
                    let in_a_row = session.count_channel_failure(c.channel_id).await?;
                    session
                        .set_channel_error(c.channel_id, &message, false)
                        .await?;
                    session
                        .pause_channel(c.channel_id, self.retry_wait(in_a_row))
                        .await?;
                }
            }
        }
        let outcome = if !owned {
            "abandoned"
        } else {
            match class {
                _ if e.credentials_invalid => "credentials_invalid",
                ErrorClass::RateLimited { .. } => "rate_limited",
                ErrorClass::Permanent => "failed",
                ErrorClass::Retryable if final_failure => "failed",
                ErrorClass::Retryable => "retry",
            }
        };
        let end = AttemptEnd {
            outcome,
            http_status: e.status,
            error_class: Some(class.as_str()),
            message: Some(&message),
        };
        session.end_attempt(c.delivery_id, c.attempt, end).await?;
        if owned && final_failure {
            self.log_failed(
                &mut session,
                c.delivery_id,
                json!({ "post": c.post_id, "channel": c.channel_id, "class": class.as_str(), "attempt": c.attempt }),
            )
            .await?;
        }
        session.commit().await?;
        Ok(())
    }

    /// How long to wait after a number of failures.
    fn retry_wait(&self, failures: i32) -> Duration {
        retry_delay(
            failures,
            self.cfg.backoff_base,
            self.cfg.backoff_cap,
            random_unit(),
        )
    }

    async fn fail_plain(&self, c: &Claimed, class: &str, message: &str) -> Result<()> {
        self.finish_failure(
            c,
            &ChannelError::new(message),
            if class == "permanent" {
                ErrorClass::Permanent
            } else {
                ErrorClass::Retryable
            },
        )
        .await
    }

    /// Wait without counting the attempt as a failure.
    async fn defer(&self, c: &Claimed, delay: Duration, class: &str, message: &str) -> Result<()> {
        let mut session = self.db.session().await?;
        session
            .release_delivery(lease(c), delay, class, &truncate(message, 500))
            .await?;
        let end = AttemptEnd {
            outcome: "retry",
            http_status: None,
            error_class: Some(class),
            message: Some(message),
        };
        session.end_attempt(c.delivery_id, c.attempt, end).await?;
        session.commit().await?;
        Ok(())
    }

    async fn fail_unknown_outcome(&self, c: &Claimed, message: &str) -> Result<()> {
        let mut session = self.db.session().await?;
        let owned = session
            .fail_delivery(lease(c), "outcome_unknown", message)
            .await?;
        let end = AttemptEnd {
            outcome: "unknown_outcome",
            http_status: None,
            error_class: Some("outcome_unknown"),
            message: Some(message),
        };
        session.end_attempt(c.delivery_id, c.attempt, end).await?;
        if owned {
            self.log_failed(
                &mut session,
                c.delivery_id,
                json!({ "post": c.post_id, "channel": c.channel_id, "class": "outcome_unknown" }),
            )
            .await?;
        }
        session.commit().await?;
        Ok(())
    }

    // --------------------------------------------------------------- loop

    /// One pass: recover lost leases, then process everything that is due.
    /// Returns the number of deliveries processed. Safe to run on many nodes.
    pub async fn tick(&self, node: &str) -> Result<usize> {
        self.reap().await?;
        let mut set: JoinSet<()> = JoinSet::new();
        let mut processed = 0;
        loop {
            while set.len() < self.cfg.concurrency.max(1) {
                match self.claim_next(node).await? {
                    Some(c) => {
                        processed += 1;
                        let me = self.clone();
                        set.spawn(async move {
                            let id = c.delivery_id;
                            if let Err(e) = me.process(c).await {
                                tracing::error!(delivery = %id, error = %e, "processing a delivery failed; its lease will recover it");
                            }
                        });
                    }
                    None => break,
                }
            }
            if set.is_empty() {
                return Ok(processed);
            }
            set.join_next().await;
        }
    }

    /// Start the background worker: wakes when there is something to deliver and
    /// on a poll interval. Dropping the handle stops it (in-flight deliveries
    /// that do not finish are recovered by their lease).
    pub fn spawn_worker(&self, node: String) -> WorkerHandle {
        let stop = Arc::new(Notify::new());
        let me = self.clone();
        let stop2 = stop.clone();
        let task = tokio::spawn(async move {
            let mut signals = delivery_signals(&me).await;
            loop {
                // The pool is shutting down: stop, and give the LISTEN
                // connection back (closing waits for it).
                if me.db.pool().is_closed() {
                    return;
                }
                if let Err(e) = me.tick(&node).await {
                    tracing::error!(error = %e, "delivery worker pass failed");
                }
                // Metrics after deliveries: publishing always goes first.
                if let Err(e) = me.collect_metrics(&node).await {
                    tracing::error!(error = %e, "metrics collection pass failed");
                }
                if let Err(e) = me.purge_click_visitors().await {
                    tracing::warn!(error = %e, "purging old click visitor hashes failed");
                }
                if signals.is_none() {
                    signals = delivery_signals(&me).await;
                }
                let wait = async {
                    match signals.as_mut() {
                        Some(s) => {
                            let _ = tokio::time::timeout(me.cfg.poll_interval, s.next()).await;
                        }
                        None => tokio::time::sleep(me.cfg.poll_interval).await,
                    }
                };
                tokio::select! {
                    _ = wait => {}
                    _ = stop2.notified() => return,
                }
            }
        });
        WorkerHandle {
            task: Some(task),
            stop,
        }
    }
}

fn lease(c: &Claimed) -> Lease<'_> {
    Lease {
        delivery: c.delivery_id,
        attempt: c.attempt,
        node: &c.node,
    }
}

enum Resolution {
    Done,
    Proceed,
}

async fn delivery_signals(omni: &Omni) -> Option<Signals> {
    match omni.db.delivery_signals().await {
        Ok(signals) => Some(signals),
        Err(e) => {
            tracing::warn!(error = %e, "omni worker cannot wait for signals, polling only");
            None
        }
    }
}

/// The running worker; dropping it stops the loop.
pub struct WorkerHandle {
    task: Option<tokio::task::JoinHandle<()>>,
    stop: Arc<Notify>,
}

impl WorkerHandle {
    /// Stop after the current pass.
    pub async fn shutdown(mut self) {
        self.stop.notify_one();
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }

    /// Ask the worker to stop after the current pass and wait for it at most
    /// `grace`. `true`: it stopped; `false`: the pass is still running, and
    /// dropping the handle aborts it (its deliveries are recovered by their
    /// lease).
    pub async fn stop_within(&mut self, grace: Duration) -> bool {
        self.stop.notify_one();
        let Some(task) = self.task.as_mut() else {
            return true;
        };
        if tokio::time::timeout(grace, task).await.is_ok() {
            self.task = None;
            return true;
        }
        false
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}
