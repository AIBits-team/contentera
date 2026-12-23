//! Database Connect (ADR-036): the one way to read and save items, whatever
//! database they live in.
//!
//! * [`Connector`]: what a database has to offer. [`PostgresConnector`] is
//!   the first one and serves our own PostgreSQL.
//! * [`Connect`]: what the rest of the server talks to. It refuses what a
//!   connector did not declare in its [`Abilities`] with `not_supported`, so
//!   nothing is ever emulated by reading a whole table.
//! * [`SavePackage`]: a whole save as data. The checks, the write and its
//!   activity entry succeed or fail together, and no transaction is open
//!   between two calls.
//!
//! Permissions are decided by the enforcement point (ADR-003). It puts the
//! decision into the request; a connector only applies it.

mod abilities;
pub mod activity;
mod postgres;

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use contentera_audit::AuditError;
use contentera_db::idempotency::{Claim, MarkError};
use contentera_query::{Filter, Operation, Output, QueryError, ReadOp, Scope, VarContext};
use contentera_schema::SchemaSnapshot;

pub use abilities::{Abilities, Operator};
pub use activity::ActivityNote;
pub use postgres::{PostgresConnector, check_visible};

/// One read with the caller's limits.
#[derive(Debug, Clone)]
pub struct ReadRequest {
    pub op: ReadOp,
    pub scope: Scope,
    pub vars: VarContext,
}

/// One save: a single create, update or delete with everything that has to
/// hold for it. Plain data, so that it can travel to another process.
#[derive(Debug, Clone)]
pub struct SavePackage {
    pub op: Operation,
    /// The caller's permission. Rows that a create or update wrote must still
    /// match `scope.filter`.
    pub scope: Scope,
    pub vars: VarContext,
    /// Items that must exist and be visible to the caller before the write.
    pub references: Vec<VisibleItems>,
    /// A rule every created or updated row must satisfy.
    pub validation: Option<Filter>,
    /// The entry in the activity log, one per written item.
    pub activity: ActivityNote,
    /// The idempotency key's claim (ADR-021): it is marked with the write, and
    /// the save fails when a retry has taken it over.
    pub claim: Option<Claim>,
}

/// Items of `collection` that the caller refers to and must be able to see.
#[derive(Debug, Clone, PartialEq)]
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
#[derive(Debug, thiserror::Error)]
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
    #[error("activity log: {0}")]
    Activity(#[from] AuditError),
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
            MarkError::Database(d) => d.into(),
        }
    }
}

/// How a database is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    /// Run the package as a whole. The rows are those the write touched, with
    /// the fields the caller may read.
    async fn save(
        &self,
        schema: &SchemaSnapshot,
        package: SavePackage,
    ) -> Result<Output, SaveError>;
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

    pub async fn save(
        &self,
        schema: &SchemaSnapshot,
        package: SavePackage,
    ) -> Result<Output, SaveError> {
        self.main.abilities().check_save(&package)?;
        self.main.save(schema, package).await
    }
}
