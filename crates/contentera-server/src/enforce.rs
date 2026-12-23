//! The single enforcement point between the REST adapter and `contentera-query`
//! (ADR-003).
//!
//! Every item operation passes through [`Enforcer`]: it resolves the caller's
//! permission for `(collection, action)`, turns it into a [`Scope`], runs the
//! operation and, for writes, performs the post-write checks (the permission's
//! row filter and its `validation` expression) **inside the same transaction**
//! as the write, rolling everything back when a check fails. Adapters never
//! talk to `contentera-query` directly.
//!
//! Each collection has a storage backend chosen by its mode: typed collections
//! are read and saved through Database Connect (`contentera_connect`, ADR-036;
//! drafts and change sets still use the main pool), flex collections through
//! `contentera_flex::FlexStore` on the flex pool. Both take the same [`Operation`],
//! [`Scope`] and [`VarContext`] and return the same [`Output`] and
//! [`QueryError`] codes, so everything else here (permission resolution, the
//! post-write checks, error mapping) is shared and identical for both.

use std::{collections::HashMap, sync::Arc};

use axum::http::StatusCode;
use contentera_audit::{Actor, AuditService};
use contentera_auth::{Accountability, Action, AuthService, PolicySnapshot, ResolvedPermission};
use contentera_changeset::{NoStores, Stores};
use contentera_connect::{
    ActivityNote, Connect, PostgresConnector, ReadRequest, SaveError, SavePackage, VisibleItems,
};
use contentera_flex::FlexStore;
use contentera_query::{
    CreateOp, DeleteOp, FieldSelector, Filter, ItemKey, Operation, Output, QueryError, ReadOp,
    Record, Scope, SortSpec, Target, UpdateOp, VarContext,
};
use contentera_schema::{CollectionMode, SchemaService, SchemaSnapshot};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    audit::{ItemWrite, item_action, record_items},
    error::ApiError,
};

mod hybrid;
mod versions;
mod workflow;

pub use hybrid::{ChangeSetSide, MAX_ID_SET as HYBRID_MAX_ID_SET, testing as hybrid_testing};

pub use contentera_query::{ItemVersion, WorkflowOp};
pub use versions::Updated;
pub use workflow::{MAX_SCHEDULE_BATCH, ScheduleRun};

/// System columns a client may never set.
pub use contentera_connect::activity::SYSTEM_FIELDS as RESERVED_FIELDS;

/// Parameters of a list request, already parsed.
#[derive(Debug, Default)]
pub struct ReadParams {
    pub fields: Option<Vec<String>>,
    pub filter: Option<Filter>,
    pub sort: Vec<SortSpec>,
    pub limit: Option<u32>,
    pub offset: u64,
    pub total_count: bool,
    /// `Draft` shows the pending draft versions of items that have one (for
    /// callers who may update or publish them, ADR-017).
    pub version: ItemVersion,
}

#[derive(Clone)]
pub struct Enforcer {
    schema: SchemaService,
    auth: AuthService,
    audit: AuditService,
    connect: Connect,
    /// The flex store, when the server has a flex database configured.
    flex: Option<FlexStore>,
}

/// Where a collection's items live.
#[derive(Clone)]
enum Backend {
    /// Database Connect, and the pool for the writes that still run their own
    /// transaction: drafts and change sets.
    Typed(Connect, PgPool),
    /// The flex store, and what replaying the collection's pending redo
    /// rows needs (a change set's write whose flex commit was lost).
    Flex(FlexStore, Arc<Repair>),
    /// A main transaction plus a flex side transaction: hybrid collections
    /// and flex collections with content versions ([`hybrid`]).
    Split(hybrid::Split, Arc<SchemaSnapshot>),
}

/// What replaying a flex collection's pending redo rows needs.
struct Repair {
    main: PgPool,
    snapshot: Arc<SchemaSnapshot>,
    collection: String,
}

impl Backend {
    async fn begin(&self) -> Result<Transaction<'static, Postgres>, ApiError> {
        // Committed writes whose flex part is still pending are replayed
        // before anything else writes the collection.
        let pool = match self {
            Backend::Typed(_, p) => p,
            Backend::Flex(f, r) => {
                self.repair(&r.main, f, &r.snapshot, &r.collection).await?;
                f.pool()
            }
            Backend::Split(s, snapshot) => {
                self.repair(&s.main, &s.flex, snapshot, &s.collection)
                    .await?;
                &s.main
            }
        };
        pool.begin().await.map_err(|e| {
            self.note_failure(&e);
            db_error(e)
        })
    }

    async fn repair(
        &self,
        main: &PgPool,
        flex: &FlexStore,
        snapshot: &SchemaSnapshot,
        collection: &str,
    ) -> Result<(), ApiError> {
        hybrid::repair(main, flex, snapshot, Some(collection))
            .await
            .map(|_| ())
            .map_err(|e| match e {
                QueryError::Database(d) => {
                    self.note_failure(&d);
                    flex_down(collection)
                }
                other => ApiError::Query(other),
            })
    }

    /// A connection failure on the flex database makes later flex requests
    /// fail at once (until the health probe sees it answer again).
    fn note_failure(&self, e: &sqlx::Error) {
        let f = match self {
            Backend::Flex(f, _) => f,
            Backend::Split(s, _) => &s.flex,
            Backend::Typed(..) => return,
        };
        if contentera_db::is_unavailable(e) {
            f.set_available(false);
        }
    }

    /// Commit the request's transaction (and, for a split backend, its flex
    /// side, in the order its consistency model needs).
    async fn commit(&self, tx: Transaction<'static, Postgres>) -> Result<(), ApiError> {
        match self {
            Backend::Split(s, _) => s.commit(tx).await,
            _ => tx.commit().await.map_err(db_error),
        }
    }

    /// Run a savepoint statement on the request's transaction(s).
    async fn savepoint_sql(&self, conn: &mut PgConnection, sql: &str) -> Result<(), ApiError> {
        sqlx::query(sqlx::AssertSqlSafe(sql.to_string()))
            .execute(&mut *conn)
            .await
            .map_err(db_error)?;
        if let Backend::Split(s, _) = self {
            s.side_sql(sql).await?;
        }
        Ok(())
    }

    /// Read in its own statement(s).
    async fn read(
        &self,
        snapshot: &SchemaSnapshot,
        op: ReadOp,
        scope: Scope,
        vars: VarContext,
    ) -> Result<Output, QueryError> {
        match self {
            Backend::Typed(connect, _) => {
                connect
                    .read(snapshot, ReadRequest { op, scope, vars })
                    .await
            }
            Backend::Flex(flex, _) => {
                let r = flex.execute(Operation::Read(op), scope, vars).await;
                if let Err(QueryError::Database(e)) = &r {
                    self.note_failure(e);
                }
                r
            }
            Backend::Split(s, _) => {
                let r = s.run(snapshot, Operation::Read(op), scope, vars).await;
                if let Err(QueryError::Database(e)) = &r {
                    self.note_failure(e);
                }
                r
            }
        }
    }

    /// Run `op` on the caller's connection or transaction.
    async fn run_in(
        &self,
        conn: &mut PgConnection,
        snapshot: &SchemaSnapshot,
        op: Operation,
        scope: Scope,
        vars: VarContext,
    ) -> Result<Output, QueryError> {
        match self {
            Backend::Typed(..) => {
                contentera_query::execute_in(conn, snapshot, op, scope, vars).await
            }
            Backend::Flex(flex, _) => flex.execute_in(conn, op, scope, vars).await,
            Backend::Split(s, _) => {
                let r = s.run_in(conn, snapshot, op, scope, vars).await;
                if let Err(QueryError::Database(e)) = &r {
                    self.note_failure(e);
                }
                r
            }
        }
    }
}

/// Everything resolved for one operation.
struct Ctx {
    snapshot: Arc<SchemaSnapshot>,
    backend: Backend,
    perm: ResolvedPermission,
    scope: Scope,
    vars: VarContext,
}

impl Enforcer {
    pub fn new(schema: SchemaService, auth: AuthService) -> Self {
        let audit = AuditService::new(schema.pool().clone());
        let connect = Connect::new(Arc::new(PostgresConnector::new(schema.pool().clone())));
        Enforcer {
            schema,
            auth,
            audit,
            connect,
            flex: None,
        }
    }

    /// Serve flex collections from this store.
    /// The activity log this enforcer records writes in.
    pub fn audit(&self) -> &AuditService {
        &self.audit
    }

    pub fn with_flex(mut self, flex: Option<FlexStore>) -> Self {
        self.flex = flex;
        self
    }

    /// Replay the flex part of committed hybrid writes whose flex commit was
    /// lost (ADR-023); returns how many items were repaired.
    pub async fn repair_hybrid(&self) -> Result<u64, ApiError> {
        let Some(flex) = &self.flex else {
            return Ok(0);
        };
        let snapshot = self.schema.snapshot();
        hybrid::repair(self.schema.pool(), flex, &snapshot, None)
            .await
            .map_err(ApiError::Query)
    }

    /// Check that the caller may attempt `action` on `collection` at all
    /// (used by requests that turn out to be no-ops, such as an empty key list).
    pub fn authorize(
        &self,
        who: &Accountability,
        collection: &str,
        action: Action,
    ) -> Result<(), ApiError> {
        self.prepare(who, collection, action).map(|_| ())
    }

    /// The fields `who` may read in `collection` (`None` = every field), or
    /// the error a read would fail with. Adapters that *describe* the data
    /// model (the MCP server) use it so they show exactly what a read would
    /// return; the decision is made here, not in the adapter.
    pub fn readable_fields(
        &self,
        who: &Accountability,
        collection: &str,
    ) -> Result<Option<Vec<String>>, ApiError> {
        Ok(self
            .prepare(who, collection, Action::Read)?
            .scope
            .readable_fields)
    }

    /// What `who` may do with `collection`: `None` when `action` is not
    /// allowed at all, otherwise the fields it covers (`None` = all) and the
    /// fields its presets set. For adapters that *describe* what a caller can
    /// do (the capability catalogue); every call is checked again here.
    pub fn access(
        &self,
        who: &Accountability,
        collection: &str,
        action: Action,
    ) -> Option<(Option<Vec<String>>, Vec<String>)> {
        let perm = self
            .auth
            .policy()
            .snapshot()
            .resolve(who, collection, action)?;
        let presets = match (action, perm.presets.as_object()) {
            (Action::Create | Action::Update, Some(p)) => p.keys().cloned().collect(),
            _ => Vec::new(),
        };
        Some((perm.fields, presets))
    }

    // ------------------------------------------------------------- reads

    pub async fn read(
        &self,
        who: &Accountability,
        collection: &str,
        p: ReadParams,
    ) -> Result<Output, ApiError> {
        let mut cx = self.prepare(who, collection, Action::Read)?;
        // Collections with a content workflow show unpublished items only to
        // those who may create, edit or publish them (ADR-013).
        if let Some(visible) = self.visibility(who, &cx.snapshot, collection)? {
            cx.scope.filter = Some(match cx.scope.filter.take() {
                Some(f) => Filter::And(vec![f, visible]),
                None => visible,
            });
        }
        self.relate(who, &mut cx, collection, p.filter.as_ref())?;
        let draft = p.version == ItemVersion::Draft;
        if draft {
            self.restrict_to_editors(&mut cx, who, collection)?;
        }
        let mut op = ReadOp::new(collection);
        let mut strip_id = false;
        op.fields = p.fields.map(|f| {
            let mut sel: Vec<FieldSelector> = f.into_iter().map(FieldSelector::Field).collect();
            // The pending versions are found by id.
            if draft && !sel.contains(&FieldSelector::field("id")) {
                sel.push(FieldSelector::field("id"));
                strip_id = true;
            }
            sel
        });
        op.filter = p.filter;
        op.sort = p.sort;
        if let Some(l) = p.limit {
            op.limit = l;
        }
        op.offset = p.offset;
        op.total_count = p.total_count;
        let mut out = cx
            .backend
            .read(&cx.snapshot, op, cx.scope, cx.vars)
            .await
            .map_err(|e| map_query(who, e))?;
        if draft {
            self.overlay_drafts(collection, &mut out.rows).await?;
            if strip_id {
                for r in &mut out.rows {
                    r.remove("id");
                }
            }
        }
        Ok(out)
    }

    /// One item; `404` when missing or not visible.
    pub async fn get(
        &self,
        who: &Accountability,
        collection: &str,
        id: impl Into<ItemKey>,
        fields: Option<Vec<String>>,
    ) -> Result<Record, ApiError> {
        self.get_version(who, collection, id, fields, ItemVersion::Published)
            .await
    }

    /// One item in the given version (ADR-017): `Draft` is the item with its
    /// pending draft version applied.
    pub async fn get_version(
        &self,
        who: &Accountability,
        collection: &str,
        id: impl Into<ItemKey>,
        fields: Option<Vec<String>>,
        version: ItemVersion,
    ) -> Result<Record, ApiError> {
        let filter = Filter::from_json(&json!({ "id": id.into() }))?;
        let out = self
            .read(
                who,
                collection,
                ReadParams {
                    fields,
                    filter: Some(filter),
                    limit: Some(1),
                    version,
                    ..Default::default()
                },
            )
            .await?;
        out.rows.into_iter().next().ok_or_else(not_found_item)
    }

    // ------------------------------------------------------------ writes

    pub async fn create(
        &self,
        who: &Accountability,
        collection: &str,
        items: Vec<Record>,
    ) -> Result<Vec<Record>, ApiError> {
        for item in &items {
            reject_reserved(item)?;
        }
        let op = Operation::Create(CreateOp {
            collection: collection.to_string(),
            items,
        });
        Ok(self
            .write(who, collection, Action::Create, op, None)
            .await?
            .0
            .rows)
    }

    /// Update items. On a collection with a content workflow, a published
    /// item is not changed: the update is saved as its pending draft version
    /// (ADR-017) and the returned row is that draft.
    pub async fn update(
        &self,
        who: &Accountability,
        collection: &str,
        target: Target,
        patch: Record,
    ) -> Result<Vec<Record>, ApiError> {
        Ok(self
            .update_with(who, collection, target, patch, None)
            .await?
            .rows)
    }

    /// [`update`](Self::update) that also checks, for one item,
    /// `expected_draft_version` against the item's pending version (`0`: no
    /// pending version) and reports the version a saved draft got.
    pub async fn update_with(
        &self,
        who: &Accountability,
        collection: &str,
        target: Target,
        patch: Record,
        expected_draft_version: Option<i64>,
    ) -> Result<Updated, ApiError> {
        reject_reserved(&patch)?;
        let op = Operation::Update(UpdateOp {
            collection: collection.to_string(),
            target,
            patch,
        });
        let (out, draft_version) = self
            .write(who, collection, Action::Update, op, expected_draft_version)
            .await?;
        Ok(Updated {
            rows: out.rows,
            draft_version,
        })
    }

    pub async fn delete(
        &self,
        who: &Accountability,
        collection: &str,
        target: Target,
    ) -> Result<Vec<Record>, ApiError> {
        let op = Operation::Delete(DeleteOp {
            collection: collection.to_string(),
            target,
        });
        Ok(self
            .write(who, collection, Action::Delete, op, None)
            .await?
            .0
            .rows)
    }

    /// Run a write in one transaction together with its post-write checks.
    async fn write(
        &self,
        who: &Accountability,
        collection: &str,
        action: Action,
        op: Operation,
        expected_draft_version: Option<i64>,
    ) -> Result<(Output, Option<i64>), ApiError> {
        let mut cx = self.prepare(who, collection, action)?;
        self.relate(who, &mut cx, collection, target_filter(&op))?;
        if versions::is_versioned(&cx, collection)
            && matches!(action, Action::Update | Action::Delete)
        {
            let mut tx = cx.backend.begin().await?;
            self.check_references(&mut tx, &cx, who, &op).await?;
            let r = self
                .write_versioned(
                    &mut tx,
                    &cx,
                    who,
                    collection,
                    action,
                    op,
                    expected_draft_version,
                    None,
                )
                .await?;
            cx.backend.commit(tx).await?;
            return Ok(r);
        }
        if expected_draft_version.is_some() {
            return Err(ApiError::invalid_operation(format!(
                "'{collection}' has no draft versions: expected_draft_version does not apply"
            )));
        }
        if let Backend::Typed(connect, _) = &cx.backend {
            let connect = connect.clone();
            let out = self.save(connect, cx, who, action, op).await?;
            return Ok((out, None));
        }
        let touched = touched(&op, &cx.scope);
        let mut tx = cx.backend.begin().await?;
        self.check_references(&mut tx, &cx, who, &op).await?;
        let out = run_write(&mut tx, &cx, who, collection, action, op).await?;
        if out.rows.is_empty() {
            cx.backend.commit(tx).await?;
            return Ok((out, None));
        }
        // Record the write in the activity log (ADR-009). The full rows are
        // read on the write's own transaction (they include what the caller
        // may not read).
        let ids = row_ids(&out.rows)?;
        let full = if action == Action::Delete {
            HashMap::new()
        } else {
            full_rows(
                &cx.backend,
                &mut tx,
                &cx.snapshot,
                &cx.vars,
                collection,
                &ids,
            )
            .await
            .map_err(|e| map_query(who, e))?
        };
        let w = ItemWrite {
            who,
            collection,
            action,
            ids: &ids,
            touched,
            full,
            change_set: None,
            actor: None,
            workflow: None,
            before: HashMap::new(),
            extra: HashMap::new(),
        };
        match &cx.backend {
            // The main part commits with the log, in one transaction.
            Backend::Typed(..) | Backend::Split(..) => {
                record_items(&self.audit, &mut tx, w).await?;
                // Dropping `tx` on any error above rolls everything back.
                cx.backend.commit(tx).await?;
            }
            // Flex items live in another database. The log rows are written
            // (uncommitted) first, the flex write commits, then the log: a
            // failed or rolled-back write leaves no log; only a lost
            // connection between the two commits can lose a log entry.
            Backend::Flex(..) => {
                // A keyed request: the flex commit cannot carry the
                // marker, so it is set (committed) before (ADR-021).
                crate::idempotency::mark_possible(self.audit.pool()).await?;
                let mut log = self.audit.pool().begin().await.map_err(db_error)?;
                record_items(&self.audit, &mut log, w).await?;
                tx.commit().await.map_err(db_error)?;
                log.commit().await.map_err(db_error)?;
            }
        }
        Ok((out, None))
    }

    /// A plain write of a typed collection, as one package for Database
    /// Connect.
    async fn save(
        &self,
        connect: Connect,
        cx: Ctx,
        who: &Accountability,
        action: Action,
        mut op: Operation,
    ) -> Result<Output, ApiError> {
        let references = self.references(&cx, who, &op)?;
        reject_managed(&cx.snapshot, &op)?;
        default_status(&cx.snapshot, &mut op);
        let package = SavePackage {
            references,
            validation: validation(&cx.perm)?,
            activity: ActivityNote {
                actor: Actor::from_accountability(who),
                ip: who.ip.clone(),
                collection: op.collection().to_string(),
                action: item_action(action)
                    .ok_or_else(|| ApiError::internal(format!("{action} is not a write")))?,
                touched: touched(&op, &cx.scope),
                change_set: None,
                before: HashMap::new(),
                extra: HashMap::new(),
            },
            claim: contentera_db::idempotency::current(),
            op,
            scope: cx.scope,
            vars: cx.vars,
        };
        connect
            .save(&cx.snapshot, package)
            .await
            .map_err(|e| match e {
                SaveError::Query(q) => map_query(who, q),
                SaveError::OutsideScope => outside_scope(),
                SaveError::ValidationFailed { rows } => validation_failed(rows),
                SaveError::Superseded => crate::idempotency::superseded(),
                e @ (SaveError::Activity(_) | SaveError::Internal(_)) => {
                    ApiError::internal(e.to_string())
                }
            })
    }

    /// Run a write and its post-write checks on a transaction owned by the
    /// caller, compiled against `snapshot`. Nothing is committed here. Used by
    /// change sets, whose writes share one transaction (on the main pool) with
    /// schema changes, so `snapshot` may hold uncommitted collections and
    /// fields. Items of flex and hybrid collections are written on the flex
    /// side of `stores` (the run's [`ChangeSetSide`]), which commits after the
    /// change set's transaction (ADR-023). The caller's system-column check
    /// ([`reject_reserved`]) is its own business. `change_set` is recorded
    /// with the write in the activity log.
    #[allow(clippy::too_many_arguments)]
    pub async fn write_in(
        &self,
        conn: &mut PgConnection,
        stores: &dyn Stores,
        snapshot: Arc<SchemaSnapshot>,
        who: &Accountability,
        collection: &str,
        action: Action,
        op: Operation,
        change_set: Option<Uuid>,
    ) -> Result<Output, ApiError> {
        let mut cx = self.prepare_with(snapshot, who, collection, action)?;
        self.relate(who, &mut cx, collection, target_filter(&op))?;
        self.in_change_set(&mut cx, collection, stores).await?;
        self.check_references(&mut *conn, &cx, who, &op).await?;
        // Updates of published items of a workflow collection become draft
        // versions here too (ADR-017).
        if versions::is_versioned(&cx, collection)
            && matches!(action, Action::Update | Action::Delete)
        {
            return Ok(self
                .write_versioned(conn, &cx, who, collection, action, op, None, change_set)
                .await?
                .0);
        }
        self.write_logged(conn, &cx, who, collection, action, op, change_set)
            .await
    }

    /// The stores a change set run writes besides its transaction: the flex
    /// side when this server has a flex database.
    pub fn change_set_stores(&self) -> Arc<dyn Stores> {
        match &self.flex {
            Some(f) => Arc::new(ChangeSetSide::new(self.schema.pool().clone(), f.clone())),
            None => Arc::new(NoStores),
        }
    }

    /// Put a flex or hybrid collection of a change set on the run's shared
    /// flex side. Pending redo rows of the collection are replayed first,
    /// once per run, before the run holds any of its locks.
    async fn in_change_set(
        &self,
        cx: &mut Ctx,
        collection: &str,
        stores: &dyn Stores,
    ) -> Result<(), ApiError> {
        let (main, flex) = match &cx.backend {
            Backend::Typed(..) => return Ok(()),
            Backend::Flex(f, _) => (self.schema.pool().clone(), f.clone()),
            Backend::Split(s, _) => (s.main.clone(), s.flex.clone()),
        };
        let Some(side) = stores.as_any().downcast_ref::<ChangeSetSide>() else {
            return Err(ApiError::http(
                StatusCode::NOT_IMPLEMENTED,
                "not_supported",
                format!("'{collection}' has a flex part and this server has no flex database"),
            ));
        };
        let hybrid = cx
            .snapshot
            .collection(collection)
            .is_some_and(|c| c.is_hybrid());
        let split = hybrid::Split::in_change_set(main, flex, hybrid, collection, side);
        cx.backend = Backend::Split(split, cx.snapshot.clone());
        if side.first_use(collection) {
            let Backend::Split(s, snapshot) = &cx.backend else {
                unreachable!("set above")
            };
            cx.backend
                .repair(&s.main, &s.flex, snapshot, collection)
                .await?;
        }
        Ok(())
    }

    /// The whole item `key` of a flex or hybrid collection for a change
    /// set's before-state: read on the run's transactions without any
    /// scope, after locking it (its typed row, or its flex entity). Fields
    /// of the flex part that `fields` asks for and the item lacks are
    /// `null`.
    pub async fn read_item_in(
        &self,
        conn: &mut PgConnection,
        stores: &dyn Stores,
        snapshot: Arc<SchemaSnapshot>,
        collection: &str,
        key: Uuid,
        fields: Option<&[String]>,
    ) -> Result<Option<Record>, ApiError> {
        let Some(def) = snapshot.collection(collection).cloned() else {
            return Err(ApiError::Query(QueryError::UnknownCollection(
                collection.to_string(),
            )));
        };
        let mut cx = Ctx {
            backend: self.backend(&snapshot, collection)?,
            snapshot,
            perm: ResolvedPermission {
                fields: None,
                filter: None,
                validation: None,
                presets: Value::Null,
            },
            scope: Scope::unrestricted(),
            vars: VarContext::anonymous(),
        };
        self.in_change_set(&mut cx, collection, stores).await?;
        let Backend::Split(split, _) = &cx.backend else {
            return Err(ApiError::internal("not a flex or hybrid collection"));
        };
        if def.is_hybrid() {
            let lock = format!(
                "SELECT 1 FROM {} WHERE \"id\" = $1 FOR UPDATE",
                contentera_schema::ident::quote_ident(&def.table_name())
            );
            sqlx::query(sqlx::AssertSqlSafe(lock))
                .bind(key)
                .execute(&mut *conn)
                .await
                .map_err(db_error)?;
        } else {
            split.lock_only(&[key]).await.map_err(ApiError::Query)?;
        }
        let mut op = ReadOp::new(collection);
        op.filter = Some(Filter::from_json(&json!({ "id": key.to_string() }))?);
        op.limit = 1;
        let out = cx
            .backend
            .run_in(
                &mut *conn,
                &cx.snapshot,
                Operation::Read(op),
                Scope::unrestricted(),
                VarContext::anonymous(),
            )
            .await?;
        let Some(mut row) = out.rows.into_iter().next() else {
            return Ok(None);
        };
        if let Some(fields) = fields {
            row.retain(|k, _| k == "id" || fields.contains(k));
            for f in fields {
                if def.stores_in_flex(f) && !row.contains_key(f) {
                    row.insert(f.clone(), Value::Null);
                }
            }
        }
        Ok(Some(row))
    }

    /// Put back an item a change set deleted (its inverse), with its system
    /// columns: for a flex or hybrid collection the item itself (the table
    /// part through [`contentera_changeset::insert_row`], the flex part on
    /// the run's flex side); a typed row is already inserted (`inserted`).
    /// Either way the restore is recorded as a create in the activity log.
    #[allow(clippy::too_many_arguments)]
    pub async fn restore_in(
        &self,
        conn: &mut PgConnection,
        stores: &dyn Stores,
        snapshot: Arc<SchemaSnapshot>,
        who: &Accountability,
        collection: &str,
        data: &Record,
        inserted: bool,
        change_set: Option<Uuid>,
    ) -> Result<(), ApiError> {
        let Some(def) = snapshot.collection(collection).cloned() else {
            return Err(ApiError::Query(QueryError::UnknownCollection(
                collection.to_string(),
            )));
        };
        let id = data
            .get("id")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| ApiError::invalid_value("id", "a restored row needs its 'id'"))?;
        let mut cx = Ctx {
            backend: self.backend(&snapshot, collection)?,
            snapshot: snapshot.clone(),
            perm: ResolvedPermission {
                fields: None,
                filter: None,
                validation: None,
                presets: Value::Null,
            },
            scope: Scope::unrestricted(),
            vars: VarContext::anonymous(),
        };
        if !inserted {
            self.in_change_set(&mut cx, collection, stores).await?;
            let Backend::Split(split, _) = &cx.backend else {
                return Err(ApiError::internal("not a flex or hybrid collection"));
            };
            let text = |k: &str| data.get(k).and_then(Value::as_str);
            let flex_part: Record = data
                .iter()
                .filter(|(k, v)| {
                    !RESERVED_FIELDS.contains(&k.as_str()) && def.stores_in_flex(k) && !v.is_null()
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if def.is_hybrid() {
                let typed: Record = data
                    .iter()
                    .filter(|(k, _)| !def.stores_in_flex(k))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                contentera_changeset::insert_row(&mut *conn, &snapshot, collection, &typed)
                    .await
                    .map_err(|e| {
                        ApiError::http(
                            StatusCode::from_u16(e.status)
                                .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                            static_code(&e.code),
                            e.message,
                        )
                    })?;
                split
                    .restore(id, flex_part, None)
                    .await
                    .map_err(|e| map_query(who, e))?;
            } else {
                let times = match (text("created_at"), text("updated_at")) {
                    (Some(c), Some(u)) => Some((c, u)),
                    _ => None,
                };
                split
                    .restore(id, flex_part, times)
                    .await
                    .map_err(|e| map_query(who, e))?;
            }
        }
        let ids = [id];
        let full = full_rows(
            &cx.backend,
            &mut *conn,
            &cx.snapshot,
            &cx.vars,
            collection,
            &ids,
        )
        .await
        .map_err(|e| map_query(who, e))?;
        let w = ItemWrite {
            who,
            collection,
            action: Action::Create,
            ids: &ids,
            touched: Vec::new(),
            full,
            change_set,
            actor: None,
            workflow: None,
            before: HashMap::new(),
            extra: HashMap::from([(id.to_string(), json!({ "restored": true }))]),
        };
        record_items(&self.audit, &mut *conn, w).await
    }

    /// A write with its post-write checks and its activity entry and
    /// revision, on the caller's transaction (typed collections).
    #[allow(clippy::too_many_arguments)]
    async fn write_logged(
        &self,
        conn: &mut PgConnection,
        cx: &Ctx,
        who: &Accountability,
        collection: &str,
        action: Action,
        op: Operation,
        change_set: Option<Uuid>,
    ) -> Result<Output, ApiError> {
        let touched = touched(&op, &cx.scope);
        let out = run_write(&mut *conn, cx, who, collection, action, op).await?;
        if out.rows.is_empty() {
            return Ok(out);
        }
        // Record the write in the activity log (ADR-009) on the caller's
        // transaction, so it commits or rolls back with the change set.
        let ids = row_ids(&out.rows)?;
        let full = if action == Action::Delete {
            HashMap::new()
        } else {
            full_rows(
                &cx.backend,
                &mut *conn,
                &cx.snapshot,
                &cx.vars,
                collection,
                &ids,
            )
            .await
            .map_err(|e| map_query(who, e))?
        };
        let w = ItemWrite {
            who,
            collection,
            action,
            ids: &ids,
            touched,
            full,
            change_set,
            actor: None,
            workflow: None,
            before: HashMap::new(),
            extra: HashMap::new(),
        };
        record_items(&self.audit, &mut *conn, w).await?;
        Ok(out)
    }

    /// Whether `who` may perform `action` on `collection` writing `fields`:
    /// the same permission resolution and field allow-list as a write, without
    /// running anything. `Err` carries a reason for a person to read.
    pub fn check_fields(
        &self,
        who: &Accountability,
        collection: &str,
        action: Action,
        fields: &[String],
    ) -> Result<(), String> {
        let policy = self.auth.policy().snapshot();
        let perm = policy
            .resolve(who, collection, action)
            .ok_or_else(|| format!("no permission to {action} items of '{collection}'"))?;
        for f in fields {
            if RESERVED_FIELDS.contains(&f.as_str()) {
                return Err(format!(
                    "field '{f}' is managed by the server and cannot be set"
                ));
            }
            if !perm.allows_field(f) {
                return Err(format!(
                    "no permission to write field '{f}' of '{collection}' ({action})"
                ));
            }
        }
        Ok(())
    }

    // ------------------------------------------------------ permissions

    /// Resolve the permission and build the scope. One policy snapshot per
    /// request, so all checks of the request agree.
    fn prepare(
        &self,
        who: &Accountability,
        collection: &str,
        action: Action,
    ) -> Result<Ctx, ApiError> {
        self.prepare_with(self.schema.snapshot(), who, collection, action)
    }

    /// [`prepare`](Self::prepare) against a given snapshot.
    fn prepare_with(
        &self,
        snapshot: Arc<SchemaSnapshot>,
        who: &Accountability,
        collection: &str,
        action: Action,
    ) -> Result<Ctx, ApiError> {
        let policy = self.auth.policy().snapshot();
        let perm = policy.resolve(who, collection, action).ok_or_else(|| {
            if who.is_anonymous() {
                ApiError::Unauthenticated
            } else {
                ApiError::forbidden(format!(
                    "you do not have permission to {action} items of '{collection}'"
                ))
            }
        })?;
        let scope = build_scope(&policy, who, collection, action, &perm)?;
        let vars = if who.is_anonymous() {
            VarContext::anonymous()
        } else {
            VarContext::for_user(who.user_id, who.role_id)
        };
        let backend = self.backend(&snapshot, collection)?;
        Ok(Ctx {
            snapshot,
            backend,
            perm,
            scope,
            vars,
        })
    }
}

impl Enforcer {
    /// The items a create or update references through typed relations
    /// (`author_id`, the ids of `tags`) must be items the caller may read:
    /// one the caller cannot see is answered exactly like one that does not
    /// exist, `400 invalid_reference`, so a write can never be used to probe
    /// for hidden items (ADR-019 B2). One read per relation written, and
    /// only when the caller's read scope on the target is restricted (the
    /// foreign key answers for everything else).
    fn references(
        &self,
        cx: &Ctx,
        who: &Accountability,
        op: &Operation,
    ) -> Result<Vec<VisibleItems>, ApiError> {
        let mut found = Vec::new();
        let records: Vec<&Record> = match op {
            Operation::Create(c) => c.items.iter().collect(),
            Operation::Update(u) => vec![&u.patch],
            _ => return Ok(found),
        };
        let Some(def) = cx.snapshot.collection(op.collection()) else {
            return Ok(found);
        };
        if def.relations.is_empty() || who.is_effective_admin() {
            return Ok(found);
        }
        let policy = self.auth.policy().snapshot();
        for r in &def.relations {
            let field = r.fk_field().unwrap_or_else(|| r.name.clone());
            let mut ids: Vec<String> = Vec::new();
            for rec in &records {
                match rec.get(&field) {
                    Some(Value::String(id)) => ids.push(id.clone()),
                    Some(Value::Array(list)) => {
                        ids.extend(list.iter().filter_map(Value::as_str).map(str::to_string))
                    }
                    _ => {}
                }
            }
            // Malformed ids are the compiler's to report (`invalid_value`).
            ids.retain(|id| Uuid::parse_str(id).is_ok());
            ids.sort();
            ids.dedup();
            if ids.is_empty() {
                continue;
            }
            let Some(perm) = policy.resolve(who, &r.target, Action::Read) else {
                return Err(ApiError::Query(QueryError::InvalidReference {
                    field,
                    relation: r.name.clone(),
                    target: r.target.clone(),
                }));
            };
            let mut scope = build_scope(&policy, who, &r.target, Action::Read, &perm)?;
            if let Some(visible) = self.visibility(who, &cx.snapshot, &r.target)? {
                scope.filter = Filter::and(scope.filter.take(), Some(visible));
            }
            let Some(row_filter) = scope.filter.filter(|f| !f.is_empty()) else {
                continue;
            };
            found.push(VisibleItems {
                collection: r.target.clone(),
                ids,
                filter: row_filter,
                field,
                relation: r.name.clone(),
            });
        }
        Ok(found)
    }

    /// [`references`](Self::references), checked on the caller's transaction.
    async fn check_references(
        &self,
        conn: &mut PgConnection,
        cx: &Ctx,
        who: &Accountability,
        op: &Operation,
    ) -> Result<(), ApiError> {
        let references = self.references(cx, who, op)?;
        contentera_connect::check_visible(conn, &cx.snapshot, &references, &cx.vars)
            .await
            .map_err(|e| map_query(who, e))
    }

    /// Put the caller's read scope on every collection `filter` reaches
    /// through relation paths (`author.name`) into `cx.scope.related`, so
    /// that the compiler applies the related collection's row filter,
    /// workflow visibility and readable fields inside the path (ADR-019 B2).
    /// A related collection the caller may not read is left out: a path into
    /// it is refused. Administrators are unrestricted.
    fn relate(
        &self,
        who: &Accountability,
        cx: &mut Ctx,
        collection: &str,
        filter: Option<&Filter>,
    ) -> Result<(), ApiError> {
        let Some(filter) = filter else {
            return Ok(());
        };
        let targets = contentera_query::related_collections(&cx.snapshot, collection, filter);
        if targets.is_empty() || who.is_effective_admin() {
            return Ok(());
        }
        let policy = self.auth.policy().snapshot();
        let mut related = std::collections::BTreeMap::new();
        for t in targets {
            let Some(perm) = policy.resolve(who, &t, Action::Read) else {
                continue;
            };
            let mut scope = build_scope(&policy, who, &t, Action::Read, &perm)?;
            if let Some(visible) = self.visibility(who, &cx.snapshot, &t)? {
                scope.filter = Filter::and(scope.filter.take(), Some(visible));
            }
            related.insert(t, scope);
        }
        cx.scope.related = Some(related);
        Ok(())
    }

    /// The backend of `collection`. An unknown collection is served by the
    /// typed backend, which answers `404 unknown_collection` as it always did.
    fn backend(
        &self,
        snapshot: &Arc<SchemaSnapshot>,
        collection: &str,
    ) -> Result<Backend, ApiError> {
        let def = snapshot.collection(collection);
        // Hybrid collections, and flex collections whose content workflow
        // keeps draft versions in the main database, need both databases.
        let split = def.is_some_and(|c| c.is_hybrid() || (c.is_flex() && c.has_workflow()));
        match def.map(|c| c.mode) {
            Some(CollectionMode::Flex | CollectionMode::Hybrid) => match &self.flex {
                Some(f) if !f.is_available() => Err(ApiError::http(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "flex_unavailable",
                    format!(
                        "'{collection}' is a flex collection and the flex database is unreachable right now, retry shortly"
                    ),
                )),
                Some(f) if split => Ok(Backend::Split(
                    hybrid::Split::new(
                        self.schema.pool().clone(),
                        f.clone(),
                        def.is_some_and(|c| c.is_hybrid()),
                        collection,
                    ),
                    snapshot.clone(),
                )),
                Some(f) => Ok(Backend::Flex(
                    f.clone(),
                    Arc::new(Repair {
                        main: self.schema.pool().clone(),
                        snapshot: snapshot.clone(),
                        collection: collection.to_string(),
                    }),
                )),
                None => Err(ApiError::http(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "flex_unavailable",
                    format!(
                        "'{collection}' is a flex collection but this server has no flex database (CONTENTERA_FLEX_DATABASE_URL)"
                    ),
                )),
            },
            _ => Ok(Backend::Typed(
                self.connect.clone(),
                self.schema.pool().clone(),
            )),
        }
    }
}

/// The answer when the flex database is unreachable.
fn flex_down(collection: &str) -> ApiError {
    ApiError::http(
        StatusCode::SERVICE_UNAVAILABLE,
        "flex_unavailable",
        format!(
            "'{collection}' keeps its data in the flex database, which is unreachable right now, retry shortly"
        ),
    )
}

/// The write itself and its post-write checks, on the caller's transaction.
async fn run_write(
    conn: &mut PgConnection,
    cx: &Ctx,
    who: &Accountability,
    collection: &str,
    action: Action,
    op: Operation,
) -> Result<Output, ApiError> {
    let mut op = op;
    reject_managed(&cx.snapshot, &op)?;
    default_status(&cx.snapshot, &mut op);
    let out = cx
        .backend
        .run_in(
            &mut *conn,
            &cx.snapshot,
            op,
            cx.scope.clone(),
            cx.vars.clone(),
        )
        .await
        .map_err(|e| map_query(who, e))?;
    if matches!(action, Action::Create | Action::Update) && !out.rows.is_empty() {
        let ids = row_ids(&out.rows)?;
        check_written(conn, cx, collection, &ids)
            .await
            .map_err(|e| match e {
                CheckError::Query(q) => map_query(who, q),
                CheckError::Api(a) => a,
            })?;
    }
    Ok(out)
}

fn build_scope(
    policy: &PolicySnapshot,
    who: &Accountability,
    collection: &str,
    action: Action,
    perm: &ResolvedPermission,
) -> Result<Scope, ApiError> {
    // What comes back from a write is limited by the *read* permission; a role
    // that cannot read gets only the system columns.
    let readable_fields = if action == Action::Read {
        perm.fields.clone()
    } else {
        match policy.resolve(who, collection, Action::Read) {
            Some(r) => r.fields,
            None => Some(Vec::new()),
        }
    };
    let writes = matches!(action, Action::Create | Action::Update);
    let filter = match perm.filter.as_ref() {
        Some(v) => Some(
            Filter::from_json(v)
                .map_err(|e| ApiError::internal(format!("stored permission filter: {e}")))?,
        ),
        None => None,
    };
    Ok(Scope {
        filter,
        readable_fields,
        writable_fields: if writes { perm.fields.clone() } else { None },
        presets: if writes {
            perm.presets.as_object().cloned().unwrap_or_default()
        } else {
            Record::new()
        },
        related: None,
    })
}

enum CheckError {
    Query(QueryError),
    Api(ApiError),
}

impl From<QueryError> for CheckError {
    fn from(e: QueryError) -> Self {
        CheckError::Query(e)
    }
}

/// Fields a write sets, for the activity log's delta.
fn touched(op: &Operation, scope: &Scope) -> Vec<String> {
    let mut fields: Vec<String> = match op {
        Operation::Update(u) => u.patch.keys().cloned().collect(),
        _ => Vec::new(),
    };
    fields.extend(scope.presets.keys().cloned());
    fields.sort();
    fields.dedup();
    fields
}

/// The permission's `validation` rule, `None` when it asks for nothing.
fn validation(perm: &ResolvedPermission) -> Result<Option<Filter>, ApiError> {
    let Some(v) = &perm.validation else {
        return Ok(None);
    };
    let f = Filter::from_json(v)
        .map_err(|e| ApiError::internal(format!("stored permission validation: {e}")))?;
    Ok(Some(f).filter(|f| !f.is_empty()))
}

fn outside_scope() -> ApiError {
    ApiError::forbidden("the written data falls outside the rows your permission covers")
}

fn validation_failed(rows: u64) -> ApiError {
    ApiError::http(
        StatusCode::BAD_REQUEST,
        "validation_failed",
        "the data does not satisfy the validation rule of your permission",
    )
    .with_details(json!({ "rows": rows }))
}

/// The post-write checks: the rows just written (visible to this transaction
/// only) must satisfy the permission's row filter and its `validation`.
async fn check_written(
    conn: &mut PgConnection,
    cx: &Ctx,
    collection: &str,
    ids: &[Uuid],
) -> Result<(), CheckError> {
    let scope_filter = cx.scope.filter.as_ref().filter(|f| !f.is_empty());
    let validation = validation(&cx.perm).map_err(CheckError::Api)?;
    if scope_filter.is_none() && validation.is_none() {
        return Ok(());
    }
    for chunk in ids.chunks(contentera_query::MAX_BATCH) {
        let id_filter = Filter::from_json(&json!({ "id": { "_in": chunk } }))?;
        if let Some(sf) = scope_filter {
            let n = count(conn, cx, collection, id_filter.clone(), Some(sf.clone())).await?;
            if n != chunk.len() as u64 {
                return Err(CheckError::Api(outside_scope()));
            }
        }
        if let Some(v) = &validation {
            let both = Filter::And(vec![id_filter.clone(), v.clone()]);
            let n = count(conn, cx, collection, both, None).await?;
            if n != chunk.len() as u64 {
                return Err(CheckError::Api(validation_failed(chunk.len() as u64 - n)));
            }
        }
    }
    Ok(())
}

/// Number of rows among `filter` that also satisfy `scope_filter`.
async fn count(
    conn: &mut PgConnection,
    cx: &Ctx,
    collection: &str,
    filter: Filter,
    scope_filter: Option<Filter>,
) -> Result<u64, QueryError> {
    let mut op = ReadOp::new(collection);
    op.filter = Some(filter);
    op.limit = 0;
    op.total_count = true;
    let scope = Scope {
        filter: scope_filter,
        ..Scope::default()
    };
    let out = cx
        .backend
        .run_in(
            conn,
            &cx.snapshot,
            Operation::Read(op),
            scope,
            cx.vars.clone(),
        )
        .await?;
    Ok(out.total_count.unwrap_or(0))
}

fn row_ids(rows: &[Record]) -> Result<Vec<Uuid>, ApiError> {
    rows.iter()
        .map(|r| {
            r.get("id")
                .and_then(Value::as_str)
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| ApiError::internal("written row without id"))
        })
        .collect()
}

/// The filter that selects the rows of an update or delete.
fn target_filter(op: &Operation) -> Option<&Filter> {
    match op {
        Operation::Update(UpdateOp {
            target: Target::Filter(f),
            ..
        })
        | Operation::Delete(DeleteOp {
            target: Target::Filter(f),
            ..
        }) => Some(f),
        _ => None,
    }
}

/// `id`, `created_at` and `updated_at` are the server's.
pub fn reject_reserved(item: &Record) -> Result<(), ApiError> {
    for f in RESERVED_FIELDS {
        if item.contains_key(f) {
            return Err(ApiError::invalid_value(
                f,
                format!("field '{f}' is managed by the server and cannot be set"),
            ));
        }
    }
    Ok(())
}

/// The managed workflow fields (`status`, `published_at`, `publish_at`,
/// `unpublish_at`) change only through publish / unpublish / schedule, which
/// need the `publish` permission; `create` and `update` refuse them.
fn reject_managed(snapshot: &SchemaSnapshot, op: &Operation) -> Result<(), ApiError> {
    let Some(def) = snapshot
        .collection(op.collection())
        .filter(|c| c.has_workflow())
    else {
        return Ok(());
    };
    let records: Vec<&Record> = match op {
        Operation::Create(c) => c.items.iter().collect(),
        Operation::Update(u) => vec![&u.patch],
        _ => return Ok(()),
    };
    for r in records {
        if let Some(f) = contentera_schema::workflow::FIELDS
            .into_iter()
            .find(|f| r.contains_key(*f))
        {
            return Err(ApiError::invalid_value(
                f,
                format!(
                    "field '{f}' is managed by the content workflow of '{}': use publish, unpublish or schedule",
                    def.name
                ),
            ));
        }
    }
    Ok(())
}

/// New items of a workflow collection are drafts. Written explicitly rather
/// than left to a column default: a flex collection that got its workflow
/// later reads items without a stored status as published (the status
/// attribute's default is `published` there, see `flex.rs`).
fn default_status(snapshot: &SchemaSnapshot, op: &mut Operation) {
    if !snapshot
        .collection(op.collection())
        .is_some_and(|c| c.has_workflow())
    {
        return;
    }
    if let Operation::Create(c) = op {
        for item in &mut c.items {
            item.insert(
                contentera_schema::workflow::STATUS.into(),
                Value::String(contentera_schema::workflow::DRAFT.into()),
            );
        }
    }
}

fn map_query(who: &Accountability, e: QueryError) -> ApiError {
    match e {
        // A permission that needs `$CURRENT_USER` cannot apply to nobody.
        QueryError::UnresolvedVariable(_) if who.is_anonymous() => ApiError::Unauthenticated,
        other => ApiError::Query(other),
    }
}

fn db_error(e: sqlx::Error) -> ApiError {
    ApiError::Query(QueryError::from(e))
}

/// The machine codes a restore can fail with, as `'static` strings.
fn static_code(code: &str) -> &'static str {
    match code {
        "conflict" => "conflict",
        "unknown_collection" => "unknown_collection",
        "unknown_field" => "unknown_field",
        "invalid_value" => "invalid_value",
        _ => "internal_error",
    }
}

pub fn not_found_item() -> ApiError {
    ApiError::http(StatusCode::NOT_FOUND, "not_found", "item not found")
}

/// Every column of the rows `ids`, keyed by id, read without any scope on the
/// write's own connection (for the revision snapshot).
async fn full_rows(
    backend: &Backend,
    conn: &mut PgConnection,
    snapshot: &SchemaSnapshot,
    vars: &VarContext,
    collection: &str,
    ids: &[Uuid],
) -> Result<HashMap<String, Record>, QueryError> {
    let mut out = HashMap::with_capacity(ids.len());
    for chunk in ids.chunks(contentera_query::MAX_BATCH) {
        let mut op = ReadOp::new(collection);
        op.filter = Some(Filter::from_json(&json!({ "id": { "_in": chunk } }))?);
        op.limit = chunk.len() as u32;
        let rows = backend
            .run_in(
                conn,
                snapshot,
                Operation::Read(op),
                Scope::unrestricted(),
                vars.clone(),
            )
            .await?
            .rows;
        for row in rows {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                out.insert(id.to_string(), row);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(v: Value) -> Record {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn system_columns_cannot_be_set() {
        assert!(reject_reserved(&record(json!({"title": "x"}))).is_ok());
        for f in RESERVED_FIELDS {
            let err = reject_reserved(&record(json!({ f: 1 }))).unwrap_err();
            assert!(
                matches!(&err, ApiError::Http { code: "invalid_value", details: Some(d), .. } if d["field"] == f),
                "{f}: {err:?}"
            );
        }
    }

    #[test]
    fn row_ids_requires_ids() {
        let id = Uuid::new_v4();
        let rows = vec![record(json!({"id": id.to_string(), "title": "x"}))];
        assert_eq!(row_ids(&rows).unwrap(), vec![id]);
        assert!(row_ids(&[record(json!({"title": "x"}))]).is_err());
        assert!(row_ids(&[record(json!({"id": "nope"}))]).is_err());
    }

    #[test]
    fn scope_is_built_from_the_permission() {
        let policy = PolicySnapshot::new([]);
        let who = Accountability::anonymous();
        let perm = ResolvedPermission {
            fields: Some(vec!["title".into()]),
            filter: Some(json!({"owner": "$CURRENT_USER"})),
            validation: None,
            presets: json!({"owner": "$CURRENT_USER"}),
        };
        // read: fields apply to reading, presets are not used
        let s = build_scope(&policy, &who, "article", Action::Read, &perm).unwrap();
        assert_eq!(s.readable_fields, Some(vec!["title".into()]));
        assert!(s.writable_fields.is_none() && s.presets.is_empty() && s.filter.is_some());
        // create: fields apply to writing; with no read permission nothing is readable
        let s = build_scope(&policy, &who, "article", Action::Create, &perm).unwrap();
        assert_eq!(s.writable_fields, Some(vec!["title".into()]));
        assert_eq!(s.readable_fields, Some(vec![]));
        assert_eq!(s.presets.len(), 1);
        // delete: neither writable fields nor presets
        let s = build_scope(&policy, &who, "article", Action::Delete, &perm).unwrap();
        assert!(s.writable_fields.is_none() && s.presets.is_empty());
        // a stored filter that does not parse is a server problem, not a client one
        let broken = ResolvedPermission {
            filter: Some(json!({"a": {"_wat": 1}})),
            ..perm
        };
        assert!(matches!(
            build_scope(&policy, &who, "article", Action::Read, &broken),
            Err(ApiError::Http {
                code: "internal_error",
                ..
            })
        ));
    }

    #[test]
    fn unresolved_variable_for_anonymous_means_login() {
        let anon = Accountability::anonymous();
        let e = map_query(
            &anon,
            QueryError::UnresolvedVariable("$CURRENT_USER".into()),
        );
        assert!(matches!(e, ApiError::Unauthenticated));
        let mut user = Accountability::anonymous();
        user.user_id = Uuid::new_v4();
        let e = map_query(
            &user,
            QueryError::UnresolvedVariable("$CURRENT_ROLE".into()),
        );
        assert!(matches!(
            e,
            ApiError::Query(QueryError::UnresolvedVariable(_))
        ));
    }
}
