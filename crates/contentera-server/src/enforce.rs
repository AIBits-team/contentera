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
//! Items are read and saved through Database Connect (`contentera_connect`,
//! ADR-036), which knows where a collection keeps them. Every write is one
//! [`SavePackage`]. Change sets bring their own transaction, on which the same
//! package is run.

use std::sync::Arc;

use axum::http::StatusCode;
use contentera_audit::{Actor, AuditService};
use contentera_auth::{Accountability, Action, AuthService, PolicySnapshot, ResolvedPermission};
use contentera_changeset::{NoStores, Stores};
use contentera_connect::{
    Author, Connect, PostgresConnector, ReadRequest, SaveError, SavePackage, Saved, VisibleItems,
    Write,
};
use contentera_flex::FlexStore;
use contentera_query::{
    CreateOp, DeleteOp, FieldSelector, Filter, ItemKey, Operation, Output, QueryError, ReadOp,
    Record, Scope, SortSpec, Target, UpdateOp, VarContext,
};
use contentera_schema::{SchemaService, SchemaSnapshot};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{changesets::FlexSide, error::ApiError};

mod versions;
mod workflow;

pub use contentera_connect::hybrid::{MAX_ID_SET as HYBRID_MAX_ID_SET, testing as hybrid_testing};

pub use contentera_query::{ItemVersion, WorkflowOp};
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
    /// What `connect` stands for, for the saves on a change set's own
    /// transaction.
    main: PostgresConnector,
}

/// Everything resolved for one operation.
struct Ctx {
    snapshot: Arc<SchemaSnapshot>,
    perm: ResolvedPermission,
    scope: Scope,
    vars: VarContext,
}

impl Enforcer {
    pub fn new(schema: SchemaService, auth: AuthService) -> Self {
        let audit = AuditService::new(schema.pool().clone());
        let main = PostgresConnector::new(schema.pool().clone());
        Enforcer {
            schema,
            auth,
            audit,
            connect: Connect::new(Arc::new(main.clone())),
            main,
        }
    }

    /// The activity log this enforcer records writes in.
    pub fn audit(&self) -> &AuditService {
        &self.audit
    }

    /// Serve flex and hybrid collections from this store.
    pub fn with_flex(mut self, flex: Option<FlexStore>) -> Self {
        self.main = self.main.with_flex(flex);
        self.connect = Connect::new(Arc::new(self.main.clone()));
        self
    }

    /// Replay the flex part of committed hybrid writes whose flex commit was
    /// lost (ADR-023); returns how many items were repaired.
    pub async fn repair_hybrid(&self) -> Result<u64, ApiError> {
        Ok(self.main.repair(&self.schema.snapshot()).await?)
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
        let mut out = self.fetch(&cx, op).await.map_err(|e| map_query(who, e))?;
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

    async fn fetch(&self, cx: &Ctx, op: ReadOp) -> Result<Output, QueryError> {
        let request = ReadRequest {
            op,
            scope: cx.scope.clone(),
            vars: cx.vars.clone(),
        };
        self.connect.read(&cx.snapshot, request).await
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
    ) -> Result<Saved, ApiError> {
        reject_reserved(&patch)?;
        let op = Operation::Update(UpdateOp {
            collection: collection.to_string(),
            target,
            patch,
        });
        self.write(who, collection, Action::Update, op, expected_draft_version)
            .await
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
            .rows)
    }

    /// Run a write together with its post-write checks and its activity
    /// entries, all or nothing.
    async fn write(
        &self,
        who: &Accountability,
        collection: &str,
        action: Action,
        op: Operation,
        expected_draft_version: Option<i64>,
    ) -> Result<Saved, ApiError> {
        let mut cx = self.prepare(who, collection, action)?;
        self.relate(who, &mut cx, collection, target_filter(&op))?;
        if expected_draft_version.is_some() {
            if !has_workflow(&cx.snapshot, collection) {
                return Err(ApiError::invalid_operation(format!(
                    "'{collection}' has no draft versions: expected_draft_version does not apply"
                )));
            }
            if !matches!(&op, Operation::Update(u) if matches!(u.target, Target::Id(_))) {
                return Err(ApiError::invalid_operation(
                    "expected_draft_version applies to updating one item",
                ));
            }
        }
        let package = self.items(&cx, who, op, expected_draft_version, None)?;
        self.save(&cx.snapshot, who, package).await
    }

    /// The package of a create, update or delete.
    fn items(
        &self,
        cx: &Ctx,
        who: &Accountability,
        mut op: Operation,
        expected: Option<i64>,
        change_set: Option<Uuid>,
    ) -> Result<SavePackage, ApiError> {
        let references = self.references(cx, who, &op)?;
        reject_managed(&cx.snapshot, &op)?;
        default_status(&cx.snapshot, &mut op);
        let collection = op.collection().to_string();
        let write = Write::Items { op, expected };
        Ok(SavePackage {
            references,
            validation: validation(&cx.perm)?,
            ..package(cx, who, &collection, write, change_set)
        })
    }

    async fn save(
        &self,
        snapshot: &SchemaSnapshot,
        who: &Accountability,
        p: SavePackage,
    ) -> Result<Saved, ApiError> {
        let collection = p.collection.clone();
        self.connect
            .save(snapshot, p)
            .await
            .map_err(|e| save_error(who, &collection, e))
    }

    /// Run a package on a change set's transaction. Nothing is committed
    /// here.
    async fn save_in(
        &self,
        conn: &mut PgConnection,
        stores: &dyn Stores,
        cx: &Ctx,
        who: &Accountability,
        p: SavePackage,
    ) -> Result<Saved, ApiError> {
        self.main
            .save_in(conn, FlexSide::of(stores), &cx.snapshot, &p)
            .await
            .map_err(|e| save_error(who, &p.collection, e))
    }

    /// Run a write and its post-write checks on a transaction owned by the
    /// caller, compiled against `snapshot`. Nothing is committed here. Used by
    /// change sets, whose writes share one transaction (on the main pool) with
    /// schema changes, so `snapshot` may hold uncommitted collections and
    /// fields. Items of flex and hybrid collections are written on the flex
    /// side of `stores` (the run's [`FlexSide`]), which commits after the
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
    ) -> Result<Saved, ApiError> {
        let mut cx = self.prepare_with(snapshot, who, collection, action)?;
        self.relate(who, &mut cx, collection, target_filter(&op))?;
        let package = self.items(&cx, who, op, None, change_set)?;
        self.save_in(conn, stores, &cx, who, package).await
    }

    /// The stores a change set run writes besides its transaction: the flex
    /// side when this server has a flex database.
    pub fn change_set_stores(&self) -> Arc<dyn Stores> {
        match self.main.change_set_side() {
            Some(side) => Arc::new(FlexSide(side)),
            None => Arc::new(NoStores),
        }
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
        let side = FlexSide::of(stores);
        Ok(self
            .main
            .read_item_in(conn, side, &snapshot, collection, key, fields)
            .await?)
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
        if !inserted && def.is_hybrid() {
            let mut typed = data.clone();
            typed.retain(|k, _| !def.stores_in_flex(k));
            contentera_changeset::insert_row(&mut *conn, &snapshot, collection, &typed)
                .await
                .map_err(|e| {
                    ApiError::http(
                        StatusCode::from_u16(e.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                        static_code(&e.code),
                        e.message,
                    )
                })?;
        }
        let by = author(who, change_set);
        let claim = contentera_db::idempotency::current();
        let side = FlexSide::of(stores);
        self.main
            .restore_in(
                conn,
                side,
                &snapshot,
                collection,
                id,
                data,
                by,
                claim.as_ref(),
            )
            .await
            .map_err(|e| save_error(who, collection, e))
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
        Ok(Ctx {
            snapshot,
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
}

fn has_workflow(snapshot: &SchemaSnapshot, collection: &str) -> bool {
    snapshot
        .collection(collection)
        .is_some_and(|c| c.has_workflow())
}

fn author(who: &Accountability, change_set: Option<Uuid>) -> Author {
    Author {
        actor: Actor::from_accountability(who),
        ip: who.ip.clone(),
        change_set,
    }
}

/// `write` as the caller of `cx`.
fn package(
    cx: &Ctx,
    who: &Accountability,
    collection: &str,
    write: Write,
    change_set: Option<Uuid>,
) -> SavePackage {
    SavePackage {
        collection: collection.to_string(),
        write,
        scope: cx.scope.clone(),
        vars: cx.vars.clone(),
        references: Vec::new(),
        validation: None,
        by: author(who, change_set),
        claim: contentera_db::idempotency::current(),
    }
}

/// The API's answer to a refused save.
fn save_error(who: &Accountability, collection: &str, e: SaveError) -> ApiError {
    match e {
        SaveError::Query(q) => map_query(who, q),
        SaveError::OutsideScope => {
            ApiError::forbidden("the written data falls outside the rows your permission covers")
        }
        SaveError::ValidationFailed { rows } => ApiError::http(
            StatusCode::BAD_REQUEST,
            "validation_failed",
            "the data does not satisfy the validation rule of your permission",
        )
        .with_details(json!({ "rows": rows })),
        SaveError::Superseded => crate::idempotency::superseded(),
        SaveError::NotFound => not_found_item(),
        SaveError::VersionConflict { expected, current } => {
            versions::version_conflict(expected, current)
        }
        SaveError::DraftInvalid { item, cause } => {
            versions::draft_invalid(collection, item, &cause)
        }
        SaveError::NothingToPublish => ApiError::http(
            StatusCode::CONFLICT,
            "invalid_state",
            "an item that is already published has nothing to publish: save a draft version of it first (update it), or schedule only its unpublish_at",
        ),
        SaveError::ScheduleOrder => ApiError::invalid_value(
            contentera_schema::workflow::UNPUBLISH_AT,
            "unpublish_at must be after publish_at",
        ),
        e @ (SaveError::Activity(_) | SaveError::Internal(_)) => ApiError::internal(e.to_string()),
    }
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

/// The permission's `validation` rule, `None` when it asks for nothing.
fn validation(perm: &ResolvedPermission) -> Result<Option<Filter>, ApiError> {
    let Some(v) = &perm.validation else {
        return Ok(None);
    };
    let f = Filter::from_json(v)
        .map_err(|e| ApiError::internal(format!("stored permission validation: {e}")))?;
    Ok(Some(f).filter(|f| !f.is_empty()))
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
    if !has_workflow(snapshot, op.collection()) {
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
