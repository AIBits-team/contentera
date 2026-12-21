//! The seam to the single enforcement point (ADR-003).
//!
//! Item writes of a change set must go through the same permission checks as
//! a REST write, with the AUTHOR's scope, inside the change set's
//! transaction. The enforcement point lives in `contentera-server`
//! (`enforce.rs`), which depends on this crate, so it is reached through this
//! trait: `contentera-server` implements it with its `Enforcer`. This crate never
//! builds a permission scope itself.
//!
//! The same trait is the seam to the activity log (ADR-009): item writes are
//! recorded by the enforcement point with the change set's id, and
//! [`ItemGate::schema_applied`] / [`ItemGate::event`] record schema changes
//! and the change set's own lifecycle on the change set's transaction. Both
//! default to doing nothing, so a gate without a log still works.
//!
//! Items of flex and hybrid collections live (partly) in the flex database,
//! outside the change set's transaction (ADR-023). A run of a change set
//! (a dry run or an apply) therefore gets one [`Stores`] from
//! [`ItemGate::stores`]: the gate keeps its side transactions there, the
//! executor mirrors its savepoints on it, and the service calls
//! [`Stores::prepare`] on the main transaction right before the commit and
//! [`Stores::finish`] after it. The main commit is the commit point.

use std::{any::Any, sync::Arc};

use async_trait::async_trait;
use contentera_auth::{Accountability, Action};
use contentera_query::Record;
use contentera_schema::{Change, ChangeReport, SchemaSnapshot};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::GateError;

/// One item write.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemWrite {
    Create {
        collection: String,
        data: Record,
    },
    Update {
        collection: String,
        key: Uuid,
        data: Record,
    },
    Delete {
        collection: String,
        key: Uuid,
    },
    /// Publish, or unpublish back to `draft`, one item of a collection with a
    /// content workflow (the `publish` permission; ADR-013). Returns no rows
    /// when the item was already in that state.
    Publish {
        collection: String,
        key: Uuid,
        unpublish: bool,
    },
}

/// A step in a change set's life, recorded in the activity log as
/// `change_set.<verb>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    /// Stored and planned (also for undo sets; the summary has `undo_of`).
    Propose,
    /// A person approved it (recorded right before `Apply`).
    Approve,
    /// A person (or the author) rejected it.
    Reject,
    /// It was applied (by approval or auto-apply).
    Apply,
    /// Someone asked to undo it; the summary names the undo set.
    Undo,
}

impl Event {
    /// The activity action (`change_set.propose`, ...).
    pub fn action(self) -> &'static str {
        match self {
            Event::Propose => "change_set.propose",
            Event::Approve => "change_set.approve",
            Event::Reject => "change_set.reject",
            Event::Apply => "change_set.apply",
            Event::Undo => "change_set.undo",
        }
    }
}

/// The stores a run of a change set writes besides its main transaction.
/// Dropping it without [`finish`](Stores::finish) rolls them back.
#[async_trait]
pub trait Stores: Send + Sync {
    /// The concrete type, for the gate that made it.
    fn as_any(&self) -> &dyn Any;

    /// Mirror a savepoint statement of the main transaction: `verb` is
    /// `SAVEPOINT`, `RELEASE SAVEPOINT` or `ROLLBACK TO SAVEPOINT`.
    async fn savepoint(&self, verb: &str, name: &str) -> Result<(), GateError>;

    /// Called on the main transaction right before it commits: record there
    /// what the other stores must become, so a commit lost after the main
    /// one can be replayed.
    async fn prepare(&self, conn: &mut PgConnection) -> Result<(), GateError>;

    /// Called after the main transaction committed: commit the other
    /// stores. A failure here is repaired from what [`prepare`] recorded, so
    /// it is not reported.
    ///
    /// [`prepare`]: Stores::prepare
    async fn finish(&self);
}

/// The stores of a gate that writes the main database only.
pub struct NoStores;

#[async_trait]
impl Stores for NoStores {
    fn as_any(&self) -> &dyn Any {
        self
    }

    async fn savepoint(&self, _verb: &str, _name: &str) -> Result<(), GateError> {
        Ok(())
    }

    async fn prepare(&self, _conn: &mut PgConnection) -> Result<(), GateError> {
        Ok(())
    }

    async fn finish(&self) {}
}

fn not_supported(collection: &str) -> GateError {
    GateError {
        status: 501,
        code: "not_supported".into(),
        message: format!("this server cannot write '{collection}' in a change set"),
    }
}

#[async_trait]
pub trait ItemGate: Send + Sync {
    /// The stores of one run (see [`Stores`]).
    fn stores(&self) -> Arc<dyn Stores> {
        Arc::new(NoStores)
    }

    /// Whether `who` may perform `action` on `collection`, writing `fields`
    /// (empty for deletes). `Err(reason)` when not. Used for the plan's
    /// permission verdicts; the write itself is checked again by [`write`].
    ///
    /// [`write`]: ItemGate::write
    fn check(
        &self,
        who: &Accountability,
        collection: &str,
        action: Action,
        fields: &[String],
    ) -> Result<(), String>;

    /// Perform one write as `who` on `conn` (an open transaction, never
    /// committed here), compiled against `snapshot` (which may contain
    /// uncommitted schema changes of the same transaction), with the
    /// enforcement point's post-write checks. Returns the written rows as the
    /// author may read them (`id` is always present). `change_set` is the set
    /// being applied (`None` in a dry run), for the activity log. Writes of
    /// flex and hybrid collections use `stores` for their flex part.
    #[allow(clippy::too_many_arguments)]
    async fn write(
        &self,
        conn: &mut PgConnection,
        stores: &dyn Stores,
        snapshot: Arc<SchemaSnapshot>,
        who: &Accountability,
        write: ItemWrite,
        change_set: Option<Uuid>,
    ) -> Result<Vec<Record>, GateError>;

    /// The whole item `key` of a flex or hybrid collection (every field,
    /// system columns included; `fields` narrows it), read without any
    /// permission scope after locking it, so it cannot change before the
    /// write that follows. `None` when it does not exist. Typed collections
    /// are read by the executor itself.
    #[allow(clippy::too_many_arguments)]
    async fn read_item(
        &self,
        _conn: &mut PgConnection,
        _stores: &dyn Stores,
        _snapshot: Arc<SchemaSnapshot>,
        collection: &str,
        _key: Uuid,
        _fields: Option<&[String]>,
    ) -> Result<Option<Record>, GateError> {
        Err(not_supported(collection))
    }

    /// Put back a whole item with its system columns (the inverse of a
    /// delete), recorded in the activity log as a create. Typed rows are
    /// inserted by the executor, which then calls this with `inserted`
    /// true (only the log entry is left to do); for flex and hybrid
    /// collections the gate writes the item itself.
    #[allow(clippy::too_many_arguments)]
    async fn restore(
        &self,
        _conn: &mut PgConnection,
        _stores: &dyn Stores,
        _snapshot: Arc<SchemaSnapshot>,
        _who: &Accountability,
        collection: &str,
        _data: &Record,
        inserted: bool,
        _change_set: Option<Uuid>,
    ) -> Result<(), GateError> {
        if inserted {
            Ok(())
        } else {
            Err(not_supported(collection))
        }
    }

    /// A schema operation of change set `change_set` was applied on `conn`
    /// (not called in dry runs). `who` is the author.
    async fn schema_applied(
        &self,
        _conn: &mut PgConnection,
        _who: &Accountability,
        _change_set: Uuid,
        _change: &Change,
        _report: &ChangeReport,
    ) -> Result<(), GateError> {
        Ok(())
    }

    /// Record a lifecycle step of `change_set` on `conn` (the transaction
    /// that makes the step happen). `who` is the actor.
    async fn event(
        &self,
        _conn: &mut PgConnection,
        _who: &Accountability,
        _change_set: Uuid,
        _event: Event,
        _summary: Value,
    ) -> Result<(), GateError> {
        Ok(())
    }
}
