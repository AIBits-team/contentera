//! Our own PostgreSQL behind the contract.

use std::{collections::HashMap, sync::LazyLock, time::Instant};

use async_trait::async_trait;
use contentera_audit::AuditService;
use contentera_db::idempotency;
use contentera_query::{
    Filter, ItemKey, MAX_BATCH, Operation, Output, QueryError, ReadOp, Record, Scope, VarContext,
    execute, execute_in,
};
use contentera_schema::SchemaSnapshot;
use serde_json::json;
use sqlx::{PgConnection, PgPool};

use crate::{
    Abilities, Connector, Health, ReadRequest, SaveError, SavePackage, VisibleItems, activity,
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

    /// Everything runs in one transaction; an error drops it, which rolls
    /// everything back.
    async fn save(&self, schema: &SchemaSnapshot, p: SavePackage) -> Result<Output, SaveError> {
        let collection = p.op.collection().to_string();
        let deletes = matches!(p.op, Operation::Delete(_));
        let row_filter = p.scope.filter.clone().filter(|f| !f.is_empty());
        let mut tx = self.pool.begin().await?;
        check_visible(&mut tx, schema, &p.references, &p.vars).await?;
        let out = execute_in(&mut tx, schema, p.op, p.scope, p.vars.clone()).await?;
        if out.rows.is_empty() {
            tx.commit().await?;
            return Ok(out);
        }
        let keys = out
            .rows
            .iter()
            .map(|r| r.get("id").and_then(ItemKey::from_json))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| SaveError::Internal("written row without id".into()))?;
        let mut full = HashMap::new();
        if !deletes {
            let written = Written {
                schema,
                collection: &collection,
                keys: &keys,
                vars: &p.vars,
            };
            written
                .check(&mut tx, row_filter, p.validation.as_ref())
                .await?;
            // The revision holds what the caller may not read, too.
            full = written.rows(&mut tx).await?;
        }
        if let Some(claim) = &p.claim {
            idempotency::mark_committed_for(&mut tx, claim).await?;
        }
        let keys = keys.iter().map(ItemKey::to_string).collect();
        activity::record(&self.audit, &mut tx, &p.activity, keys, &full).await?;
        tx.commit().await?;
        Ok(out)
    }
}

/// Fail with `invalid_reference` unless every referenced item exists within
/// its filter. A hidden item is answered like a missing one (ADR-019 B2).
pub async fn check_visible(
    conn: &mut PgConnection,
    schema: &SchemaSnapshot,
    references: &[VisibleItems],
    vars: &VarContext,
) -> Result<(), QueryError> {
    for r in references {
        for chunk in r.ids.chunks(MAX_BATCH) {
            let ids = Filter::from_json(&json!({ "id": { "_in": chunk } }))?;
            let filter = Some(r.filter.clone());
            let found = count(&mut *conn, schema, &r.collection, ids, filter, vars).await?;
            if found != chunk.len() as u64 {
                return Err(QueryError::InvalidReference {
                    field: r.field.clone(),
                    relation: r.relation.clone(),
                    target: r.collection.clone(),
                });
            }
        }
    }
    Ok(())
}

/// The rows a write just wrote, visible to its transaction only.
struct Written<'a> {
    schema: &'a SchemaSnapshot,
    collection: &'a str,
    keys: &'a [ItemKey],
    vars: &'a VarContext,
}

impl Written<'_> {
    /// The rows must still match the permission's row filter and its
    /// validation rule.
    async fn check(
        &self,
        conn: &mut PgConnection,
        row_filter: Option<Filter>,
        validation: Option<&Filter>,
    ) -> Result<(), SaveError> {
        let validation = validation.filter(|f| !f.is_empty());
        if row_filter.is_none() && validation.is_none() {
            return Ok(());
        }
        for chunk in self.keys.chunks(MAX_BATCH) {
            let all = chunk.len() as u64;
            let ids = Filter::from_json(&json!({ "id": { "_in": chunk } }))?;
            if row_filter.is_some() {
                let scope = row_filter.clone();
                if self.count(&mut *conn, ids.clone(), scope).await? != all {
                    return Err(SaveError::OutsideScope);
                }
            }
            if let Some(v) = validation {
                let both = Filter::And(vec![ids, v.clone()]);
                let n = self.count(&mut *conn, both, None).await?;
                if n != all {
                    return Err(SaveError::ValidationFailed { rows: all - n });
                }
            }
        }
        Ok(())
    }

    async fn count(
        &self,
        conn: &mut PgConnection,
        filter: Filter,
        scope: Option<Filter>,
    ) -> Result<u64, QueryError> {
        count(conn, self.schema, self.collection, filter, scope, self.vars).await
    }

    /// Every column of the rows, by key.
    async fn rows(&self, conn: &mut PgConnection) -> Result<HashMap<String, Record>, QueryError> {
        let mut out = HashMap::with_capacity(self.keys.len());
        for chunk in self.keys.chunks(MAX_BATCH) {
            let mut op = ReadOp::new(self.collection);
            op.filter = Some(Filter::from_json(&json!({ "id": { "_in": chunk } }))?);
            op.limit = chunk.len() as u32;
            let read = Operation::Read(op);
            let vars = self.vars.clone();
            let found =
                execute_in(&mut *conn, self.schema, read, Scope::unrestricted(), vars).await?;
            for row in found.rows {
                if let Some(key) = row.get("id").and_then(ItemKey::from_json) {
                    out.insert(key.to_string(), row);
                }
            }
        }
        Ok(out)
    }
}

/// Number of items that match `filter` within `scope`.
async fn count(
    conn: &mut PgConnection,
    schema: &SchemaSnapshot,
    collection: &str,
    filter: Filter,
    scope: Option<Filter>,
    vars: &VarContext,
) -> Result<u64, QueryError> {
    let mut op = ReadOp::new(collection);
    op.filter = Some(filter);
    op.limit = 0;
    op.total_count = true;
    let scope = Scope {
        filter: scope,
        ..Scope::default()
    };
    let out = execute_in(conn, schema, Operation::Read(op), scope, vars.clone()).await?;
    Ok(out.total_count.unwrap_or(0))
}
