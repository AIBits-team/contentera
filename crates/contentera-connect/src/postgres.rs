//! Our own PostgreSQL behind the contract.

use std::{collections::HashMap, sync::LazyLock, time::Instant};

use async_trait::async_trait;
use contentera_audit::{
    AuditError, AuditService,
    versions::{self, DraftVersion},
};
use contentera_db::idempotency;
use contentera_flex::FlexStore;
use contentera_query::{Output, QueryError};
use contentera_schema::SchemaSnapshot;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    Abilities, Connector, Health, ReadRequest, SaveError, SavePackage, Saved, backend::Backend,
    hybrid, save,
};

/// Our own collections: the typed tables of the main database, and the flex
/// database when there is one.
#[derive(Clone)]
pub struct PostgresConnector {
    pub(crate) pool: PgPool,
    pub(crate) audit: AuditService,
    pub(crate) flex: Option<FlexStore>,
}

impl PostgresConnector {
    pub fn new(pool: PgPool) -> Self {
        PostgresConnector {
            audit: AuditService::new(pool.clone()),
            pool,
            flex: None,
        }
    }

    /// Serve flex and hybrid collections from this store.
    pub fn with_flex(mut self, flex: Option<FlexStore>) -> Self {
        self.flex = flex;
        self
    }

    pub(crate) fn backend(
        &self,
        schema: &SchemaSnapshot,
        collection: &str,
    ) -> Result<Backend, QueryError> {
        Backend::of(&self.pool, self.flex.as_ref(), schema, collection)
    }

    /// Replay the flex part of committed writes whose flex commit was lost
    /// (ADR-023); returns how many items were repaired.
    pub async fn repair(&self, schema: &SchemaSnapshot) -> Result<u64, QueryError> {
        match &self.flex {
            Some(flex) => hybrid::repair(&self.pool, flex, schema, None).await,
            None => Ok(0),
        }
    }
}

#[async_trait]
impl Connector for PostgresConnector {
    fn abilities(&self) -> &Abilities {
        static ALL: LazyLock<Abilities> = LazyLock::new(Abilities::all);
        &ALL
    }

    async fn health(&self) -> Result<Health, QueryError> {
        let start = Instant::now();
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(Health {
            latency: start.elapsed(),
            connections: self.pool.size(),
            idle: u32::try_from(self.pool.num_idle()).unwrap_or(u32::MAX),
        })
    }

    async fn read(&self, schema: &SchemaSnapshot, r: ReadRequest) -> Result<Output, QueryError> {
        self.backend(schema, &r.op.collection)?
            .read(&self.pool, schema, r.op, r.scope, r.vars)
            .await
    }

    async fn pending(
        &self,
        collection: &str,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, DraftVersion>, AuditError> {
        let mut conn = self.pool.acquire().await?;
        versions::get_drafts(&mut conn, collection, ids).await
    }

    /// Everything runs in one transaction; an error drops it, which rolls
    /// everything back.
    async fn save(&self, schema: &SchemaSnapshot, p: SavePackage) -> Result<Saved, SaveError> {
        let backend = self.backend(schema, &p.collection)?;
        let claim = p.claim.as_ref();
        let mut tx = backend.begin(&self.pool, schema, &p.collection).await?;
        let (saved, entries) = save::apply(&backend, &mut tx, schema, &p).await?;
        if matches!(backend, Backend::Flex(_)) && !entries.is_empty() {
            // The items are in another database than the log. The log rows are
            // written (uncommitted) first, the flex write commits, then the
            // log: a failed write leaves no log; only a lost connection
            // between the two commits can lose a log entry. The flex commit
            // cannot carry a keyed request's marker, so that is set
            // (committed) before (ADR-021).
            if let Some(claim) = claim {
                idempotency::mark_possible_for(&self.pool, claim).await?;
            }
            let mut log = self.pool.begin().await?;
            save::record(&self.audit, &mut log, claim, entries).await?;
            tx.commit().await?;
            log.commit().await?;
        } else {
            // The main part commits with the log, in one transaction.
            save::record(&self.audit, &mut tx, claim, entries).await?;
            backend.commit(tx, claim).await?;
        }
        Ok(saved)
    }
}
