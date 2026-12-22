//! The seam between the capability framework and the server: everything a
//! capability needs from the single enforcement point (ADR-003) and from the
//! change set service (ADR-012).
//!
//! `contentera-server` implements [`Host`] on top of its `Enforcer`, so a
//! capability call goes through exactly the same permission resolution,
//! scope building and SQL compilation as a REST request. This crate never
//! talks to the database and contains no authorisation logic.
//!
//! [`Reads`] is the read-only part. Providers only ever get a `&dyn Reads`
//! (in [`crate::InvokeCx`]): they cannot write. Writes come back from a
//! provider as change set operations, and only the registry hands them to
//! [`Host::propose`].

use std::sync::Arc;

use contentera_auth::{Accountability, Action, CapabilityScope};
use contentera_changeset::ChangeOp;
use contentera_query::{Filter, Output, SortSpec};
use contentera_schema::SchemaSnapshot;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::ToolError;

/// Parameters of a read, already parsed (same shape as the REST adapter's).
#[derive(Debug, Default, Clone)]
pub struct ReadParams {
    /// `None` = every readable field.
    pub fields: Option<Vec<String>>,
    pub filter: Option<Filter>,
    pub sort: Vec<SortSpec>,
    pub limit: Option<u32>,
    pub offset: u64,
    pub total_count: bool,
    /// Related items to embed, by relation name or dotted path, as REST's
    /// `expand` (ADR-019). Dotted `fields` embed too.
    pub expand: Option<Vec<String>>,
}

/// What a caller may do with one collection, as the enforcement point
/// resolves it (for tailoring the catalogue; every call is checked again).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    /// The action is not allowed at all.
    Denied,
    Allowed {
        /// The fields the action may read or write (`None` = all).
        fields: Option<Vec<String>>,
        /// Fields the server sets itself (permission presets): not writable.
        presets: Vec<String>,
    },
}

impl Access {
    pub fn all() -> Self {
        Access::Allowed {
            fields: None,
            presets: Vec::new(),
        }
    }

    /// May `field` be used?
    pub fn allows(&self, field: &str) -> bool {
        match self {
            Access::Denied => false,
            Access::Allowed { fields, presets } => {
                !presets.iter().any(|p| p == field)
                    && fields.as_ref().is_none_or(|f| f.iter().any(|x| x == field))
            }
        }
    }
}

/// One `capability.invoke` entry for the activity log.
#[derive(Debug, Clone, PartialEq)]
pub struct InvokeRecord {
    pub capability: String,
    /// The schema version of the catalogue.
    pub catalogue_version: i64,
    /// The arguments, large values replaced by their size.
    pub arguments: Value,
    /// `ok`, the error code, or `change_set` for a proposal.
    pub outcome: String,
    /// The change set a proposal created.
    pub change_set: Option<Uuid>,
    pub read_only: bool,
    pub duration_ms: u64,
    pub result_bytes: usize,
}

/// A job to store, as the registry hands it to [`Host::start_job`].
#[derive(Debug, Clone, PartialEq)]
pub struct JobRequest {
    /// The capability (an [`crate::Effect::Job`] one).
    pub capability: String,
    pub title: String,
    /// What [`crate::CapabilityProvider::run_job`] gets.
    pub input: Value,
    /// The schema version of the caller's catalogue when it started.
    pub catalogue_version: i64,
}

/// Where a job is (the MCP tasks extension's statuses).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    /// Waiting for a worker or running.
    Working,
    /// Done: [`JobState::result`] or [`JobState::error`] holds the outcome.
    Completed,
    /// The job could not be run (its workers kept dying, or an internal
    /// error): [`JobState::failure`] says why.
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Working => "working",
            JobStatus::Completed => "completed",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "working" => JobStatus::Working,
            "completed" => JobStatus::Completed,
            "failed" => JobStatus::Failed,
            "cancelled" => JobStatus::Cancelled,
            _ => return None,
        })
    }

    pub fn is_terminal(self) -> bool {
        self != JobStatus::Working
    }
}

/// One job as its caller may see it.
#[derive(Debug, Clone, PartialEq)]
pub struct JobState {
    /// The task id: unguessable (a random UUID).
    pub id: Uuid,
    pub capability: String,
    pub title: String,
    pub status: JobStatus,
    pub status_message: Option<String>,
    /// RFC 3339.
    pub created_at: String,
    pub updated_at: String,
    /// How long after its creation the job is kept (`None`: forever).
    pub ttl_ms: Option<u64>,
    /// Suggested polling interval.
    pub poll_interval_ms: u64,
    /// The result of a completed job.
    pub result: Option<Value>,
    /// The tool error of a completed job that did not succeed (the result
    /// of the call is an error, as a direct call would be).
    pub error: Option<ToolError>,
    /// Why a failed job failed.
    pub failure: Option<String>,
}

impl JobState {
    /// The task as JSON in the tasks extension's shape (`taskId`, `status`,
    /// camelCase timestamps), plus the outcome when there is one.
    pub fn to_json(&self) -> Value {
        let mut v = serde_json::json!({
            "taskId": self.id,
            "status": self.status,
            "capability": self.capability,
            "title": self.title,
            "createdAt": self.created_at,
            "lastUpdatedAt": self.updated_at,
            "ttlMs": self.ttl_ms,
            "pollIntervalMs": self.poll_interval_ms,
        });
        if let Some(m) = &self.status_message {
            v["statusMessage"] = Value::String(m.clone());
        }
        if let Some(r) = &self.result {
            v["result"] = r.clone();
        }
        if let Some(e) = &self.error {
            v["error"] = e.to_json()["error"].clone();
        }
        if let Some(f) = &self.failure {
            v["failure"] = Value::String(f.clone());
        }
        v
    }
}

/// Read-only access to the enforcement point.
#[async_trait::async_trait]
pub trait Reads: Send + Sync + 'static {
    /// The node's current schema snapshot.
    fn snapshot(&self) -> Arc<SchemaSnapshot>;

    /// A number that changes whenever stored permissions change (the policy
    /// version). Part of the catalogue cache key.
    fn policy_version(&self) -> u64 {
        0
    }

    /// The fields the caller may read in `collection` (`None` = all), or the
    /// error a read of the collection would fail with (`forbidden`,
    /// `unauthenticated`). Used to describe only what the caller can see.
    async fn readable_fields(
        &self,
        who: &Accountability,
        collection: &str,
    ) -> Result<Option<Vec<String>>, ToolError>;

    /// A read through the enforcement point.
    async fn read(
        &self,
        who: &Accountability,
        collection: &str,
        params: ReadParams,
    ) -> Result<Output, ToolError>;

    /// What `who` may do with `collection` (sync: used to tailor the
    /// catalogue). The default allows everything.
    fn access(&self, _who: &Accountability, _collection: &str, _action: Action) -> Access {
        Access::all()
    }

    /// A REST `GET` (path and query) answered exactly as the REST API would
    /// answer `who`: same handler, same checks, same body. Used for the
    /// reads of administrative resources.
    async fn rest_get(&self, _who: &Accountability, _path: &str) -> Result<Value, ToolError> {
        Err(ToolError::not_supported("this server has no REST reads"))
    }

    /// One job `who` started (an administrator sees every job), or
    /// `not_found`.
    async fn get_job(&self, _who: &Accountability, _id: Uuid) -> Result<JobState, ToolError> {
        Err(jobs_unsupported())
    }

    /// One change set `who` may see, or `not_found`.
    async fn get_change_set(&self, _who: &Accountability, _id: Uuid) -> Result<Value, ToolError> {
        Err(change_sets_unsupported())
    }

    /// The change sets `who` may see, newest first.
    async fn list_change_sets(
        &self,
        _who: &Accountability,
        _status: Option<String>,
        _limit: u32,
    ) -> Result<Value, ToolError> {
        Err(change_sets_unsupported())
    }
}

/// The whole seam: reads plus the steps only the registry takes.
#[async_trait::async_trait]
pub trait Host: Reads {
    /// Called once before every capability call of a caller: a host with
    /// daily budgets counts the call here and refuses it (`Err`) when the
    /// budget is spent. The default allows everything.
    async fn before_tool(&self, _who: &Accountability, _tool: &str) -> Result<(), ToolError> {
        Ok(())
    }

    /// Submit a change set as `who` (ADR-012). The host stores, plans and
    /// decides it, and applies it only when the decision allows it for this
    /// author. Returns the result to show the agent (id, status, decision,
    /// plan preview). Hosts without change sets answer `not_supported`.
    async fn propose(
        &self,
        _who: &Accountability,
        _title: String,
        _reason: String,
        _ops: Vec<ChangeOp>,
    ) -> Result<Value, ToolError> {
        Err(change_sets_unsupported())
    }

    /// Store a job for `who` and hand it to the workers. Answers only once
    /// the job is stored, so that [`Reads::get_job`] finds it on every node.
    async fn start_job(
        &self,
        _who: &Accountability,
        _job: JobRequest,
    ) -> Result<JobState, ToolError> {
        Err(jobs_unsupported())
    }

    /// Ask a job of `who` to stop (cooperative: a job that already proposed
    /// its changes finishes). Answers the job as it is now.
    async fn cancel_job(&self, _who: &Accountability, _id: Uuid) -> Result<JobState, ToolError> {
        Err(jobs_unsupported())
    }

    /// Like [`Host::propose`], for a job, with the change set id fixed by
    /// the job ([`crate::job_change_set_id`]): when a set with that id
    /// exists already (the job ran before, and its worker died), the host
    /// answers that set, applying it first if it may apply and has not yet,
    /// instead of proposing it again. Budgets were counted when the job
    /// started.
    async fn propose_for_job(
        &self,
        _who: &Accountability,
        _id: Uuid,
        _title: String,
        _reason: String,
        _ops: Vec<ChangeOp>,
    ) -> Result<Value, ToolError> {
        Err(change_sets_unsupported())
    }

    /// The capability scope of the caller (agents), if it has one.
    async fn capability_scope(
        &self,
        _who: &Accountability,
    ) -> Result<Option<CapabilityScope>, ToolError> {
        Ok(None)
    }

    /// Record one `capability.invoke` entry. Never fails the call.
    async fn record_invoke(&self, _who: &Accountability, _entry: InvokeRecord) {}
}

fn jobs_unsupported() -> ToolError {
    ToolError::not_supported("this server does not run jobs")
}

fn change_sets_unsupported() -> ToolError {
    ToolError::not_supported("this server does not accept change sets")
}
