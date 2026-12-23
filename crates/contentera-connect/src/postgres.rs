//! Our own PostgreSQL behind the contract.

use std::{collections::HashMap, sync::LazyLock, time::Instant};

use async_trait::async_trait;
use contentera_audit::{
    AuditError, AuditService,
    versions::{self, DraftVersion},
};
use contentera_query::{Operation, Output, QueryError, execute};
use contentera_schema::SchemaSnapshot;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    Abilities, Connector, Health, ReadRequest, SaveError, SavePackage, Saved,
    save::{self, Tables},
};

/// The typed tables of the main database.
#[derive(Clone)]
pub struct PostgresConnector {
    pool: PgPool,
    audit: AuditService,
}

impl PostgresConnector {
    pub fn new(pool: PgPool) -> Self {
        PostgresConnector {
            audit: AuditService::new(pool.clone()),
            pool,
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
        execute(&self.pool, schema, Operation::Read(r.op), r.scope, r.vars).await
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
        let mut tx = self.pool.begin().await?;
        let (saved, entries) = save::apply(&Tables, &mut tx, schema, &p).await?;
        save::record(&self.audit, &mut tx, p.claim.as_ref(), entries).await?;
        tx.commit().await?;
        Ok(saved)
    }
}
