//! Our own PostgreSQL behind the contract.

use std::{collections::HashMap, sync::LazyLock, time::Instant};

use crate::idempotency;
use async_trait::async_trait;
use contentera_audit::versions::DraftVersion;
use contentera_db::PoolSettings;
use contentera_flex::FlexStore;
use contentera_query::{Output, QueryError};
use contentera_schema::SchemaSnapshot;
use sqlx::{PgPool, Postgres, Transaction};
use tracing::warn;
use uuid::Uuid;

use crate::{
    Abilities, Connector, Health, LogError, ReadRequest, SaveError, SavePackage, Saved,
    backend::Backend, hybrid, save, versions,
};

type Tx = Transaction<'static, Postgres>;

/// Our own collections: the typed tables of the main database, and the flex
/// database when there is one.
#[derive(Clone)]
pub struct PostgresConnector {
    pub(crate) pool: PgPool,
    pub(crate) flex: Option<FlexStore>,
}

impl PostgresConnector {
    pub fn new(pool: PgPool) -> Self {
        PostgresConnector { pool, flex: None }
    }

    /// Connect to the database at `url`.
    pub async fn connect(url: &str, settings: PoolSettings) -> contentera_core::Result<Self> {
        Ok(Self::new(contentera_db::connect_with(url, settings).await?))
    }

    /// [`Self::connect`] for a pool that may never be needed.
    pub fn lazy(url: &str, settings: PoolSettings) -> contentera_core::Result<Self> {
        Ok(Self::new(contentera_db::connect_lazy(url, settings)?))
    }

    /// Create or upgrade the tables of the CMS itself. Safe to call again
    /// and from several copies of the server at once.
    pub async fn migrate(&self) -> contentera_core::Result<()> {
        contentera_db::run_migrations(&self.pool).await?;
        crate::log::migrate(&self.pool).await?;
        crate::accounts::migrate(&self.pool).await?;
        crate::change_sets::migrate(&self.pool).await?;
        Ok(())
    }

    /// Give every connection back. No new one is handed out from the moment
    /// this is called; the future ends when the last one is back.
    pub fn close(&self) -> impl Future<Output = ()> + '_ {
        let main = self.pool.close();
        let flex = self.flex.as_ref().map(FlexStore::close);
        async move {
            match flex {
                Some(flex) => {
                    tokio::join!(main, flex);
                }
                None => main.await,
            }
        }
    }

    /// Serve flex and hybrid collections from this store.
    pub fn with_flex(mut self, flex: Option<FlexStore>) -> Self {
        self.flex = flex;
        self
    }

    /// For tests that look at the tables.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// The server is stopping, and nothing can be read or written any more.
    pub fn is_closed(&self) -> bool {
        self.pool.is_closed()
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

impl From<PgPool> for PostgresConnector {
    fn from(pool: PgPool) -> Self {
        Self::new(pool)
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
    ) -> Result<HashMap<Uuid, DraftVersion>, LogError> {
        let mut conn = self.pool.acquire().await?;
        versions::get_drafts(&mut conn, collection, ids).await
    }

    /// Everything runs in one transaction; an error drops it, which rolls
    /// everything back.
    async fn save(&self, schema: &SchemaSnapshot, p: SavePackage) -> Result<Saved, SaveError> {
        let backend = self.backend(schema, &p.collection)?;
        // The flex commit comes first and cannot carry the mark of a keyed
        // request, so that is set before (ADR-021). It is also set before
        // this save holds a connection: saves that wait for the same item
        // would otherwise use up the pool the mark needs.
        let early = match &p.claim {
            Some(claim) if backend.commits_flex_first() => idempotency::announce(&self.pool, claim)
                .await?
                .then_some(claim),
            _ => None,
        };
        match self.write(&backend, schema, &p).await {
            Ok((tx, log, saved)) => {
                backend.commit(tx).await?;
                if let Some(log) = log {
                    log.commit().await?;
                }
                Ok(saved)
            }
            Err(e) => {
                // Rolled back: a retry may run the request again.
                if let Some(claim) = early
                    && let Err(e) = idempotency::withdraw(&self.pool, claim).await
                {
                    warn!(error = %e, "a refused save still counts as possibly done");
                }
                Err(e)
            }
        }
    }
}

impl PostgresConnector {
    /// Everything of a save but its commit. The second transaction is the
    /// log's, when the items are in another database: a failed write then
    /// leaves no log, and only a connection lost between the two commits can
    /// lose a log entry.
    async fn write(
        &self,
        backend: &Backend,
        schema: &SchemaSnapshot,
        p: &SavePackage,
    ) -> Result<(Tx, Option<Tx>, Saved), SaveError> {
        let mut tx = backend.begin(&self.pool, schema, &p.collection).await?;
        let (saved, entries) = save::apply(backend, &mut tx, schema, p).await?;
        let mut log = match backend {
            Backend::Flex(_) if !entries.is_empty() => Some(self.pool.begin().await?),
            _ => None,
        };
        let on = log.as_mut().unwrap_or(&mut tx);
        save::record(on, p.claim.as_ref(), entries).await?;
        Ok((tx, log, saved))
    }
}
