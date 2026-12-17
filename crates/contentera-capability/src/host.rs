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

fn change_sets_unsupported() -> ToolError {
    ToolError::not_supported("this server does not accept change sets")
}
