//! Running a [`SavePackage`] on a transaction.
//!
//! [`apply`] does the writes and [`record`] the activity entries, both on a
//! transaction that is committed elsewhere: by [`crate::PostgresConnector`],
//! or by the change set that brought it. An [`ItemStore`] says where the
//! items are.

use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use contentera_audit::{AuditService, actions, versions};
use contentera_db::idempotency;
use contentera_query::{
    FieldSelector, Filter, ItemKey, MAX_BATCH, MAX_LIMIT, Operation, Output, QueryError, ReadOp,
    Record, Scope, Target, UpdateOp, VarContext, execute_in,
};
use contentera_schema::{
    CollectionDef, SchemaSnapshot,
    ident::quote_ident,
    workflow::{DRAFT, PUBLISH_AT, PUBLISHED, STATUS, UNPUBLISH_AT},
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use crate::{
    ActivityNote, SaveError, SavePackage, Saved, VisibleItems, Write, activity, drafts::Step,
};

type Result<T, E = SaveError> = std::result::Result<T, E>;

/// Where the items of a collection are, for the statements of one save.
#[async_trait]
pub trait ItemStore: Send + Sync {
    async fn run_in(
        &self,
        conn: &mut PgConnection,
        schema: &SchemaSnapshot,
        op: Operation,
        scope: Scope,
        vars: VarContext,
    ) -> Result<Output, QueryError>;

    /// Run a savepoint statement on everything the save writes.
    async fn savepoint(&self, conn: &mut PgConnection, sql: &str) -> Result<(), QueryError>;

    /// Lock the items `ids` in id order, so that concurrent requests cannot
    /// deadlock, and return their ids and statuses.
    async fn lock(
        &self,
        conn: &mut PgConnection,
        def: &CollectionDef,
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, String)>, QueryError>;

    /// Up to `limit` items whose schedule is due at `now`. Due for publishing
    /// are drafts, and published items with a pending version.
    async fn due(
        &self,
        conn: &mut PgConnection,
        schema: &SchemaSnapshot,
        def: &CollectionDef,
        publish: bool,
        now: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<Uuid>, QueryError>;
}

/// The typed tables of the main database.
pub struct Tables;

#[async_trait]
impl ItemStore for Tables {
    async fn run_in(
        &self,
        conn: &mut PgConnection,
        schema: &SchemaSnapshot,
        op: Operation,
        scope: Scope,
        vars: VarContext,
    ) -> Result<Output, QueryError> {
        execute_in(conn, schema, op, scope, vars).await
    }

    async fn savepoint(&self, conn: &mut PgConnection, sql: &str) -> Result<(), QueryError> {
        sqlx::query(AssertSqlSafe(sql.to_string()))
            .execute(conn)
            .await?;
        Ok(())
    }

    async fn lock(
        &self,
        conn: &mut PgConnection,
        def: &CollectionDef,
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, String)>, QueryError> {
        let sql = format!(
            "SELECT \"id\", {s} FROM {t} WHERE \"id\" = ANY($1) ORDER BY \"id\" FOR UPDATE",
            t = quote_ident(&def.table_name()),
            s = quote_ident(STATUS),
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(ids)
            .fetch_all(conn)
            .await?)
    }

    /// Locks them. Items that another node has locked are skipped, so every
    /// node may ask at once.
    async fn due(
        &self,
        conn: &mut PgConnection,
        _: &SchemaSnapshot,
        def: &CollectionDef,
        publish: bool,
        now: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<Uuid>, QueryError> {
        // Identifiers come from the validated registry, values are bound.
        let (due, status) = if publish {
            let or_pending = format!(
                "(t.{s} = '{DRAFT}' OR (t.{s} = '{PUBLISHED}' AND EXISTS ( \
                    SELECT 1 FROM ochna_item_drafts v \
                    WHERE v.collection = $3 AND v.item_key = t.\"id\")))",
                s = quote_ident(STATUS),
            );
            (PUBLISH_AT, or_pending)
        } else {
            let published = format!("t.{} = '{PUBLISHED}'", quote_ident(STATUS));
            (
                UNPUBLISH_AT,
                format!("{published} AND $3::text IS NOT NULL"),
            )
        };
        let sql = format!(
            "SELECT t.\"id\" FROM {t} t WHERE t.{due} <= $1::timestamptz AND {status} \
             ORDER BY t.{due}, t.\"id\" LIMIT $2 FOR UPDATE OF t SKIP LOCKED",
            t = quote_ident(&def.table_name()),
            due = quote_ident(due),
        );
        Ok(sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(now.to_rfc3339_opts(SecondsFormat::Micros, true))
            .bind(i64::from(limit))
            .bind(&def.name)
            .fetch_all(conn)
            .await?)
    }
}

/// Items a save changed, to be recorded in the activity log.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub note: ActivityNote,
    pub keys: Vec<String>,
    /// Every column of the items by key, empty for deletes.
    pub full: HashMap<String, Record>,
}

/// Do what `p` says on `conn`. Nothing is recorded and nothing committed: on
/// an error the caller has to roll back.
pub async fn apply(
    store: &dyn ItemStore,
    conn: &mut PgConnection,
    schema: &SchemaSnapshot,
    p: &SavePackage,
) -> Result<(Saved, Vec<Entry>)> {
    let def = schema
        .collection(&p.collection)
        .ok_or_else(|| QueryError::UnknownCollection(p.collection.clone()))?;
    check_visible(conn, schema, &p.references, &p.vars).await?;
    let mut run = Run {
        store,
        conn,
        schema,
        def,
        p,
        entries: Vec::new(),
    };
    let saved = match &p.write {
        Write::Items { op, .. } if !def.has_workflow() => run.items(op.clone()).await?.into(),
        Write::Items { op, expected } => run.versioned(op, *expected).await?,
        Write::Discard { key, expected } => run.discard(key, *expected).await?,
        Write::Publish { target, expected } => {
            let ids = run.select(target).await?;
            run.transition(&ids, Step::Publish, *expected).await?.into()
        }
        Write::Unpublish { target, archive } => {
            let ids = run.select(target).await?;
            let step = Step::Unpublish { archive: *archive };
            run.transition(&ids, step, None).await?.into()
        }
        Write::Schedule { target, patch } => run.schedule(target, patch).await?.into(),
        Write::PublishDue { limit } => {
            let ids = run.due(true, *limit).await?;
            run.transition(&ids, Step::Publish, None).await?.into()
        }
        Write::UnpublishDue { limit } => {
            let ids = run.due(false, *limit).await?;
            let step = Step::Unpublish { archive: false };
            run.transition(&ids, step, None).await?.into()
        }
    };
    Ok((saved, run.entries))
}

/// Append the entries of a save to the activity log on `conn`, and mark the
/// idempotency claim with them (ADR-021).
pub async fn record(
    audit: &AuditService,
    conn: &mut PgConnection,
    claim: Option<&idempotency::Claim>,
    entries: Vec<Entry>,
) -> Result<()> {
    if let (Some(claim), false) = (claim, entries.is_empty()) {
        idempotency::mark_committed_for(conn, claim).await?;
    }
    for e in entries {
        activity::record(audit, conn, &e.note, e.keys, &e.full).await?;
    }
    Ok(())
}

/// Fail with `invalid_reference` unless every referenced item exists within
/// its filter. A hidden item is answered like a missing one (ADR-019 B2).
async fn check_visible(
    conn: &mut PgConnection,
    schema: &SchemaSnapshot,
    references: &[VisibleItems],
    vars: &VarContext,
) -> Result<(), QueryError> {
    for r in references {
        for chunk in r.ids.chunks(MAX_BATCH) {
            let ids = id_filter(chunk)?;
            let filter = Some(r.filter.clone());
            // Relations are between typed collections only.
            let found = count(&Tables, conn, schema, &r.collection, ids, filter, vars).await?;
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

fn id_filter<T: serde::Serialize>(ids: &[T]) -> Result<Filter, QueryError> {
    Filter::from_json(&json!({ "id": { "_in": ids } }))
}

/// Number of items that match `filter` within `scope`.
async fn count(
    store: &dyn ItemStore,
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
    let read = Operation::Read(op);
    let out = store
        .run_in(conn, schema, read, scope, vars.clone())
        .await?;
    Ok(out.total_count.unwrap_or(0))
}

/// Every column of the items `ids`, by key, whatever the caller may read.
pub async fn full_rows<T: serde::Serialize + Sync>(
    store: &dyn ItemStore,
    conn: &mut PgConnection,
    schema: &SchemaSnapshot,
    collection: &str,
    ids: &[T],
    vars: &VarContext,
) -> Result<HashMap<String, Record>, QueryError> {
    let mut out = HashMap::with_capacity(ids.len());
    for chunk in ids.chunks(MAX_BATCH) {
        let mut op = ReadOp::new(collection);
        op.filter = Some(id_filter(chunk)?);
        op.limit = chunk.len() as u32;
        let read = Operation::Read(op);
        let found = store
            .run_in(conn, schema, read, Scope::unrestricted(), vars.clone())
            .await?;
        for row in found.rows {
            if let Some(key) = row.get("id").and_then(ItemKey::from_json) {
                out.insert(key.to_string(), row);
            }
        }
    }
    Ok(out)
}

fn keys_of(rows: &[Record]) -> Result<Vec<ItemKey>> {
    rows.iter()
        .map(|r| r.get("id").and_then(ItemKey::from_json))
        .collect::<Option<_>>()
        .ok_or_else(|| SaveError::Internal("written row without id".into()))
}

/// The ids of rows whose collection keeps drafts, which means UUIDs.
pub(crate) fn uuids_of(rows: &[Record]) -> Result<Vec<Uuid>> {
    keys_of(rows)?
        .iter()
        .map(|k| k.require_uuid().map_err(Into::into))
        .collect()
}

/// One package on its way through a transaction.
pub(crate) struct Run<'a> {
    pub store: &'a dyn ItemStore,
    pub conn: &'a mut PgConnection,
    pub schema: &'a SchemaSnapshot,
    pub def: &'a CollectionDef,
    pub p: &'a SavePackage,
    pub entries: Vec<Entry>,
}

impl Run<'_> {
    pub async fn op(&mut self, op: Operation, scope: Scope) -> Result<Output, QueryError> {
        let vars = self.p.vars.clone();
        self.store
            .run_in(self.conn, self.schema, op, scope, vars)
            .await
    }

    pub async fn full<T: serde::Serialize + Sync>(
        &mut self,
        ids: &[T],
    ) -> Result<HashMap<String, Record>, QueryError> {
        let (schema, name) = (self.schema, &self.def.name);
        full_rows(self.store, self.conn, schema, name, ids, &self.p.vars).await
    }

    /// An update of this collection.
    pub fn update(&self, target: Target, patch: Record) -> Operation {
        Operation::Update(UpdateOp {
            collection: self.def.name.clone(),
            target,
            patch,
        })
    }

    pub fn note(&self, action: &'static str, touched: Vec<String>) -> ActivityNote {
        let by = &self.p.by;
        ActivityNote {
            actor: by.actor,
            ip: by.ip.clone(),
            collection: self.def.name.clone(),
            action,
            touched,
            change_set: by.change_set,
            before: HashMap::new(),
            extra: HashMap::new(),
        }
    }

    /// A create, update or delete as it is.
    pub async fn items(&mut self, op: Operation) -> Result<Output> {
        let action = match &op {
            Operation::Create(_) => actions::ITEM_CREATE,
            Operation::Update(_) => actions::ITEM_UPDATE,
            Operation::Delete(_) => actions::ITEM_DELETE,
            Operation::Read(_) => {
                return Err(QueryError::InvalidOperation("a save cannot read".into()).into());
            }
        };
        let touched = touched(&op, &self.p.scope);
        let out = self.checked(op).await?;
        if out.rows.is_empty() {
            return Ok(out);
        }
        let keys = keys_of(&out.rows)?;
        let full = if action == actions::ITEM_DELETE {
            HashMap::new()
        } else {
            // The revision holds what the caller may not read, too.
            self.full(&keys).await?
        };
        self.entries.push(Entry {
            note: self.note(action, touched),
            keys: keys.iter().map(ItemKey::to_string).collect(),
            full,
        });
        Ok(out)
    }

    /// Run a write and check the rows it wrote: they must still match the
    /// permission's row filter and its validation rule.
    pub async fn checked(&mut self, op: Operation) -> Result<Output> {
        let deletes = matches!(op, Operation::Delete(_));
        let out = self.op(op, self.p.scope.clone()).await?;
        let row_filter = self.p.scope.filter.clone().filter(|f| !f.is_empty());
        let validation = self.p.validation.as_ref().filter(|f| !f.is_empty());
        if deletes || (row_filter.is_none() && validation.is_none()) {
            return Ok(out);
        }
        for chunk in keys_of(&out.rows)?.chunks(MAX_BATCH) {
            let all = chunk.len() as u64;
            let ids = id_filter(chunk)?;
            if row_filter.is_some() && self.count(ids.clone(), row_filter.clone()).await? != all {
                return Err(SaveError::OutsideScope);
            }
            if let Some(v) = validation {
                let both = Filter::And(vec![ids, v.clone()]);
                let n = self.count(both, None).await?;
                if n != all {
                    return Err(SaveError::ValidationFailed { rows: all - n });
                }
            }
        }
        Ok(out)
    }

    async fn count(&mut self, filter: Filter, scope: Option<Filter>) -> Result<u64, QueryError> {
        let (schema, name) = (self.schema, &self.def.name);
        let vars = &self.p.vars;
        count(self.store, self.conn, schema, name, filter, scope, vars).await
    }

    /// The items `target` selects within the permission's row filter, at most
    /// [`MAX_BATCH`]: a bigger selection is refused.
    pub async fn select(&mut self, target: &Target) -> Result<Vec<Uuid>> {
        let filter = match target {
            Target::Id(id) => Filter::from_json(&json!({ "id": id }))?,
            Target::Ids(ids) if ids.len() > MAX_BATCH => {
                let e = format!("at most {MAX_BATCH} ids are allowed");
                return Err(QueryError::LimitExceeded(e).into());
            }
            Target::Ids(ids) => id_filter(ids)?,
            Target::Filter(f) => f.clone(),
        };
        let mut op = ReadOp::new(&self.def.name);
        op.filter = Some(filter);
        op.fields = Some(vec![FieldSelector::field("id")]);
        op.limit = MAX_LIMIT;
        op.total_count = true;
        // The caller's limits on related collections apply to relation paths
        // in the filter, as on a read (ADR-019 B2).
        let scope = Scope {
            filter: self.p.scope.filter.clone(),
            related: self.p.scope.related.clone(),
            ..Scope::default()
        };
        let out = self.op(Operation::Read(op), scope).await?;
        if out.total_count.unwrap_or(0) > MAX_BATCH as u64 {
            return Err(QueryError::LimitExceeded(format!(
                "a collection with a content workflow handles at most {MAX_BATCH} items per request"
            ))
            .into());
        }
        uuids_of(&out.rows)
    }

    async fn due(&mut self, publish: bool, limit: u32) -> Result<Vec<Uuid>> {
        let (schema, now) = (self.schema, self.p.vars.now);
        Ok(self
            .store
            .due(self.conn, schema, self.def, publish, now, limit)
            .await?)
    }

    pub async fn pending(&mut self, ids: &[Uuid]) -> Result<HashMap<Uuid, versions::DraftVersion>> {
        Ok(versions::get_drafts(self.conn, &self.def.name, ids).await?)
    }
}

/// Fields a write sets: the patch and the permission's presets.
pub(crate) fn touched(op: &Operation, scope: &Scope) -> Vec<String> {
    let mut fields: Vec<String> = match op {
        Operation::Update(u) => u.patch.keys().cloned().collect(),
        _ => Vec::new(),
    };
    fields.extend(scope.presets.keys().cloned());
    fields.sort();
    fields.dedup();
    fields
}

/// `patch` over `row`, for the fields the row has.
pub(crate) fn overlay(row: &mut Record, patch: &Record) {
    for (k, v) in patch {
        if row.contains_key(k) {
            row.insert(k.clone(), Value::clone(v));
        }
    }
}
