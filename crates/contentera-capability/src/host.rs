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

use contentera_auth::Accountability;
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
}

fn change_sets_unsupported() -> ToolError {
    ToolError::not_supported("this server does not accept change sets")
}
