//! Revisions and the append-only activity log of Contentera (ADR-009).
//!
//! What is recorded and what it means. `contentera-connect` stores it.
//!
//! * [`ActivityRecord`], [`RevisionRecord`]: what a change adds to the log.
//! * [`Activity`], [`Revision`], [`ActivityFilter`]: what is read back.
//! * [`delta()`], [`pick`]: what changed between two states of an item.
//! * [`versions`]: pending draft versions of published items (ADR-017).
//! * [`Actor`]: who acted, independent of `contentera-auth`'s request types.
//!
//! The crate never decides permissions: callers (the server's routes) do.

mod delta;
mod error;
mod model;
pub mod versions;

pub use delta::{delta, pick};
pub use error::{InvalidRecord, Result};
pub use model::{
    Activity, ActivityFilter, ActivityRecord, Actor, ActorKind, DEFAULT_PAGE, MAX_PAGE, Page,
    Recorded, Revision, RevisionRecord, SCHEMA_COLLECTION, actions, valid_action,
};
