//! Change sets: agents (and people) never write directly. Every write becomes
//! a change set: a list of operations (schema, item, permission, publish)
//! that is
//!
//! 1. **proposed** and stored ([`ChangeSetService::propose`]),
//! 2. **planned** by a dry run with the author's permissions: planner class,
//!    affected rows, permission verdict and failures per operation
//!    ([`PlanReport`]),
//! 3. **decided** by a pure policy over the plan and the author's autonomy
//!    level ([`decide`]); destructive steps and permission changes always
//!    need a person,
//! 4. **applied** in ONE transaction, checked against the schema version it
//!    was planned on, with the author's (not the approver's) scope, capturing
//!    the before-state as an inverse per operation,
//! 5. **undone** by applying the inverses as a new change set.
//!
//! Operations of other domains (settings, persisted queries, roles) are
//! `ChangeOp::Ext`, run by the [`OpHandler`] of their domain.
//!
//! Item writes go through the enforcement point via the [`ItemGate`] trait
//! (implemented by `contentera-server`); schema operations through
//! `contentera_schema::SchemaService::apply_in`. See ADR-012 and
//! `docs/change-sets.md`.

mod error;
mod exec;
mod ext;
mod gate;
mod migrate;
mod model;
mod op;
mod plan;
mod service;

pub use contentera_auth::AutonomyLevel;
pub use error::{ChangeSetError, GateError, Result};
pub use exec::MAX_INVERSE_ROWS;
pub use exec::{insert_row, read_typed_row};
pub use ext::{
    ExtApplied, ExtCx, ExtPlan, OpHandler, OpHandlers, invalid as invalid_ext,
    payload as ext_payload,
};
pub use gate::{Event, ItemGate, ItemWrite, NoStores, Stores};
pub use migrate::{STEPS as MIGRATION_STEPS, Step as MigrationStep, checksum, migrate};
pub use model::{Author, AuthorKind, ChangeSet, Proposal, Proposed, Status, StoredOp};
pub use op::{ChangeOp, CollectionPatchJson, FieldPatchJson, OpKind, SchemaOp};
pub use plan::{Decision, OpPlan, PermissionVerdict, PlanReport, StepPreview, decide};
pub use service::{
    Abilities, Ability, ChangeSetService, ListFilter, MAX_OPS, MAX_REASON_CHARS, MAX_TITLE_CHARS,
    MAX_UNDO_OPS, abilities, check_approval, is_author, level_of,
};
