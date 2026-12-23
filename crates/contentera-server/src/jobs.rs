//! Long jobs (ADR-031): imports and bulk updates started through MCP run on
//! a `worker` node instead of pinning the `mcp` pod that took the call.
//!
//! * **PostgreSQL is the truth.** `invoke` of a capability of effect `job`
//!   stores one row in `ochna_jobs` (migration `contentera-changeset/0005_jobs`)
//!   and answers a task handle only after the commit, so `tasks/get` finds it
//!   on every node.
//! * **NATS JetStream wakes a worker up.** With `CONTENTERA_NATS_URL` the
//!   node that stored the job publishes its id to a work-queue stream
//!   (`CONTENTERA_NATS_JOBS_STREAM`, one durable consumer shared by the
//!   workers, so each message goes to one of them). Every `all` and `worker`
//!   node also polls the table (`CONTENTERA_JOBS_POLL_MS`), which is the only
//!   dispatcher without NATS and the safety net with it: a lost publish only
//!   delays a job.
//! * **Leases.** A worker claims a job by setting its lease (`FOR UPDATE SKIP
//!   LOCKED`, one more attempt) and renews it while the job runs. A worker
//!   that dies stops renewing; once the lease has run out another worker
//!   claims the job (from the poll, or from JetStream's redelivery after the
//!   same time), at most `CONTENTERA_JOBS_MAX_ATTEMPTS` times. A stale worker
//!   cannot finish a job that was claimed again: every update is fenced by the
//!   attempt number.
//! * **No doubled writes.** A job's writes are change sets whose ids the job
//!   fixes ([`contentera_mcp::capability::job_change_set_id`]); a second run
//!   finds them (and applies one that was stored but not applied yet)
//!   instead of proposing them again.

use std::{sync::Arc, time::Duration};

use async_nats::jetstream;
use chrono::{DateTime, SecondsFormat, Utc};
use contentera_changeset::{Author, ChangeSetService};
use contentera_connect::{JobEnd, JobRow, NewJobRow, PostgresConnector};
use contentera_core::{Error, Result};
use contentera_mcp::capability::{CapabilityRegistry, JobRequest, JobState, JobStatus, ToolError};
use contentera_query::QueryError;
use serde_json::Value;
use uuid::Uuid;

/// Default of `CONTENTERA_JOBS_LEASE_SECS`.
pub const DEFAULT_LEASE: Duration = Duration::from_secs(30);
/// Default of `CONTENTERA_JOBS_POLL_MS`.
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Default of `CONTENTERA_JOBS_CONCURRENCY`.
pub const DEFAULT_CONCURRENCY: usize = 2;
/// Default of `CONTENTERA_JOBS_MAX_ATTEMPTS`.
pub const DEFAULT_MAX_ATTEMPTS: u32 = 3;
/// Default of `CONTENTERA_JOBS_RETENTION_HOURS`.
pub const DEFAULT_RETENTION: Duration = Duration::from_secs(24 * 3600);
/// Default of `CONTENTERA_NATS_JOBS_STREAM`.
pub const DEFAULT_STREAM: &str = "CONTENTERA_JOBS";
/// Default of `CONTENTERA_NATS_JOBS_SUBJECT`.
pub const DEFAULT_SUBJECT: &str = "contentera.jobs";
/// The polling interval suggested to clients (`pollIntervalMs`).
pub const CLIENT_POLL_INTERVAL: Duration = Duration::from_secs(1);
/// The durable consumer every worker pulls from.
const CONSUMER: &str = "contentera-job-workers";
/// How often finished jobs past their retention are deleted.
const PURGE_INTERVAL: Duration = Duration::from_secs(300);
/// Bound of one publish acknowledgement.
const ACK_TIMEOUT: Duration = Duration::from_secs(5);

/// How jobs are run (`CONTENTERA_JOBS_*`, `CONTENTERA_NATS_JOBS_*`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobSettings {
    /// How long a worker's claim holds without being renewed (renewed every
    /// third of it). A job whose worker died is taken over after this.
    pub lease: Duration,
    /// How often an `all` or `worker` node looks for jobs to run.
    pub poll_interval: Duration,
    /// Jobs one node runs at once.
    pub concurrency: usize,
    /// Claims of one job before it is given up as failed.
    pub max_attempts: u32,
    /// How long a job is kept after it was created (its `ttlMs`).
    pub retention: Duration,
    /// The JetStream work-queue stream and its subject.
    pub stream: String,
    pub subject: String,
    /// Fault injection for the resilience tests: the first attempt of every
    /// job stops right after its change sets were proposed, as if its worker
    /// had been killed (no finish, no renewal, no acknowledgement).
    #[doc(hidden)]
    pub fail_after_propose: bool,
}

impl Default for JobSettings {
    fn default() -> Self {
        JobSettings {
            lease: DEFAULT_LEASE,
            poll_interval: DEFAULT_POLL_INTERVAL,
            concurrency: DEFAULT_CONCURRENCY,
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            retention: DEFAULT_RETENTION,
            stream: DEFAULT_STREAM.into(),
            subject: DEFAULT_SUBJECT.into(),
            fail_after_propose: false,
        }
    }
}

impl JobSettings {
    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>) -> Result<Self> {
        let mut s = JobSettings::default();
        let number = |key: &str| -> Result<Option<u64>> {
            match get(key).filter(|v| !v.trim().is_empty()) {
                None => Ok(None),
                Some(raw) => raw
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .map(Some)
                    .ok_or_else(|| {
                        Error::Config(format!("{key} must be a positive number, got '{raw}'"))
                    }),
            }
        };
        if let Some(n) = number("CONTENTERA_JOBS_LEASE_SECS")? {
            s.lease = Duration::from_secs(n);
        }
        if let Some(n) = number("CONTENTERA_JOBS_POLL_MS")? {
            s.poll_interval = Duration::from_millis(n.max(50));
        }
        if let Some(n) = number("CONTENTERA_JOBS_CONCURRENCY")? {
            s.concurrency = n.min(64) as usize;
        }
        if let Some(n) = number("CONTENTERA_JOBS_MAX_ATTEMPTS")? {
            s.max_attempts = n.min(100) as u32;
        }
        if let Some(n) = number("CONTENTERA_JOBS_RETENTION_HOURS")? {
            s.retention = Duration::from_secs(n.saturating_mul(3600));
        }
        let token = |key: &str, v: String, dots: bool| -> Result<String> {
            let v = v.trim().to_string();
            let ok = !v.is_empty()
                && v.split('.').all(|t| {
                    !t.is_empty()
                        && t.chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                })
                && (dots || !v.contains('.'));
            if ok {
                Ok(v)
            } else {
                Err(Error::Config(format!(
                    "{key} must be {}letters, digits, '_' and '-', got '{v}'",
                    if dots { "dot-separated tokens of " } else { "" }
                )))
            }
        };
        if let Some(v) = get("CONTENTERA_NATS_JOBS_STREAM") {
            s.stream = token("CONTENTERA_NATS_JOBS_STREAM", v, false)?;
        }
        if let Some(v) = get("CONTENTERA_NATS_JOBS_SUBJECT") {
            s.subject = token("CONTENTERA_NATS_JOBS_SUBJECT", v, true)?;
        }
        Ok(s)
    }
}

/// One stored job.
#[derive(Debug, Clone)]
pub struct Job {
    pub id: Uuid,
    pub capability: String,
    pub title: String,
    pub input: Value,
    pub author: Author,
    pub owner_id: Uuid,
    pub status: JobStatus,
    pub status_message: Option<String>,
    pub result: Option<Value>,
    pub error: Option<Value>,
    pub failure: Option<String>,
    pub cancel_requested: bool,
    pub attempts: i32,
    pub max_attempts: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
}

fn rfc3339(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl TryFrom<JobRow> for Job {
    type Error = QueryError;

    fn try_from(r: JobRow) -> std::result::Result<Self, QueryError> {
        Ok(Job {
            id: r.id,
            capability: r.capability,
            title: r.title,
            input: r.input,
            author: serde_json::from_value(r.author)
                .map_err(|e| QueryError::Internal(format!("author of job {}: {e}", r.id)))?,
            owner_id: r.owner_id,
            status: JobStatus::parse(&r.status).ok_or_else(|| {
                QueryError::Internal(format!("unknown job status '{}'", r.status))
            })?,
            status_message: r.status_message,
            result: r.result,
            error: r.error,
            failure: r.failure,
            cancel_requested: r.cancel_requested,
            attempts: r.attempts,
            max_attempts: r.max_attempts,
            created_at: r.created_at,
            updated_at: r.updated_at,
            expires_at: r.expires_at,
        })
    }
}

impl Job {
    /// The job as its caller sees it.
    pub fn state(&self) -> JobState {
        let ttl_ms = self.expires_at.map(|e| {
            (e - self.created_at)
                .num_milliseconds()
                .max(0)
                .try_into()
                .unwrap_or(u64::MAX)
        });
        let error = self.error.as_ref().map(|e| {
            let mut t = ToolError::new(
                e["status"].as_u64().unwrap_or(500) as u16,
                e["code"].as_str().unwrap_or("internal_error"),
                e["message"].as_str().unwrap_or("internal error"),
            );
            if let Some(d) = e.get("details").filter(|d| !d.is_null()) {
                t = t.with_details(d.clone());
            }
            t
        });
        JobState {
            id: self.id,
            capability: self.capability.clone(),
            title: self.title.clone(),
            status: self.status,
            status_message: self.status_message.clone(),
            created_at: rfc3339(self.created_at),
            updated_at: rfc3339(self.updated_at),
            ttl_ms,
            poll_interval_ms: CLIENT_POLL_INTERVAL.as_millis() as u64,
            result: self.result.clone(),
            error,
            failure: self.failure.clone(),
        }
    }
}

/// How an attempt ended.
#[derive(Debug, Clone)]
pub enum Finish {
    /// The capability answered (a result or a tool error): `completed`.
    Completed(std::result::Result<Value, ToolError>),
    /// `failed`, with the reason.
    Failed(String),
    Cancelled,
}

/// The jobs of an installation: the table, the settings and (with NATS) the
/// work queue. Every node has one; only `all` and `worker` nodes run jobs.
pub struct Jobs {
    db: PostgresConnector,
    settings: JobSettings,
    node_id: String,
    bus: Option<JobBus>,
}

impl Jobs {
    pub fn new(
        db: PostgresConnector,
        settings: JobSettings,
        node_id: impl Into<String>,
        events: Option<&crate::events::Events>,
    ) -> Self {
        let bus = events.map(|e| JobBus {
            js: e.jetstream().clone(),
            stream: settings.stream.clone(),
            subject: settings.subject.clone(),
            lease: settings.lease,
            retention: settings.retention,
            ready: tokio::sync::OnceCell::new(),
        });
        Jobs {
            db,
            settings,
            node_id: node_id.into(),
            bus,
        }
    }

    pub fn settings(&self) -> &JobSettings {
        &self.settings
    }

    /// Store a job (status `working`, no worker yet) and wake a worker up.
    /// Returns once the row is committed.
    pub async fn create(
        &self,
        author: &Author,
        owner: Uuid,
        job: JobRequest,
    ) -> std::result::Result<Job, QueryError> {
        let id = Uuid::new_v4();
        let author =
            serde_json::to_value(author).map_err(|e| QueryError::Internal(e.to_string()))?;
        let job: Job = self
            .db
            .add_job(NewJobRow {
                id,
                capability: job.capability,
                title: job.title.chars().take(200).collect(),
                input: job.input,
                author,
                owner_id: owner,
                max_attempts: self.settings.max_attempts as i32,
                catalogue_version: job.catalogue_version,
                keep_for: self.settings.retention,
            })
            .await?
            .try_into()?;
        if let Some(bus) = &self.bus
            && let Err(e) = bus.publish(id).await
        {
            // The poll finds it anyway.
            tracing::warn!(job = %id, error = %e, "could not hand a job to NATS; the workers' poll will pick it up");
        }
        tracing::info!(job = %id, capability = %job.capability, "job stored");
        Ok(job)
    }

    pub async fn get(&self, id: Uuid) -> std::result::Result<Option<Job>, QueryError> {
        self.db.job(id).await?.map(Job::try_from).transpose()
    }

    /// Ask a job to stop: one no worker holds is cancelled at once, a running
    /// one is cancelled by its worker if it has not proposed its changes yet.
    pub async fn cancel(&self, id: Uuid) -> std::result::Result<Option<Job>, QueryError> {
        self.db.cancel_job(id).await?.map(Job::try_from).transpose()
    }

    /// Claim job `id` (or, with `None`, the oldest job nobody holds) for this
    /// node: one more attempt, a fresh lease.
    pub async fn claim(&self, id: Option<Uuid>) -> std::result::Result<Option<Job>, QueryError> {
        self.db
            .claim_job(id, &self.node_id, self.settings.lease)
            .await?
            .map(Job::try_from)
            .transpose()
    }

    /// Extend the lease of attempt `attempt`; `false` when it is no longer
    /// this attempt's (finished, or claimed again).
    async fn renew(&self, id: Uuid, attempt: i32) -> std::result::Result<bool, QueryError> {
        self.db
            .renew_job(id, attempt, &self.node_id, self.settings.lease)
            .await
    }

    /// End attempt `attempt`; `false` when it was no longer this attempt's.
    pub async fn finish(
        &self,
        id: Uuid,
        attempt: i32,
        how: Finish,
    ) -> std::result::Result<bool, QueryError> {
        let end = |status: JobStatus, message: String| JobEnd {
            status: status.as_str(),
            message,
            result: None,
            error: None,
            failure: None,
        };
        let end = match how {
            Finish::Completed(Ok(v)) => JobEnd {
                result: Some(v),
                ..end(JobStatus::Completed, "Done.".into())
            },
            Finish::Completed(Err(e)) => JobEnd {
                error: Some(e.to_json()["error"].clone()),
                ..end(
                    JobStatus::Completed,
                    format!("Done with an error: {}", e.message),
                )
            },
            Finish::Failed(why) => JobEnd {
                failure: Some(why.clone()),
                ..end(JobStatus::Failed, why)
            },
            Finish::Cancelled => end(JobStatus::Cancelled, "Cancelled.".into()),
        };
        self.db.end_job(id, attempt, end).await
    }
}

/// The JetStream side: a work-queue stream of job ids.
struct JobBus {
    js: jetstream::Context,
    stream: String,
    subject: String,
    lease: Duration,
    retention: Duration,
    ready: tokio::sync::OnceCell<jetstream::stream::Stream>,
}

impl JobBus {
    async fn stream(&self) -> std::result::Result<&jetstream::stream::Stream, String> {
        self.ready
            .get_or_try_init(|| async {
                let config = jetstream::stream::Config {
                    name: self.stream.clone(),
                    subjects: vec![format!("{}.>", self.subject)],
                    retention: jetstream::stream::RetentionPolicy::WorkQueue,
                    max_age: self.retention,
                    duplicate_window: Duration::from_secs(120),
                    storage: jetstream::stream::StorageType::File,
                    ..Default::default()
                };
                self.js
                    .get_or_create_stream(config)
                    .await
                    .map_err(|e| format!("jobs stream: {e}"))
            })
            .await
    }

    async fn publish(&self, id: Uuid) -> std::result::Result<(), String> {
        self.stream().await?;
        let ack = self
            .js
            .send_publish(
                format!("{}.run", self.subject),
                jetstream::message::PublishMessage::build()
                    .payload(id.to_string().into_bytes().into())
                    .message_id(id.to_string()),
            )
            .await
            .map_err(|e| e.to_string())?;
        tokio::time::timeout(ACK_TIMEOUT, ack)
            .await
            .map_err(|_| "no acknowledgement".to_string())?
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    async fn messages(&self) -> std::result::Result<jetstream::consumer::pull::Stream, String> {
        let stream = self.stream().await?;
        let consumer: jetstream::consumer::PullConsumer = stream
            .get_or_create_consumer(
                CONSUMER,
                jetstream::consumer::pull::Config {
                    durable_name: Some(CONSUMER.into()),
                    ack_wait: self.lease,
                    ..Default::default()
                },
            )
            .await
            .map_err(|e| format!("jobs consumer: {e}"))?;
        consumer
            .messages()
            .await
            .map_err(|e| format!("jobs messages: {e}"))
    }
}

/// What a worker needs to run jobs.
#[derive(Clone)]
pub struct Runner {
    pub jobs: Arc<Jobs>,
    pub registry: Arc<CapabilityRegistry>,
    pub changesets: ChangeSetService,
}

impl Runner {
    /// Run jobs until aborted: from JetStream when configured, and from the
    /// poll. Aborting the task stops the jobs in flight too (their leases run
    /// out and another worker takes them over).
    pub fn spawn(self) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move { self.run().await })
    }

    async fn run(self) {
        use futures_util::StreamExt;
        let settings = self.jobs.settings.clone();
        let slots = Arc::new(tokio::sync::Semaphore::new(settings.concurrency.max(1)));
        let mut running = tokio::task::JoinSet::new();
        let mut tick = tokio::time::interval(settings.poll_interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut messages: Option<jetstream::consumer::pull::Stream> = None;
        let mut retry_bus = tokio::time::Instant::now();
        let mut purge = tokio::time::interval(PURGE_INTERVAL);
        purge.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            if messages.is_none()
                && tokio::time::Instant::now() >= retry_bus
                && let Some(bus) = &self.jobs.bus
            {
                match bus.messages().await {
                    Ok(m) => messages = Some(m),
                    Err(e) => {
                        tracing::debug!(error = %e, "job queue unavailable; polling only");
                        retry_bus = tokio::time::Instant::now() + Duration::from_secs(5);
                    }
                }
            }
            let next = async {
                match messages.as_mut() {
                    Some(m) => m.next().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                m = next => match m {
                    Some(Ok(msg)) => {
                        let Ok(permit) = slots.clone().acquire_owned().await else { return };
                        let id = std::str::from_utf8(&msg.payload)
                            .ok()
                            .and_then(|s| Uuid::parse_str(s).ok());
                        let this = self.clone();
                        running.spawn(async move {
                            let _permit = permit;
                            match id {
                                Some(id) => this.claim_and_run(Some(id), Some(msg)).await,
                                None => {
                                    let _ = msg.ack().await;
                                }
                            }
                        });
                    }
                    Some(Err(e)) => {
                        tracing::debug!(error = %e, "job queue error; reconnecting");
                        messages = None;
                    }
                    None => messages = None,
                },
                _ = tick.tick() => {
                    // Whatever nobody holds: new jobs NATS did not deliver,
                    // jobs whose worker died.
                    while let Ok(permit) = slots.clone().try_acquire_owned() {
                        match self.jobs.claim(None).await {
                            Ok(Some(job)) => {
                                let this = self.clone();
                                running.spawn(async move {
                                    let _permit = permit;
                                    this.run_claimed(job, None).await;
                                });
                            }
                            Ok(None) => break,
                            Err(e) => {
                                tracing::warn!(error = %e, "claiming a job failed");
                                break;
                            }
                        }
                    }
                }
                _ = purge.tick() => match self.jobs.db.purge_jobs().await {
                    Ok(0) => {}
                    Ok(n) => tracing::debug!(deleted = n, "jobs past their retention deleted"),
                    Err(e) => tracing::debug!(error = %e, "purging old jobs failed"),
                },
                Some(_) = running.join_next(), if !running.is_empty() => {}
            }
        }
    }

    async fn claim_and_run(&self, id: Option<Uuid>, msg: Option<jetstream::Message>) {
        match self.jobs.claim(id).await {
            Ok(Some(job)) => self.run_claimed(job, msg).await,
            // Finished, or another worker holds it: if that one dies, the
            // poll takes the job over.
            Ok(None) => {
                if let Some(m) = msg {
                    let _ = m.ack().await;
                }
            }
            Err(e) => tracing::warn!(error = %e, "claiming a job failed"),
        }
    }

    /// Run one claimed attempt to its end.
    pub async fn run_claimed(&self, job: Job, msg: Option<jetstream::Message>) {
        let (id, attempt) = (job.id, job.attempts);
        let ack = |msg: Option<jetstream::Message>| async move {
            if let Some(m) = msg {
                let _ = m.ack().await;
            }
        };
        if attempt > job.max_attempts {
            let why = format!(
                "the job was started {} times and its worker stopped every time",
                job.max_attempts
            );
            self.finish(id, attempt, Finish::Failed(why)).await;
            return ack(msg).await;
        }
        if job.cancel_requested {
            self.finish(id, attempt, Finish::Cancelled).await;
            return ack(msg).await;
        }
        // Keep the lease (and the JetStream message) while the job runs.
        let msg = msg.map(Arc::new);
        let heartbeat = {
            let (jobs, msg) = (self.jobs.clone(), msg.clone());
            let every = (self.jobs.settings.lease / 3).max(Duration::from_millis(100));
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(every).await;
                    match jobs.renew(id, attempt).await {
                        Ok(true) => {}
                        Ok(false) => return,
                        Err(e) => {
                            tracing::warn!(job = %id, error = %e, "renewing a job lease failed")
                        }
                    }
                    if let Some(m) = &msg {
                        let _ = m.ack_with(jetstream::AckKind::Progress).await;
                    }
                }
            })
        };
        let outcome = {
            let this = self.clone();
            let job = job.clone();
            // In its own task: a panic fails the job instead of the worker.
            tokio::spawn(async move { this.execute(&job).await }).await
        };
        if self.jobs.settings.fail_after_propose && attempt == 1 {
            heartbeat.abort();
            tracing::warn!(job = %id, "fault injection: the worker stops after proposing");
            return;
        }
        heartbeat.abort();
        let how = match outcome {
            Ok(r) => Finish::Completed(r),
            Err(e) => {
                tracing::error!(job = %id, error = %e, "a job panicked");
                Finish::Failed("internal error while running the job".into())
            }
        };
        self.finish(id, attempt, how).await;
        if let Some(m) = msg {
            let _ = m.ack().await;
        }
    }

    async fn finish(&self, id: Uuid, attempt: i32, how: Finish) {
        match self.jobs.finish(id, attempt, how).await {
            Ok(true) => tracing::info!(job = %id, attempt, "job finished"),
            Ok(false) => {
                tracing::warn!(job = %id, attempt, "job was taken over before it finished")
            }
            Err(e) => tracing::warn!(job = %id, error = %e, "recording the end of a job failed"),
        }
    }

    /// The capability's work, as the caller who started the job.
    async fn execute(&self, job: &Job) -> std::result::Result<Value, ToolError> {
        let who = match self.changesets.author_accountability(&job.author).await {
            Ok(w) => w,
            Err(e) => {
                return Err(crate::mcp::tool_error_of(crate::error::ApiError::from(e)).await);
            }
        };
        self.registry
            .run_job(&who, job.id, &job.capability, job.input.clone())
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn settings() {
        assert_eq!(
            JobSettings::from_lookup(&lookup(&[])).unwrap(),
            JobSettings::default()
        );
        let s = JobSettings::from_lookup(&lookup(&[
            ("CONTENTERA_JOBS_LEASE_SECS", "5"),
            ("CONTENTERA_JOBS_POLL_MS", "200"),
            ("CONTENTERA_JOBS_CONCURRENCY", "4"),
            ("CONTENTERA_JOBS_MAX_ATTEMPTS", "2"),
            ("CONTENTERA_JOBS_RETENTION_HOURS", "1"),
            ("CONTENTERA_NATS_JOBS_STREAM", "SITE_A_JOBS"),
            ("CONTENTERA_NATS_JOBS_SUBJECT", "site-a.jobs"),
        ]))
        .unwrap();
        assert_eq!(s.lease, Duration::from_secs(5));
        assert_eq!(s.poll_interval, Duration::from_millis(200));
        assert_eq!((s.concurrency, s.max_attempts), (4, 2));
        assert_eq!(s.retention, Duration::from_secs(3600));
        assert_eq!(
            (s.stream.as_str(), s.subject.as_str()),
            ("SITE_A_JOBS", "site-a.jobs")
        );
        for (k, v) in [
            ("CONTENTERA_JOBS_LEASE_SECS", "0"),
            ("CONTENTERA_JOBS_CONCURRENCY", "x"),
            ("CONTENTERA_NATS_JOBS_STREAM", "a.b"),
            ("CONTENTERA_NATS_JOBS_SUBJECT", "a.>"),
        ] {
            assert!(
                JobSettings::from_lookup(&lookup(&[(k, v)])).is_err(),
                "{k}={v}"
            );
        }
    }
}
