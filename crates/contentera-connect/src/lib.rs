//! Database Connect (ADR-036): the one way to the data and its schema,
//! whatever database they live in.
//!
//! * [`Connector`]: what a database has to offer. [`PostgresConnector`] is
//!   the first one and serves our own collections: typed, flex and hybrid.
//! * [`Connect`]: what the rest of the server talks to. It refuses what a
//!   connector did not declare in its [`Abilities`] with `not_supported`, so
//!   nothing is ever emulated by reading a whole table.
//! * [`SavePackage`]: a whole save as data. The checks, the write and its
//!   activity entry succeed or fail together, and no transaction is open
//!   between two calls.
//! * [`Session`]: the open transaction of a change set, whose writes commit
//!   together with its schema and permission changes.
//! * [`SchemaService`]: stores the definitions of the collections and applies
//!   changes to them, in the main database and in the flex one.
//!
//! Permissions are decided by the enforcement point (ADR-003). It puts the
//! decision into the request; a connector only applies it.

mod abilities;
pub mod accounts;
pub mod activity;
pub mod ai;
mod backend;
pub mod backup;
pub mod change_sets;
mod config;
mod database;
mod drafts;
pub mod hybrid;
pub mod idempotency;
mod jobs;
mod lead;
pub mod log;
mod migrations;
pub mod monitoring;
pub mod omni;
mod outbox;
mod postgres;
mod remote;
pub mod save;
pub mod schema;
mod session;
mod signals;
mod versions;
mod wire;

use std::{collections::HashMap, sync::Arc, time::Duration};

use async_trait::async_trait;
use contentera_audit::{Actor, versions::DraftVersion};
use contentera_query::{
    Filter, ItemKey, Operation, Output, QueryError, ReadOp, Record, Scope, Target, VarContext,
};
use contentera_schema::SchemaSnapshot;
use uuid::Uuid;

use idempotency::{Claim, MarkError};

pub use abilities::{Abilities, Operator};
pub use activity::ActivityNote;
pub use config::PersistedQuery;
pub use contentera_db::PoolSettings;
pub use database::{ActivityLog, Database, EventBatch, Lead, MonitoringPass, Session};
pub use jobs::{JobEnd, JobRow, NewJobRow};
pub use lead::Duty;
pub use log::LogError;
pub use migrations::Step;
pub use outbox::WaitingEvent;
pub use postgres::PostgresConnector;
pub use remote::{
    ServiceToken,
    client::Service,
    server::{Certificate, Host},
};
pub use schema::{FlexHook, HookFuture, SchemaNote, SchemaService, flex::FlexRuntime};
pub use signals::Signals;

/// One read with the caller's limits.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReadRequest {
    pub op: ReadOp,
    pub scope: Scope,
    pub vars: VarContext,
}

/// One save with everything that has to hold for it. Plain data, so that it
/// can travel to another process.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SavePackage {
    pub collection: String,
    pub write: Write,
    /// The caller's permission. Rows that a create or update wrote must still
    /// match `scope.filter`.
    pub scope: Scope,
    pub vars: VarContext,
    /// Items that must exist and be visible to the caller before the write.
    pub references: Vec<VisibleItems>,
    /// A rule every created or updated row must satisfy.
    pub validation: Option<Filter>,
    /// Who the activity log names. Every changed item gets an entry.
    pub by: Author,
    /// The idempotency key's claim (ADR-021): it is marked with the write, and
    /// the save fails when a retry has taken it over.
    pub claim: Option<Claim>,
}

/// What a save does. An `expected` pending version (`0`: none) that is not
/// the current one fails with [`SaveError::VersionConflict`]; it is only for
/// one item. Everything but `Items` needs a collection with a content
/// workflow (ADR-013).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Write {
    /// Create, update or delete. In a collection with a content workflow an
    /// update of a published item becomes its pending version (ADR-017).
    Items {
        op: Operation,
        expected: Option<i64>,
    },
    /// Delete the pending version of an item.
    Discard { key: ItemKey, expected: Option<i64> },
    Publish {
        target: Target,
        expected: Option<i64>,
    },
    /// Back to draft, or to the archive.
    Unpublish { target: Target, archive: bool },
    /// Set or clear `publish_at` and `unpublish_at`.
    Schedule { target: Target, patch: Record },
    /// Publish up to `limit` items that are due at `vars.now`.
    PublishDue { limit: u32 },
    /// Unpublish up to `limit` items that are due at `vars.now`.
    UnpublishDue { limit: u32 },
}

/// The author of a save, as the activity log keeps it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Author {
    pub actor: Actor,
    pub ip: Option<String>,
    /// The change set the save belongs to, if any.
    pub change_set: Option<Uuid>,
}

/// What a save did.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Saved {
    /// The items it changed, with the fields the caller may read. An item
    /// that got a pending version is shown with it.
    pub rows: Vec<Record>,
    /// The pending version that the update of one item saved, or that a
    /// discard deleted.
    pub draft_version: Option<i64>,
}

impl From<Vec<Record>> for Saved {
    fn from(rows: Vec<Record>) -> Self {
        Saved {
            rows,
            draft_version: None,
        }
    }
}

impl From<Output> for Saved {
    fn from(out: Output) -> Self {
        out.rows.into()
    }
}

/// Items of `collection` that the caller refers to and must be able to see.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VisibleItems {
    pub collection: String,
    pub ids: Vec<String>,
    /// The caller's row filter on that collection.
    pub filter: Filter,
    /// The field and relation of the write that hold the ids, for the error.
    pub field: String,
    pub relation: String,
}

/// Why a save did not happen. Nothing of it was kept.
#[derive(Debug, thiserror::Error, serde::Serialize, serde::Deserialize)]
pub enum SaveError {
    #[error(transparent)]
    Query(#[from] QueryError),
    #[error("the written data falls outside the rows the permission covers")]
    OutsideScope,
    #[error("{rows} rows do not satisfy the validation rule")]
    ValidationFailed { rows: u64 },
    /// The idempotency claim belongs to a retry now.
    #[error("the idempotency key was taken over by a retry")]
    Superseded,
    #[error("item not found")]
    NotFound,
    /// Somebody else saved, published or discarded the pending version.
    #[error("pending version {expected} was expected, {current} is current")]
    VersionConflict { expected: i64, current: i64 },
    /// The pending version no longer fits the collection.
    #[error("the pending version of {item} cannot be applied: {cause}")]
    DraftInvalid { item: Uuid, cause: QueryError },
    /// `publish_at` on a published item without a pending version.
    #[error("there is nothing to publish")]
    NothingToPublish,
    #[error("unpublish_at must be after publish_at")]
    ScheduleOrder,
    #[error("activity log: {0}")]
    Activity(#[from] LogError),
    #[error("{0}")]
    Internal(String),
}

impl From<sqlx::Error> for SaveError {
    fn from(e: sqlx::Error) -> Self {
        SaveError::Query(e.into())
    }
}

impl From<MarkError> for SaveError {
    fn from(e: MarkError) -> Self {
        match e {
            MarkError::Superseded => SaveError::Superseded,
            MarkError::Database(d) => SaveError::Query(QueryError::Database(d)),
        }
    }
}

/// How a database is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Health {
    /// Time one trivial statement took, waiting for a connection included.
    pub latency: Duration,
    pub connections: u32,
    pub idle: u32,
}

/// One database. Implementations never widen a request: rows and fields that
/// the [`Scope`] excludes stay excluded.
#[async_trait]
pub trait Connector: Send + Sync {
    /// What this database can do. [`Connect`] refuses everything else.
    fn abilities(&self) -> &Abilities;

    async fn health(&self) -> Result<Health, QueryError>;

    async fn read(
        &self,
        schema: &SchemaSnapshot,
        request: ReadRequest,
    ) -> Result<Output, QueryError>;

    /// The pending versions (ADR-017) of the items `ids`.
    async fn pending(
        &self,
        collection: &str,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, DraftVersion>, LogError>;

    /// Run the package as a whole.
    async fn save(&self, schema: &SchemaSnapshot, package: SavePackage)
    -> Result<Saved, SaveError>;
}

/// The way to the databases of this server. Today that is the main one.
#[derive(Clone)]
pub struct Connect {
    main: Arc<dyn Connector>,
}

impl Connect {
    pub fn new(main: Arc<dyn Connector>) -> Self {
        Connect { main }
    }

    pub async fn health(&self) -> Result<Health, QueryError> {
        self.main.health().await
    }

    pub async fn read(
        &self,
        schema: &SchemaSnapshot,
        request: ReadRequest,
    ) -> Result<Output, QueryError> {
        self.main.abilities().check_read(&request)?;
        self.main.read(schema, request).await
    }

    pub async fn pending(
        &self,
        collection: &str,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, DraftVersion>, LogError> {
        if !self.main.abilities().drafts {
            return Ok(HashMap::new());
        }
        self.main.pending(collection, ids).await
    }

    pub async fn save(
        &self,
        schema: &SchemaSnapshot,
        package: SavePackage,
    ) -> Result<Saved, SaveError> {
        self.main.abilities().check_save(schema, &package)?;
        self.main.save(schema, package).await
    }
}
