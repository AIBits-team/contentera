//! Extension operations (`ChangeOp::Ext`, ADR-020 and ADR-030).
//!
//! A domain outside the content model (settings, GraphQL persisted queries,
//! roles, scheduling) adds writes to change sets without a new variant of
//! [`ChangeOp`]: it registers an [`OpHandler`] for its domain, and its
//! operations travel as `{"kind": "ext", "domain": "...", "op": "...",
//! "payload": {...}}`. The executor asks the handler what an operation is
//! ([`OpHandler::validate`]: its class and a summary), whether the author may
//! do it ([`OpHandler::verdict`]) and runs it on the change set's
//! transaction ([`OpHandler::apply`], which returns the inverse), in dry runs
//! and applies alike. So an extension operation gets the plan, the decision
//! by autonomy level, approval, the activity log and undo of every other
//! operation.

use std::{collections::BTreeMap, sync::Arc};

use async_trait::async_trait;
use contentera_auth::{Accountability, AutonomyLevel};
use contentera_schema::{OpClass, SchemaSnapshot};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{error::GateError, gate::Stores, op::ChangeOp, plan::PermissionVerdict};

/// What an extension operation is, known before it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtPlan {
    /// Its class. `Security` always needs a person who is an administrator.
    pub class: OpClass,
    /// One line for lists and previews.
    pub summary: String,
    /// The lowest autonomy level that applies an `instant` operation without
    /// a person; `None` is `edit`, like an instant schema step. Scheduling a
    /// publication needs `publish`.
    pub min_level: Option<AutonomyLevel>,
}

impl ExtPlan {
    pub fn new(class: OpClass, summary: impl Into<String>) -> Self {
        ExtPlan {
            class,
            summary: summary.into(),
            min_level: None,
        }
    }

    pub fn min_level(mut self, level: AutonomyLevel) -> Self {
        self.min_level = Some(level);
        self
    }
}

/// What running an extension operation did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExtApplied {
    pub affected_rows: u64,
    /// The operations that undo it (`None`: irreversible).
    pub inverse: Option<Vec<ChangeOp>>,
    /// Notes for the plan that do not block it.
    pub warnings: Vec<String>,
}

/// The context of one run of an extension operation.
pub struct ExtCx<'a> {
    /// The author of the change set.
    pub who: &'a Accountability,
    /// The set being applied, `None` in a dry run (which is rolled back).
    pub change_set: Option<Uuid>,
    /// The schema as the run sees it (with the set's earlier schema steps).
    pub snapshot: Arc<SchemaSnapshot>,
    /// The run's other stores (the flex database), for item operations.
    pub stores: &'a dyn Stores,
}

impl ExtCx<'_> {
    pub fn is_dry_run(&self) -> bool {
        self.change_set.is_none()
    }
}

/// A validation error of an extension operation (`400 validation_failed`
/// at propose time, a failing operation in a plan).
pub fn invalid(message: impl Into<String>) -> GateError {
    GateError {
        status: 400,
        code: "validation_failed".into(),
        message: message.into(),
    }
}

/// The writes of one domain, as change set operations.
#[async_trait]
pub trait OpHandler: Send + Sync + 'static {
    /// The `domain` of the operations this handler runs.
    fn domain(&self) -> &'static str;

    /// Check an operation's name and payload, and say what it is. Pure: it
    /// runs when a set is proposed (an error refuses the proposal) and again
    /// in every plan.
    fn validate(&self, op: &str, payload: &Value) -> Result<ExtPlan, GateError>;

    /// Whether `who` may perform the operation. The default is the rule of
    /// schema operations: administrators may; an agent that is not one may
    /// propose it and a person's approval applies it; nobody else.
    fn verdict(&self, who: &Accountability, _op: &str, _payload: &Value) -> PermissionVerdict {
        if who.is_effective_admin() {
            PermissionVerdict::allowed()
        } else if who.is_agent() {
            PermissionVerdict::approver_needed(
                "this change needs an administrator: the author is not one, so the approval \
                 of a person who may approve it applies it",
            )
        } else {
            PermissionVerdict::denied("this change needs an administrator")
        }
    }

    /// Run the operation on `conn`, the change set's open transaction (never
    /// commit it here), and return what undoes it.
    async fn apply(
        &self,
        conn: &mut PgConnection,
        cx: &ExtCx<'_>,
        op: &str,
        payload: &Value,
    ) -> Result<ExtApplied, GateError>;

    /// The change set that ran the operation committed (not called for dry
    /// runs): refresh what this node caches.
    async fn committed(&self, _op: &str, _payload: &Value) {}
}

/// The registered handlers, by domain.
#[derive(Clone, Default)]
pub struct OpHandlers(BTreeMap<&'static str, Arc<dyn OpHandler>>);

impl OpHandlers {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a handler. A second handler for the same domain replaces
    /// the first.
    pub fn with(mut self, handler: Arc<dyn OpHandler>) -> Self {
        self.0.insert(handler.domain(), handler);
        self
    }

    pub fn get(&self, domain: &str) -> Option<&Arc<dyn OpHandler>> {
        self.0.get(domain)
    }

    pub fn domains(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.0.keys().copied()
    }

    /// The handler of `domain` and its view of the operation.
    pub fn validate(
        &self,
        domain: &str,
        op: &str,
        payload: &Value,
    ) -> Result<(&Arc<dyn OpHandler>, ExtPlan), GateError> {
        let h = self.get(domain).ok_or_else(|| {
            invalid(format!(
                "unknown extension domain '{domain}' (this server knows: {})",
                self.domains().collect::<Vec<_>>().join(", ")
            ))
        })?;
        let plan = h.validate(op, payload)?;
        Ok((h, plan))
    }
}

/// Read a payload into a typed struct, as a validation error when it does not fit.
pub fn payload<T: serde::de::DeserializeOwned>(op: &str, payload: &Value) -> Result<T, GateError> {
    serde_json::from_value(payload.clone())
        .map_err(|e| invalid(format!("the payload of '{op}' is not valid: {e}")))
}
