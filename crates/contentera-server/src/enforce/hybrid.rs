//! Collections whose items live (partly) in the flex database and need a
//! transaction on both databases: hybrid collections (ADR-023) and flex
//! collections with content versions.
//!
//! A [`Split`] backend runs every operation of one request on a transaction
//! of the main database (the caller's, where drafts, the activity log and,
//! for a hybrid collection, the typed table live) plus a *side* transaction
//! on the flex database that it opens on first use and that
//! [`Split::commit`] ends.
//!
//! **Hybrid collections.** The typed fields are columns of `c_<name>`; the
//! fields declared `storage: flex` (and, with `infer_attributes`, inferred
//! ones) are attributes of a flex collection of the same name, on an entity
//! with the same id. Reads run on the typed table and fetch the flex parts of
//! the page by id; a filter or sort on flex fields runs on the flex side
//! first and becomes an id set (at most [`MAX_ID_SET`] ids). Writes split the
//! item by field.
//!
//! **Consistency between the two stores.** The main database's commit is the
//! commit point of a hybrid write. Before it, the flex part of every item the
//! write touched is recorded (as it is in the uncommitted side transaction)
//! in `ochna_hybrid_redo`, in the main transaction; then the main transaction
//! commits, then the side transaction, then the redo rows are deleted.
//!
//! * A failure before the main commit (a refused flex value, a unique
//!   conflict on either side, the flex database unreachable) rolls both back:
//!   nothing was written.
//! * A failure between the two commits (lost flex connection, crash) leaves
//!   the redo rows. Readers outside a write see the recorded flex part (the
//!   redo row is overlaid on the rows read), and the flex side is repaired by
//!   replaying the row: before every write to the collection, and by every
//!   node's periodic repair. Until then a filter or sort on flex fields may
//!   still see the old flex values.
//!
//! A replay locks the item's typed row first, as every write does before it
//! touches the flex side, so a replay and a new write of the same item are
//! serialised and a replay never overwrites a newer write.

use std::collections::BTreeSet;

use contentera_schema::CollectionDef;
use serde_json::Map;
use tokio::sync::{Mutex, MutexGuard};
use tracing::{debug, warn};

use super::*;

/// Most ids an intermediate id set of a hybrid read may hold (a filter on
/// flex fields combined with a sort on typed fields, or the reverse).
pub const MAX_ID_SET: usize = 1000;

/// Pending redo rows replayed per repair round.
const REPAIR_BATCH: i64 = 100;

const SYSTEM: [&str; 3] = ["id", "created_at", "updated_at"];

/// See the module documentation.
#[derive(Clone)]
pub(super) struct Split {
    pub main: PgPool,
    pub flex: FlexStore,
    /// A hybrid collection (otherwise a flex collection with versions).
    pub hybrid: bool,
    pub collection: String,
    side: Arc<Mutex<Side>>,
}

#[derive(Default)]
struct Side {
    tx: Option<Transaction<'static, Postgres>>,
    /// Items whose flex part this request wrote (hybrid).
    touched: BTreeSet<Uuid>,
}

impl Side {
    fn conn(&mut self) -> &mut PgConnection {
        self.tx.as_mut().expect("side transaction is open")
    }
}

impl Split {
    pub fn new(main: PgPool, flex: FlexStore, hybrid: bool, collection: &str) -> Self {
        Split {
            main,
            flex,
            hybrid,
            collection: collection.to_string(),
            side: Arc::default(),
        }
    }

    /// The side transaction, opened on first use.
    async fn side(&self) -> Result<MutexGuard<'_, Side>, QueryError> {
        let mut g = self.side.lock().await;
        if g.tx.is_none() {
            let tx = self.flex.pool().begin().await.inspect_err(|e| {
                if contentera_db::is_unavailable(e) {
                    self.flex.set_available(false);
                }
            })?;
            g.tx = Some(tx);
        }
        Ok(g)
    }

    /// A read outside any transaction.
    pub async fn run(
        &self,
        snapshot: &SchemaSnapshot,
        op: Operation,
        scope: Scope,
        vars: VarContext,
    ) -> Result<Output, QueryError> {
        let Operation::Read(r) = op else {
            return Err(QueryError::Internal("writes need a transaction".into()));
        };
        if !self.hybrid {
            return self.flex.execute(Operation::Read(r), scope, vars).await;
        }
        let def = hybrid_def(snapshot, &r.collection)?;
        let mut main = self.main.acquire().await?;
        let mut fc = self.flex.pool().acquire().await.inspect_err(|e| {
            if contentera_db::is_unavailable(e) {
                self.flex.set_available(false);
            }
        })?;
        let mut out = read(
            &mut main, &mut fc, &self.flex, snapshot, def, r, scope, vars,
        )
        .await?;
        overlay_redo(&mut main, def, &mut out.rows).await?;
        Ok(out)
    }

    /// An operation on the request's main transaction `conn` and the side
    /// transaction.
    pub async fn run_in(
        &self,
        conn: &mut PgConnection,
        snapshot: &SchemaSnapshot,
        op: Operation,
        scope: Scope,
        vars: VarContext,
    ) -> Result<Output, QueryError> {
        let mut g = self.side().await?;
        if !self.hybrid {
            return self.flex.execute_in(g.conn(), op, scope, vars).await;
        }
        let def = hybrid_def(snapshot, op.collection())?;
        let side = &mut *g;
        let fc = side.tx.as_mut().expect("open");
        match op {
            Operation::Read(r) => read(conn, fc, &self.flex, snapshot, def, r, scope, vars).await,
            op => {
                write(
                    conn,
                    fc,
                    &self.flex,
                    snapshot,
                    def,
                    op,
                    scope,
                    vars,
                    &mut side.touched,
                )
                .await
            }
        }
    }

    /// Lock the flex entities `ids` (flex collections with versions) and
    /// return their ids and statuses (no status: `published`, as the
    /// workflow's visibility reads it).
    pub async fn lock_entities(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, String)>, QueryError> {
        let mut g = self.side().await?;
        let locked = self
            .flex
            .lock_entities(g.conn(), &self.collection, ids)
            .await?;
        if locked.is_empty() {
            return Ok(Vec::new());
        }
        let mut op = ReadOp::new(&self.collection);
        op.filter = Some(Filter::from_json(&json!({ "id": { "_in": locked } }))?);
        op.fields = Some(vec![
            FieldSelector::field("id"),
            FieldSelector::field(contentera_schema::workflow::STATUS),
        ]);
        op.limit = locked.len() as u32;
        let rows = self
            .flex
            .execute_in(
                g.conn(),
                Operation::Read(op),
                Scope::unrestricted(),
                VarContext::anonymous(),
            )
            .await?
            .rows;
        let mut out: Vec<(Uuid, String)> = rows
            .iter()
            .filter_map(|r| {
                let id = r.get("id").and_then(Value::as_str)?;
                let status = r
                    .get(contentera_schema::workflow::STATUS)
                    .and_then(Value::as_str)
                    .unwrap_or(contentera_schema::workflow::PUBLISHED);
                Some((Uuid::parse_str(id).ok()?, status.to_string()))
            })
            .collect();
        out.sort_by_key(|(i, _)| *i);
        Ok(out)
    }

    /// `SAVEPOINT` / `ROLLBACK TO` / `RELEASE` on the side transaction too.
    pub async fn side_sql(&self, sql: &str) -> Result<(), ApiError> {
        let mut g = self.side().await.map_err(ApiError::Query)?;
        sqlx::query(sqlx::AssertSqlSafe(sql.to_string()))
            .execute(g.conn())
            .await
            .map_err(db_error)?;
        Ok(())
    }

    /// End the request: see the module documentation for the order.
    pub async fn commit(&self, main: Transaction<'static, Postgres>) -> Result<(), ApiError> {
        let mut g = self.side.lock().await;
        let side = g.tx.take();
        let touched = std::mem::take(&mut g.touched);
        drop(g);
        let Some(mut side) = side else {
            return main.commit().await.map_err(db_error);
        };
        if !self.hybrid {
            // The flex data commit first; drafts and the log follow (as
            // for flex writes: only a crash between the two can lose a log
            // entry or leave an applied draft pending).
            crate::idempotency::mark_possible(&self.main).await?;
            side.commit().await.map_err(|e| self.flex_error(e))?;
            return main.commit().await.map_err(db_error);
        }
        if touched.is_empty() {
            main.commit().await.map_err(db_error)?;
            let _ = side.commit().await;
            return Ok(());
        }
        let mut main = main;
        let ids: Vec<Uuid> = touched.into_iter().collect();
        let states = flex_states(&mut side, &self.flex, &self.collection, &ids)
            .await
            .map_err(ApiError::Query)?;
        let token = Uuid::new_v4();
        let st: Vec<Option<Value>> = ids
            .iter()
            .map(|i| states.get(i).cloned().map(Value::Object))
            .collect();
        sqlx::query(
            "INSERT INTO ochna_hybrid_redo (collection, item_key, token, state) \
             SELECT $1, t.k, $2, t.s FROM UNNEST($3::uuid[], $4::jsonb[]) AS t(k, s) \
             ON CONFLICT (collection, item_key) DO UPDATE SET token = EXCLUDED.token, \
               state = EXCLUDED.state, created_at = now(), attempts = 0, last_error = NULL",
        )
        .bind(&self.collection)
        .bind(token)
        .bind(&ids)
        .bind(&st)
        .execute(&mut *main)
        .await
        .map_err(db_error)?;
        main.commit().await.map_err(db_error)?;
        if testing::take_failure(&self.collection) {
            warn!(collection = %self.collection, "test failpoint: the flex commit of a hybrid write is lost");
            drop(side);
            return Ok(());
        }
        match side.commit().await {
            Ok(()) => {
                if let Err(e) = sqlx::query(
                    "DELETE FROM ochna_hybrid_redo WHERE collection = $1 AND token = $2",
                )
                .bind(&self.collection)
                .bind(token)
                .execute(&self.main)
                .await
                {
                    debug!(error = %e, "redo rows of a completed hybrid write stay until the next repair");
                }
            }
            Err(e) => {
                if contentera_db::is_unavailable(&e) {
                    self.flex.set_available(false);
                }
                warn!(collection = %self.collection, error = %e, "the flex part of a committed hybrid write did not commit; it will be replayed");
            }
        }
        Ok(())
    }

    fn flex_error(&self, e: sqlx::Error) -> ApiError {
        if contentera_db::is_unavailable(&e) {
            self.flex.set_available(false);
        }
        db_error(e)
    }
}

fn hybrid_def<'a>(
    snapshot: &'a SchemaSnapshot,
    name: &str,
) -> Result<&'a CollectionDef, QueryError> {
    snapshot
        .collection(name)
        .ok_or_else(|| QueryError::UnknownCollection(name.to_string()))
}

// ---------------------------------------------------------------- reads

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Store {
    /// `id` only: either side answers.
    Any,
    Typed,
    Flex,
}

fn store_of(def: &CollectionDef, field: &str) -> Store {
    if field == "id" {
        Store::Any
    } else if def.field(field).is_none() && !def.flex.infer_attributes {
        // Unknown to a collection that infers nothing: the typed side
        // reports it as it would for a typed collection.
        Store::Typed
    } else if def.stores_in_flex(field) {
        Store::Flex
    } else {
        Store::Typed
    }
}

fn not_supported(def: &CollectionDef, what: &str) -> QueryError {
    QueryError::NotSupported(format!(
        "'{}' is a hybrid collection: {what} cannot combine typed and flex fields (the two parts are in different databases); \
         combine typed and flex conditions with AND only",
        def.name
    ))
}

/// Where a filter (one conjunct) runs.
fn filter_store(def: &CollectionDef, f: &Filter) -> Result<Store, QueryError> {
    let mut seen = Store::Any;
    for name in f.fields() {
        match (seen, store_of(def, name)) {
            (_, Store::Any) => {}
            (Store::Any, s) => seen = s,
            (a, b) if a == b => {}
            _ => return Err(not_supported(def, "a condition under _or or _not")),
        }
    }
    Ok(seen)
}

fn flatten(f: Filter, out: &mut Vec<Filter>) {
    match f {
        Filter::And(v) => v.into_iter().for_each(|c| flatten(c, out)),
        other => out.push(other),
    }
}

/// `(typed part, flex part)` of a filter: its AND-ed conditions, by store.
fn split_filter(
    def: &CollectionDef,
    f: Option<Filter>,
) -> Result<(Option<Filter>, Option<Filter>), QueryError> {
    let Some(f) = f else {
        return Ok((None, None));
    };
    let mut all = Vec::new();
    flatten(f, &mut all);
    let (mut typed, mut flex) = (Vec::new(), Vec::new());
    for c in all {
        match filter_store(def, &c)? {
            Store::Flex => flex.push(c),
            _ => typed.push(c),
        }
    }
    let wrap = |v: Vec<Filter>| (!v.is_empty()).then_some(Filter::And(v));
    Ok((wrap(typed), wrap(flex)))
}

fn split_names(
    def: &CollectionDef,
    names: &Option<Vec<String>>,
) -> (Option<Vec<String>>, Option<Vec<String>>) {
    match names {
        None => (None, None),
        Some(l) => (
            Some(
                l.iter()
                    .filter(|n| store_of(def, n) != Store::Flex)
                    .cloned()
                    .collect(),
            ),
            Some(
                l.iter()
                    .filter(|n| store_of(def, n) != Store::Typed)
                    .cloned()
                    .collect(),
            ),
        ),
    }
}

fn split_record(def: &CollectionDef, r: &Record) -> (Record, Record) {
    let (mut t, mut f) = (Record::new(), Record::new());
    for (k, v) in r {
        if def.stores_in_flex(k) {
            f.insert(k.clone(), v.clone());
        } else {
            t.insert(k.clone(), v.clone());
        }
    }
    (t, f)
}

/// The typed and the flex scope of a hybrid scope (the row filter split by
/// store, field lists and presets by field).
fn split_scope(def: &CollectionDef, s: Scope) -> Result<(Scope, Scope), QueryError> {
    let (tf, ff) = split_filter(def, s.filter)?;
    let (tr, fr) = split_names(def, &s.readable_fields);
    let (tw, fw) = split_names(def, &s.writable_fields);
    let (tp, fp) = split_record(def, &s.presets);
    Ok((
        Scope {
            filter: tf,
            readable_fields: tr,
            writable_fields: tw,
            presets: tp,
            // Relations live on the typed part (ADR-019, ADR-023).
            related: s.related,
        },
        Scope {
            filter: ff,
            readable_fields: fr,
            writable_fields: fw,
            presets: fp,
            related: None,
        },
    ))
}

fn id_filter(ids: &[Uuid]) -> Result<Filter, QueryError> {
    Filter::from_json(&json!({ "id": { "_in": ids } }))
}

fn and(a: Option<Filter>, b: Filter) -> Filter {
    match a {
        Some(a) => Filter::And(vec![a, b]),
        None => b,
    }
}

fn ids_of(rows: &[Record]) -> Vec<Uuid> {
    rows.iter()
        .filter_map(|r| r.get("id").and_then(Value::as_str))
        .filter_map(|s| Uuid::parse_str(s).ok())
        .collect()
}

fn too_many(def: &CollectionDef, what: &str) -> QueryError {
    QueryError::LimitExceeded(format!(
        "'{}' is a hybrid collection: {what} matches more than {MAX_ID_SET} items; \
         narrow it (the typed and the flex part are in different databases, so such a query \
         is answered through an id set of at most {MAX_ID_SET} items)",
        def.name
    ))
}

/// A read of a hybrid collection on `main` (typed part) and `fc` (flex part).
#[allow(clippy::too_many_arguments)]
pub(super) async fn read(
    main: &mut PgConnection,
    fc: &mut PgConnection,
    store: &FlexStore,
    snapshot: &SchemaSnapshot,
    def: &CollectionDef,
    op: ReadOp,
    scope: Scope,
    vars: VarContext,
) -> Result<Output, QueryError> {
    if op.fields.as_ref().is_some_and(Vec::is_empty) {
        return Err(QueryError::InvalidOperation(
            "fields must not be empty (omit it to select everything)".into(),
        ));
    }
    let (t_scope, f_scope) = split_scope(def, scope)?;
    let (t_filter, f_filter) = split_filter(def, op.filter.clone())?;
    // Field selection by store; `id` on both sides to join them.
    let mut strip_id = false;
    let (t_sel, f_sel): (Option<Vec<FieldSelector>>, Option<Vec<FieldSelector>>) = match &op.fields
    {
        None => (None, None),
        Some(sel) => {
            let mut t = Vec::new();
            let mut f = Vec::new();
            for s in sel {
                match s {
                    FieldSelector::Field(n) if store_of(def, n) == Store::Flex => f.push(s.clone()),
                    FieldSelector::Field(n) if n == "id" => {}
                    _ => t.push(s.clone()),
                }
            }
            if !sel.contains(&FieldSelector::field("id")) {
                strip_id = true;
            }
            t.insert(0, FieldSelector::field("id"));
            f.insert(0, FieldSelector::field("id"));
            (Some(t), Some(f))
        }
    };
    let mut sort_store = Store::Any;
    for s in &op.sort {
        match (sort_store, store_of(def, &s.field)) {
            (_, Store::Any) => {}
            (Store::Any, x) => sort_store = x,
            (a, b) if a == b => {}
            _ => return Err(not_supported(def, "a sort")),
        }
    }
    let flex_filtered = f_filter.is_some() || f_scope.filter.is_some();
    let typed_filtered = t_filter.is_some() || t_scope.filter.is_some();

    let mut out;
    if sort_store == Store::Flex {
        // The flex side drives: order, page and count.
        let mut restrict = None;
        if typed_filtered {
            let ids = typed_ids(main, snapshot, def, t_filter, &t_scope, &vars).await?;
            if ids.is_empty() {
                return Ok(empty(op.total_count));
            }
            restrict = Some(id_filter(&ids)?);
        }
        let mut fop = ReadOp::new(&def.name);
        fop.fields = f_sel.clone();
        fop.filter = match (f_filter, restrict) {
            (a, Some(r)) => Some(and(a, r)),
            (a, None) => a,
        };
        fop.sort = op.sort.clone();
        fop.limit = op.limit;
        fop.offset = op.offset;
        fop.total_count = op.total_count;
        let flex = flex_read(fc, store, fop, f_scope.clone(), &vars).await?;
        let ids = ids_of(&flex.rows);
        let typed = typed_parts(main, snapshot, def, &ids, t_sel.clone(), &t_scope, &vars).await?;
        out = Output {
            rows: merge_flex_first(flex.rows, typed),
            total_count: flex.total_count,
        };
    } else {
        let mut t_where = t_filter;
        if flex_filtered {
            let mut fop = ReadOp::new(&def.name);
            fop.fields = Some(vec![FieldSelector::field("id")]);
            fop.filter = f_filter;
            fop.limit = MAX_ID_SET as u32;
            fop.total_count = true;
            let found = flex_read(fc, store, fop, f_scope.clone(), &vars).await?;
            if found.total_count.unwrap_or(0) > MAX_ID_SET as u64 {
                return Err(too_many(def, "a filter on flex fields"));
            }
            let ids = ids_of(&found.rows);
            if ids.is_empty() {
                return Ok(empty(op.total_count));
            }
            t_where = Some(and(t_where, id_filter(&ids)?));
        }
        let mut top = ReadOp::new(&def.name);
        top.fields = t_sel;
        top.filter = t_where;
        top.sort = op.sort.clone();
        top.limit = op.limit;
        top.offset = op.offset;
        top.total_count = op.total_count;
        let typed = contentera_query::execute_in(
            main,
            snapshot,
            Operation::Read(top),
            t_scope,
            vars.clone(),
        )
        .await?;
        let ids = ids_of(&typed.rows);
        let flex = flex_parts(fc, store, def, &ids, f_sel.clone(), &f_scope, &vars).await?;
        out = Output {
            rows: merge_typed_first(def, typed.rows, flex, &f_sel, &f_scope),
            total_count: typed.total_count,
        };
    }
    if strip_id {
        for r in &mut out.rows {
            r.remove("id");
        }
    }
    Ok(out)
}

fn empty(total: bool) -> Output {
    Output {
        rows: Vec::new(),
        total_count: total.then_some(0),
    }
}

async fn flex_read(
    fc: &mut PgConnection,
    store: &FlexStore,
    op: ReadOp,
    scope: Scope,
    vars: &VarContext,
) -> Result<Output, QueryError> {
    store
        .execute_in(fc, Operation::Read(op), scope, vars.clone())
        .await
}

/// The ids of the items the typed filter selects (at most [`MAX_ID_SET`]).
async fn typed_ids(
    main: &mut PgConnection,
    snapshot: &SchemaSnapshot,
    def: &CollectionDef,
    filter: Option<Filter>,
    scope: &Scope,
    vars: &VarContext,
) -> Result<Vec<Uuid>, QueryError> {
    let mut op = ReadOp::new(&def.name);
    op.fields = Some(vec![FieldSelector::field("id")]);
    op.filter = filter;
    op.limit = MAX_ID_SET as u32;
    op.total_count = true;
    let out = contentera_query::execute_in(
        main,
        snapshot,
        Operation::Read(op),
        scope.clone(),
        vars.clone(),
    )
    .await?;
    if out.total_count.unwrap_or(0) > MAX_ID_SET as u64 {
        return Err(too_many(
            def,
            "a sort on flex fields with a condition on typed fields",
        ));
    }
    Ok(ids_of(&out.rows))
}

/// The typed rows of `ids` (no row filter: the ids are already selected).
async fn typed_parts(
    main: &mut PgConnection,
    snapshot: &SchemaSnapshot,
    def: &CollectionDef,
    ids: &[Uuid],
    sel: Option<Vec<FieldSelector>>,
    scope: &Scope,
    vars: &VarContext,
) -> Result<HashMap<Uuid, Record>, QueryError> {
    let mut out = HashMap::new();
    if ids.is_empty() {
        // Nothing to fetch, but the selection is still checked.
        let mut op = ReadOp::new(&def.name);
        op.fields = sel;
        op.limit = 0;
        contentera_query::execute_in(
            main,
            snapshot,
            Operation::Read(op),
            scope.clone(),
            vars.clone(),
        )
        .await?;
        return Ok(out);
    }
    for chunk in ids.chunks(MAX_ID_SET) {
        let mut op = ReadOp::new(&def.name);
        op.fields = sel.clone();
        op.filter = Some(id_filter(chunk)?);
        op.limit = chunk.len() as u32;
        let scope = Scope {
            filter: None,
            ..scope.clone()
        };
        let rows =
            contentera_query::execute_in(main, snapshot, Operation::Read(op), scope, vars.clone())
                .await?
                .rows;
        for r in rows {
            if let Some(id) = ids_of(std::slice::from_ref(&r)).first() {
                out.insert(*id, r);
            }
        }
    }
    Ok(out)
}

/// The flex parts of `ids` (no row filter: the ids are already selected).
async fn flex_parts(
    fc: &mut PgConnection,
    store: &FlexStore,
    def: &CollectionDef,
    ids: &[Uuid],
    sel: Option<Vec<FieldSelector>>,
    scope: &Scope,
    vars: &VarContext,
) -> Result<HashMap<Uuid, Record>, QueryError> {
    let mut out = HashMap::new();
    if ids.is_empty() {
        // Nothing to fetch, but the selection is still checked.
        let mut op = ReadOp::new(&def.name);
        op.fields = sel;
        op.limit = 0;
        flex_read(fc, store, op, scope.clone(), vars).await?;
        return Ok(out);
    }
    for chunk in ids.chunks(MAX_ID_SET) {
        let mut op = ReadOp::new(&def.name);
        op.fields = sel.clone();
        op.filter = Some(id_filter(chunk)?);
        op.limit = chunk.len() as u32;
        let scope = Scope {
            filter: None,
            ..scope.clone()
        };
        let rows = flex_read(fc, store, op, scope, vars).await?.rows;
        for r in rows {
            if let Some(id) = ids_of(std::slice::from_ref(&r)).first() {
                out.insert(*id, r);
            }
        }
    }
    Ok(out)
}

fn put_flex(row: &mut Record, part: Record) {
    for (k, v) in part {
        if !SYSTEM.contains(&k.as_str()) {
            row.insert(k, v);
        }
    }
}

/// Typed rows in their order, each with its flex part (an item whose flex
/// part is missing reads its flex fields as `null`).
fn merge_typed_first(
    def: &CollectionDef,
    rows: Vec<Record>,
    mut flex: HashMap<Uuid, Record>,
    sel: &Option<Vec<FieldSelector>>,
    scope: &Scope,
) -> Vec<Record> {
    rows.into_iter()
        .map(|mut r| {
            let id = ids_of(std::slice::from_ref(&r)).first().copied();
            match id.and_then(|i| flex.remove(&i)) {
                Some(part) => put_flex(&mut r, part),
                None => {
                    let names: Vec<String> = match sel {
                        Some(s) => s
                            .iter()
                            .filter_map(|x| match x {
                                FieldSelector::Field(n) if n != "id" => Some(n.clone()),
                                _ => None,
                            })
                            .collect(),
                        None => def
                            .flex_fields()
                            .map(|f| f.name.clone())
                            .filter(|n| {
                                scope.readable_fields.as_ref().is_none_or(|l| l.contains(n))
                            })
                            .collect(),
                    };
                    for n in names {
                        r.insert(n, Value::Null);
                    }
                }
            }
            r
        })
        .collect()
}

/// Flex rows in their order with their typed part first; an entity without
/// a typed row (a delete whose flex part is still pending) is left out.
fn merge_flex_first(rows: Vec<Record>, mut typed: HashMap<Uuid, Record>) -> Vec<Record> {
    rows.into_iter()
        .filter_map(|f| {
            let id = *ids_of(std::slice::from_ref(&f)).first()?;
            let mut r = typed.remove(&id)?;
            put_flex(&mut r, f);
            Some(r)
        })
        .collect()
}

/// Put the recorded flex part of items with a pending redo row over the
/// rows read (outside a write).
async fn overlay_redo(
    main: &mut PgConnection,
    def: &CollectionDef,
    rows: &mut [Record],
) -> Result<(), QueryError> {
    let ids = ids_of(rows);
    if ids.is_empty() {
        return Ok(());
    }
    let pending: Vec<(Uuid, Option<Value>)> = sqlx::query_as(
        "SELECT item_key, state FROM ochna_hybrid_redo WHERE collection = $1 AND item_key = ANY($2)",
    )
    .bind(&def.name)
    .bind(&ids)
    .fetch_all(&mut *main)
    .await?;
    if pending.is_empty() {
        return Ok(());
    }
    let pending: HashMap<Uuid, Option<Value>> = pending.into_iter().collect();
    for r in rows {
        let Some(id) = ids_of(std::slice::from_ref(r)).first().copied() else {
            continue;
        };
        let Some(state) = pending.get(&id) else {
            continue;
        };
        let keys: Vec<String> = r
            .keys()
            .filter(|k| !SYSTEM.contains(&k.as_str()) && def.stores_in_flex(k))
            .cloned()
            .collect();
        for k in keys {
            let v = state
                .as_ref()
                .and_then(|s| s.get(&k))
                .cloned()
                .unwrap_or(Value::Null);
            r.insert(k, v);
        }
    }
    Ok(())
}

// --------------------------------------------------------------- writes

fn target_filter(t: &Target) -> Result<Filter, QueryError> {
    Ok(match t {
        Target::Id(id) => Filter::from_json(&json!({ "id": id.to_string() }))?,
        Target::Ids(ids) => id_filter(ids)?,
        Target::Filter(f) => {
            if f.is_empty() {
                return Err(QueryError::InvalidOperation(
                    "a filter target must contain at least one condition".into(),
                ));
            }
            f.clone()
        }
    })
}

/// The ids `target` selects within the scope's row filter.
#[allow(clippy::too_many_arguments)]
async fn resolve(
    main: &mut PgConnection,
    fc: &mut PgConnection,
    store: &FlexStore,
    snapshot: &SchemaSnapshot,
    def: &CollectionDef,
    target: &Target,
    scope: &Scope,
    vars: &VarContext,
) -> Result<Vec<Uuid>, QueryError> {
    if let Target::Ids(ids) = target
        && ids.len() > contentera_query::MAX_BATCH
    {
        return Err(QueryError::LimitExceeded(format!(
            "at most {} ids are allowed",
            contentera_query::MAX_BATCH
        )));
    }
    let mut op = ReadOp::new(&def.name);
    op.fields = Some(vec![FieldSelector::field("id")]);
    op.filter = Some(target_filter(target)?);
    op.limit = contentera_query::MAX_LIMIT;
    op.total_count = true;
    let scope = Scope {
        filter: scope.filter.clone(),
        ..Scope::default()
    };
    let out = read(main, fc, store, snapshot, def, op, scope, vars.clone()).await?;
    if out.total_count.unwrap_or(0) > contentera_query::MAX_BATCH as u64 {
        return Err(QueryError::LimitExceeded(format!(
            "a hybrid collection handles at most {} items per write",
            contentera_query::MAX_BATCH
        )));
    }
    Ok(ids_of(&out.rows))
}

/// The items `ids` as the scope may read them, in that order.
#[allow(clippy::too_many_arguments)]
async fn load(
    main: &mut PgConnection,
    fc: &mut PgConnection,
    store: &FlexStore,
    snapshot: &SchemaSnapshot,
    def: &CollectionDef,
    ids: &[Uuid],
    scope: &Scope,
    vars: &VarContext,
) -> Result<Vec<Record>, QueryError> {
    let mut by_id = HashMap::new();
    for chunk in ids.chunks(MAX_ID_SET) {
        let mut op = ReadOp::new(&def.name);
        op.filter = Some(id_filter(chunk)?);
        op.limit = chunk.len() as u32;
        let s = Scope {
            filter: None,
            readable_fields: scope.readable_fields.clone(),
            ..Scope::default()
        };
        for r in read(main, fc, store, snapshot, def, op, s, vars.clone())
            .await?
            .rows
        {
            if let Some(id) = ids_of(std::slice::from_ref(&r)).first() {
                by_id.insert(*id, r);
            }
        }
    }
    Ok(ids.iter().filter_map(|i| by_id.remove(i)).collect())
}

#[allow(clippy::too_many_arguments)]
async fn write(
    main: &mut PgConnection,
    fc: &mut PgConnection,
    store: &FlexStore,
    snapshot: &SchemaSnapshot,
    def: &CollectionDef,
    op: Operation,
    scope: Scope,
    vars: VarContext,
    touched: &mut BTreeSet<Uuid>,
) -> Result<Output, QueryError> {
    let mut no_filter = scope.clone();
    no_filter.filter = None;
    let (t_scope, f_scope) = split_scope(def, no_filter)?;
    let rows = match op {
        Operation::Create(c) => {
            let (typed, flex): (Vec<Record>, Vec<Record>) =
                c.items.iter().map(|i| split_record(def, i)).unzip();
            let created = contentera_query::execute_in(
                main,
                snapshot,
                Operation::Create(CreateOp {
                    collection: c.collection.clone(),
                    items: typed,
                }),
                t_scope,
                vars.clone(),
            )
            .await?;
            let ids = ids_of(&created.rows);
            if ids.len() != flex.len() {
                return Err(QueryError::Internal(
                    "the typed part returned a different number of items".into(),
                ));
            }
            store
                .create_with_ids_in(
                    fc,
                    CreateOp {
                        collection: c.collection,
                        items: flex,
                    },
                    &ids,
                    f_scope,
                    vars.clone(),
                )
                .await?;
            touched.extend(ids.iter().copied());
            load(main, fc, store, snapshot, def, &ids, &scope, &vars).await?
        }
        Operation::Update(u) => {
            let ids = resolve(main, fc, store, snapshot, def, &u.target, &scope, &vars).await?;
            if ids.is_empty() {
                return Ok(Output {
                    rows: Vec::new(),
                    total_count: None,
                });
            }
            let (typed, flex) = split_record(def, &u.patch);
            let flex_change = !flex.is_empty() || !f_scope.presets.is_empty();
            if typed.is_empty() && t_scope.presets.is_empty() && flex_change {
                // Only flex fields change: the typed row is locked and its
                // `updated_at` moves, as for any write of the item.
                let sql = format!(
                    "UPDATE {} SET \"updated_at\" = now() WHERE \"id\" = ANY($1)",
                    contentera_schema::ident::quote_ident(&def.table_name())
                );
                sqlx::query(sqlx::AssertSqlSafe(sql))
                    .bind(&ids)
                    .execute(&mut *main)
                    .await?;
            } else {
                contentera_query::execute_in(
                    main,
                    snapshot,
                    Operation::Update(UpdateOp {
                        collection: u.collection.clone(),
                        target: Target::Ids(ids.clone()),
                        patch: typed,
                    }),
                    t_scope,
                    vars.clone(),
                )
                .await?;
            }
            if flex_change {
                store
                    .execute_in(
                        fc,
                        Operation::Update(UpdateOp {
                            collection: u.collection,
                            target: Target::Ids(ids.clone()),
                            patch: flex,
                        }),
                        f_scope,
                        vars.clone(),
                    )
                    .await?;
            }
            touched.extend(ids.iter().copied());
            load(main, fc, store, snapshot, def, &ids, &scope, &vars).await?
        }
        Operation::Delete(d) => {
            let ids = resolve(main, fc, store, snapshot, def, &d.target, &scope, &vars).await?;
            if ids.is_empty() {
                return Ok(Output {
                    rows: Vec::new(),
                    total_count: None,
                });
            }
            let before = load(main, fc, store, snapshot, def, &ids, &scope, &vars).await?;
            contentera_query::execute_in(
                main,
                snapshot,
                Operation::Delete(DeleteOp {
                    collection: d.collection.clone(),
                    target: Target::Ids(ids.clone()),
                }),
                t_scope,
                vars.clone(),
            )
            .await?;
            store
                .execute_in(
                    fc,
                    Operation::Delete(DeleteOp {
                        collection: d.collection,
                        target: Target::Ids(ids.clone()),
                    }),
                    f_scope,
                    vars.clone(),
                )
                .await?;
            touched.extend(ids.iter().copied());
            before
        }
        Operation::Read(_) => unreachable!("reads take the read path"),
    };
    Ok(Output {
        rows,
        total_count: None,
    })
}

/// The flex parts of `ids` as they are in `conn` (system columns removed);
/// an item without one (deleted) is absent.
async fn flex_states(
    conn: &mut PgConnection,
    store: &FlexStore,
    collection: &str,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Map<String, Value>>, QueryError> {
    let mut out = HashMap::new();
    for chunk in ids.chunks(MAX_ID_SET) {
        let mut op = ReadOp::new(collection);
        op.filter = Some(id_filter(chunk)?);
        op.limit = chunk.len() as u32;
        let rows = store
            .execute_in(
                conn,
                Operation::Read(op),
                Scope::unrestricted(),
                VarContext::anonymous(),
            )
            .await?
            .rows;
        for mut r in rows {
            let Some(id) = ids_of(std::slice::from_ref(&r)).first().copied() else {
                continue;
            };
            for s in SYSTEM {
                r.remove(s);
            }
            // Absent values are not stored.
            r.retain(|_, v| !v.is_null());
            out.insert(id, r);
        }
    }
    Ok(out)
}

// --------------------------------------------------------------- repair

/// Replay the pending redo rows of `collection` (every hybrid collection
/// when `None`). Returns how many were replayed; the first failure is
/// returned after the others were tried.
pub(super) async fn repair(
    main: &PgPool,
    store: &FlexStore,
    snapshot: &SchemaSnapshot,
    collection: Option<&str>,
) -> Result<u64, QueryError> {
    let mut done = 0;
    let mut first_err = None;
    let mut failed: BTreeSet<(String, Uuid)> = BTreeSet::new();
    loop {
        let rows: Vec<(String, Uuid)> = sqlx::query_as(
            "SELECT collection, item_key FROM ochna_hybrid_redo \
             WHERE ($1::text IS NULL OR collection = $1) ORDER BY created_at LIMIT $2",
        )
        .bind(collection)
        .bind(REPAIR_BATCH + failed.len() as i64)
        .fetch_all(main)
        .await?;
        let todo: Vec<(String, Uuid)> = rows.into_iter().filter(|r| !failed.contains(r)).collect();
        if todo.is_empty() {
            break;
        }
        for (c, id) in todo {
            match replay(main, store, snapshot, &c, id).await {
                Ok(()) => done += 1,
                Err(e) => {
                    warn!(collection = %c, item = %id, error = %e, "replaying the flex part of a hybrid write failed");
                    let _ = sqlx::query(
                        "UPDATE ochna_hybrid_redo SET attempts = attempts + 1, last_error = $3 \
                         WHERE collection = $1 AND item_key = $2",
                    )
                    .bind(&c)
                    .bind(id)
                    .bind(e.to_string())
                    .execute(main)
                    .await;
                    failed.insert((c, id));
                    first_err.get_or_insert(e);
                }
            }
        }
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(done),
    }
}

/// Make the flex part of one item what its redo row records.
async fn replay(
    main: &PgPool,
    store: &FlexStore,
    snapshot: &SchemaSnapshot,
    collection: &str,
    id: Uuid,
) -> Result<(), QueryError> {
    let mut m = main.begin().await?;
    let Some(def) = snapshot.collection(collection).filter(|d| d.is_hybrid()) else {
        // The collection is gone or no longer hybrid: nothing to repair.
        sqlx::query("DELETE FROM ochna_hybrid_redo WHERE collection = $1 AND item_key = $2")
            .bind(collection)
            .bind(id)
            .execute(&mut *m)
            .await?;
        m.commit().await?;
        return Ok(());
    };
    // The typed row first (as writers do), then the redo row.
    let lock = format!(
        "SELECT \"id\" FROM {} WHERE \"id\" = $1 FOR UPDATE",
        contentera_schema::ident::quote_ident(&def.table_name())
    );
    sqlx::query(sqlx::AssertSqlSafe(lock))
        .bind(id)
        .fetch_optional(&mut *m)
        .await?;
    let row: Option<(Uuid, Option<Value>)> = sqlx::query_as(
        "SELECT token, state FROM ochna_hybrid_redo WHERE collection = $1 AND item_key = $2 FOR UPDATE",
    )
    .bind(collection)
    .bind(id)
    .fetch_optional(&mut *m)
    .await?;
    let Some((token, state)) = row else {
        m.commit().await?;
        return Ok(());
    };
    let mut f = store.pool().begin().await?;
    let exists = !store
        .lock_entities(&mut f, collection, &[id])
        .await?
        .is_empty();
    let vars = VarContext::anonymous();
    match state {
        None => {
            if exists {
                store
                    .execute_in(
                        &mut f,
                        Operation::Delete(DeleteOp {
                            collection: collection.to_string(),
                            target: Target::Ids(vec![id]),
                        }),
                        Scope::unrestricted(),
                        vars,
                    )
                    .await?;
            }
        }
        Some(state) => {
            // Only what is still stored in the flex part (a field promoted
            // since then lives in the table now).
            let wanted: Record = state
                .as_object()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|(k, _)| !SYSTEM.contains(&k.as_str()) && def.stores_in_flex(k))
                .collect();
            if exists {
                let meta = store.fresh_registry(collection).await?;
                let mut patch = wanted.clone();
                for a in meta.attributes.keys() {
                    if !patch.contains_key(a) && def.stores_in_flex(a) {
                        patch.insert(a.clone(), Value::Null);
                    }
                }
                if !patch.is_empty() {
                    store
                        .execute_in(
                            &mut f,
                            Operation::Update(UpdateOp {
                                collection: collection.to_string(),
                                target: Target::Ids(vec![id]),
                                patch,
                            }),
                            Scope::unrestricted(),
                            vars,
                        )
                        .await?;
                }
            } else {
                store
                    .create_with_ids_in(
                        &mut f,
                        CreateOp {
                            collection: collection.to_string(),
                            items: vec![wanted],
                        },
                        &[id],
                        Scope::unrestricted(),
                        vars,
                    )
                    .await?;
            }
        }
    }
    f.commit().await?;
    sqlx::query(
        "DELETE FROM ochna_hybrid_redo WHERE collection = $1 AND item_key = $2 AND token = $3",
    )
    .bind(collection)
    .bind(id)
    .bind(token)
    .execute(&mut *m)
    .await?;
    m.commit().await?;
    Ok(())
}

/// Failure injection for the tests of the consistency model.
#[doc(hidden)]
pub mod testing {
    use std::{collections::HashSet, sync::Mutex};

    static FAIL_FLEX_COMMIT: Mutex<Option<HashSet<String>>> = Mutex::new(None);

    /// The next hybrid write to `collection` loses its flex commit after the
    /// main database committed (as a crash or a lost connection would).
    pub fn fail_next_flex_commit(collection: &str) {
        FAIL_FLEX_COMMIT
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get_or_insert_with(HashSet::new)
            .insert(collection.to_string());
    }

    pub(super) fn take_failure(collection: &str) -> bool {
        FAIL_FLEX_COMMIT
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_mut()
            .is_some_and(|s| s.remove(collection))
    }
}
