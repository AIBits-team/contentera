//! The schema service: applies schema changes transactionally and keeps this
//! node's [`SchemaSnapshot`] fresh.
//!
//! One schema change = ONE database transaction containing, in order:
//!
//! 1. `SET LOCAL lock_timeout = '2s'`
//! 2. `pg_advisory_xact_lock` (single writer for DDL across all nodes)
//! 3. re-read the affected collection from the registry (under the lock, so the
//!    diff is computed against the true current state, not a stale snapshot)
//! 4. plan the change; refuse (without side effects) if it needs confirmation
//! 5. bump the global version, write version/registry/journal rows
//! 6. execute the DDL
//! 7. `pg_notify('ochna_schema', version)` (delivered by Postgres at commit)
//!
//! Any failure rolls everything back together: Postgres has transactional DDL.

use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use crate::{Database, PostgresConnector};
use contentera_connect_macros::served;
use contentera_core::{Error, Result};
use contentera_schema::{
    ApplyOptions, Change, ChangeReport, CollectionDef, CollectionMode, CompiledOp, FieldStorage,
    OpClass, Plan, SchemaHandle, SchemaSnapshot, ident, planner, relation,
};
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use tracing::{debug, info, warn};

pub mod flex;
mod note;
pub(crate) mod store;
pub mod sync;

pub use note::SchemaNote;

/// Postgres NOTIFY channel used to announce new schema versions.
pub const NOTIFY_CHANNEL: &str = "ochna_schema";

/// Advisory lock key serialising all DDL ("ochnaDL1"). One lock per cluster
/// database is enough in Phase 0. A [`Session`](crate::Session) takes it up
/// front, before it reads the schema version.
pub const DDL_LOCK_KEY: i64 = 0x6f63_686e_6144_4c31;

/// Boxed future returned by a [`FlexHook`].
pub type HookFuture<'a> = Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;

/// Mirrors changes of flex collections into the flex database (implemented by
/// the server, because the flex engine lives in another crate and database).
///
/// [`SchemaService::apply`] calls it **inside the registry transaction**, after
/// the registry rows are written and before the commit, for every change that
/// touches a flex collection. An error rolls the registry change back, so a
/// refused flex change (for example a type conversion that fails on existing
/// values) leaves both sides untouched, like a failing DDL statement does for a
/// typed collection. The flex side commits on its own; if the registry commit
/// then fails (a lost connection) the flex side is ahead, which the server's
/// startup reconciliation repairs for additions (see `docs/flex.md`).
pub trait FlexHook: Send + Sync {
    /// `old`/`new`: the collection before and after (`None` on create / drop).
    /// `conn` is the registry transaction: a change that moves data into the
    /// main database (promotion, ADR-018) writes through it, so the data and
    /// the registry commit or roll back together.
    fn apply<'a>(
        &'a self,
        conn: &'a mut PgConnection,
        change: &'a Change,
        old: Option<&'a CollectionDef>,
        new: Option<&'a CollectionDef>,
    ) -> HookFuture<'a>;

    /// Checks that need the flex side but change nothing, run once the change
    /// is planned and also for dry runs: an error refuses the change before
    /// anything is touched. The default accepts everything.
    fn preflight<'a>(
        &'a self,
        _change: &'a Change,
        _old: Option<&'a CollectionDef>,
        _new: Option<&'a CollectionDef>,
    ) -> HookFuture<'a> {
        Box::pin(async { Ok(()) })
    }

    /// Called after the registry transaction ended, `committed` says how. A
    /// hook that kept something open across the commit (the lock of a
    /// promotion) finishes or abandons it here. Not called for changes applied
    /// in a [`Session`](crate::Session), which therefore refuses such changes. The default does nothing.
    fn settle<'a>(&'a self, _change: &'a Change, _committed: bool) -> HookFuture<'a> {
        Box::pin(async { Ok(()) })
    }
}

/// Owns the way to the database and this node's snapshot handle.
#[derive(Clone)]
pub struct SchemaService {
    db: Database,
    handle: SchemaHandle,
    node_id: String,
    flex: Option<Arc<dyn FlexHook>>,
    freshness: Arc<Freshness>,
}

/// When this node last compared its schema version with the database's.
///
/// A node learns of changes through `NOTIFY`, which is lost while its
/// listener is disconnected and arrives late when the whole process was
/// stopped (SIGSTOP, a VM pause, a long GC-like stall). [`SchemaService::ensure_fresh`]
/// closes that gap: a request that finds the last comparison older than the
/// lease makes one itself before it is served.
struct Freshness {
    epoch: Instant,
    /// Milliseconds since `epoch` of the last successful version check, plus one
    /// (zero: never).
    verified_ms: AtomicU64,
    lease: std::sync::RwLock<Duration>,
    /// One check at a time; requests that arrive meanwhile wait for its result.
    gate: tokio::sync::Mutex<()>,
}

impl Freshness {
    fn new() -> Self {
        Freshness {
            epoch: Instant::now(),
            verified_ms: AtomicU64::new(0),
            lease: std::sync::RwLock::new(Duration::from_secs(1)),
            gate: tokio::sync::Mutex::new(()),
        }
    }

    fn mark(&self) {
        let ms = self.epoch.elapsed().as_millis() as u64 + 1;
        self.verified_ms.fetch_max(ms, Ordering::Relaxed);
    }

    fn age(&self) -> Option<Duration> {
        let v = self.verified_ms.load(Ordering::Relaxed);
        if v == 0 {
            return None;
        }
        Some(
            self.epoch
                .elapsed()
                .saturating_sub(Duration::from_millis(v - 1)),
        )
    }

    fn lease(&self) -> Duration {
        *self.lease.read().unwrap_or_else(|p| p.into_inner())
    }
}

#[served(Database)]
impl PostgresConnector {
    /// The number of the newest schema change.
    #[reads]
    pub async fn schema_version(&self) -> Result<i64> {
        store::current_version_conn(&mut *self.pool.acquire().await?).await
    }

    /// The schema as it is stored now.
    #[reads]
    pub async fn schema(&self) -> Result<SchemaSnapshot> {
        store::load_snapshot(&self.pool).await
    }
}

impl SchemaService {
    /// Load the initial snapshot from the registry. Migrations must have run.
    pub async fn start(db: impl Into<Database>, node_id: impl Into<String>) -> Result<Self> {
        let db = db.into();
        let snapshot = db.schema().await?;
        info!(
            version = snapshot.version,
            collections = snapshot.collections.len(),
            "schema snapshot loaded"
        );
        let service = SchemaService {
            db,
            handle: SchemaHandle::new(snapshot),
            node_id: node_id.into(),
            flex: None,
            freshness: {
                let f = Freshness::new();
                f.mark();
                Arc::new(f)
            },
        };
        // A service looks after its indexes itself.
        if service.db.is_remote() {
            return Ok(service);
        }
        match service.drop_invalid_indexes().await {
            Ok(Some(n)) if n > 0 => info!(dropped = n, "invalid indexes dropped"),
            Ok(_) => {}
            Err(e) => warn!(error = %e, "could not look for invalid indexes"),
        }
        Ok(service)
    }

    /// Install the hook that mirrors flex collection changes (see [`FlexHook`]).
    /// Without one, changes to flex collections are refused.
    pub fn with_flex_hook(mut self, hook: Arc<dyn FlexHook>) -> Self {
        #[cfg(feature = "through-service")]
        if self.db.is_remote() {
            self.db = Database::Here(PostgresConnector::new(self.db.pool().clone()));
        }
        self.flex = Some(hook);
        self
    }

    /// Serve and change flex and hybrid collections with this flex database.
    pub fn with_flex(mut self, flex: Arc<flex::FlexRuntime>) -> Self {
        self.db = self.db.with_flex(Some(flex.store().clone()));
        self.with_flex_hook(flex)
    }

    /// How long this node may serve requests without comparing its schema
    /// version with the database's (see [`ensure_fresh`](Self::ensure_fresh);
    /// zero turns the check off). The default is one second.
    pub fn with_lease(self, lease: Duration) -> Self {
        *self
            .freshness
            .lease
            .write()
            .unwrap_or_else(|p| p.into_inner()) = lease;
        self
    }

    /// Make sure the snapshot is not behind the database before a request is
    /// served: when the last comparison is older than the lease, compare now
    /// (one `SELECT` of the version counter) and reload if behind. One check
    /// runs at a time; concurrent callers wait for it. Returns an error only
    /// when the database could not be asked, which callers treat as "serve
    /// with what you have" (the request will fail by itself if the database
    /// is really gone).
    pub async fn ensure_fresh(&self) -> Result<()> {
        let lease = self.freshness.lease();
        if lease.is_zero() || self.freshness.age().is_some_and(|a| a < lease) {
            return Ok(());
        }
        let _one_at_a_time = self.freshness.gate.lock().await;
        // somebody else checked while we waited
        if self.freshness.age().is_some_and(|a| a < lease) {
            return Ok(());
        }
        self.refresh_if_stale().await.map(|_| ())
    }

    /// Whether flex collections can be created and changed on this node.
    pub fn flex_enabled(&self) -> bool {
        self.flex.is_some() || (self.db.is_remote() && self.db.flex_available().is_some())
    }

    /// The database this schema belongs to.
    pub fn db(&self) -> Database {
        self.db.clone()
    }

    /// For tests that look at the tables.
    pub fn pool(&self) -> &PgPool {
        self.db.pool()
    }

    pub fn handle(&self) -> &SchemaHandle {
        &self.handle
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn snapshot(&self) -> std::sync::Arc<SchemaSnapshot> {
        self.handle.load()
    }

    /// Re-read the registry if the database is ahead of this node, and swap the
    /// snapshot in. Returns true if the live snapshot changed.
    pub async fn refresh_if_stale(&self) -> Result<bool> {
        if self.db.is_remote() {
            if self.db.schema_version().await? <= self.handle.version() {
                self.freshness.mark();
                return Ok(false);
            }
            return Ok(self.learn(self.db.schema().await?));
        }
        let mut conn = self.pool().acquire().await?;
        self.refresh_on(&mut conn).await
    }

    fn learn(&self, snapshot: SchemaSnapshot) -> bool {
        let version = snapshot.version;
        let swapped = self.handle.swap_if_newer(snapshot);
        self.freshness.mark();
        if swapped {
            info!(node = %self.node_id, version, "schema snapshot swapped");
        }
        swapped
    }

    /// [`refresh_if_stale`](Self::refresh_if_stale) on `conn`, which has no
    /// open transaction.
    async fn refresh_on(&self, conn: &mut PgConnection) -> Result<bool> {
        let db_version = store::current_version_conn(&mut *conn).await?;
        if db_version <= self.handle.version() {
            self.freshness.mark();
            return Ok(false);
        }
        Ok(self.learn(store::load_snapshot_on(conn).await?))
    }

    /// Plan and (unless dry-run / unconfirmed) apply a change.
    pub async fn apply(&self, change: Change, opts: ApplyOptions) -> Result<ChangeReport> {
        self.run(change, opts, None).await
    }

    /// [`Self::apply`], recorded in the activity log.
    pub async fn apply_with(
        &self,
        change: Change,
        opts: ApplyOptions,
        note: &SchemaNote,
    ) -> Result<ChangeReport> {
        self.run(change, opts, Some(note)).await
    }

    /// `note` is recorded inside the change's transaction, once the change is
    /// applied (and only then).
    pub(crate) async fn run(
        &self,
        change: Change,
        opts: ApplyOptions,
        note: Option<&SchemaNote>,
    ) -> Result<ChangeReport> {
        if let Some(answer) = self.db.apply_there(&change, opts, note).await {
            let report = answer?;
            if report.applied
                && let Err(e) = self.refresh_if_stale().await
            {
                warn!(error = %e, "post-commit snapshot refresh failed; sync loop will retry");
            }
            return Ok(report);
        }
        if change.builds_index() && !opts.dry_run {
            return self.apply_building_index(change, opts, note).await;
        }
        let mut conn = self.pool().acquire().await?;
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        let mut result = self
            .apply_in_tx(&mut tx, &change, opts, true, change.builds_index())
            .await;
        if let Ok(report) = &result
            && report.applied
            && let Some(note) = note
            && let Err(e) = note.record(&mut tx, &change, report).await
        {
            result = Err(e);
        }
        let settle = self.flex.is_some() && wants_settle(&change);
        let outcome = match result {
            Ok(report) if report.applied => {
                if let Err(e) = tx.commit().await {
                    self.settle(&change, false, settle).await;
                    return Err(e.into());
                }
                info!(
                    node = %self.node_id,
                    change = change.name(),
                    version = report.version,
                    class = report.class.as_str(),
                    "schema change committed"
                );
                // Make the change live on this node right away; other nodes get
                // it through NOTIFY. On this connection: writers that wait
                // for the flex lock, which is released below, may hold all
                // the others.
                if let Err(e) = self.refresh_on(&mut conn).await {
                    warn!(error = %e, "post-commit snapshot refresh failed; sync loop will retry");
                }
                self.settle(&change, true, settle).await;
                return Ok(report);
            }
            Ok(report) => {
                // Dry run, needs confirmation, or no-op: nothing to keep.
                tx.rollback().await?;
                Ok(report)
            }
            Err(e) => {
                if let Err(rb) = tx.rollback().await {
                    debug!(error = %rb, "rollback after failure failed (connection likely gone)");
                }
                warn!(change = change.name(), error = %e, "schema change failed and was rolled back");
                Err(e)
            }
        };
        self.settle(&change, false, settle).await;
        outcome
    }

    /// Tell the flex hook how the registry transaction ended (see
    /// [`FlexHook::settle`]). Failures are logged: the change itself is decided.
    async fn settle(&self, change: &Change, committed: bool, wanted: bool) {
        let (true, Some(hook)) = (wanted, &self.flex) else {
            return;
        };
        if let Err(e) = hook.settle(change, committed).await {
            warn!(change = change.name(), committed, error = %e, "flex settle failed");
        }
    }

    /// A change that builds an index on an existing table (ADR-027).
    ///
    /// `CREATE INDEX CONCURRENTLY` cannot run in a transaction, and it waits
    /// for every transaction older than itself, so it cannot run while the
    /// registry transaction is open either. So, on one connection:
    ///
    /// 1. take the DDL lock for the session (the registry transaction later
    ///    takes it again, re-entrantly), so no other schema change runs
    ///    meanwhile; another one waits up to its `lock_timeout` and then
    ///    answers `schema_busy`;
    /// 2. plan the change (a transaction that is rolled back) and stop there
    ///    for a no-op or an unconfirmed change;
    /// 3. drop what an earlier build left behind (an `INVALID` index after a
    ///    failure or a crash, a finished index that never reached the
    ///    registry because the request was cut off), then build the index
    ///    concurrently: reads and writes of the table go on. A failure (a
    ///    duplicate under `unique`) drops the invalid index and ends here,
    ///    registry untouched;
    /// 4. apply the change in a registry transaction as usual, skipping the
    ///    built index; if that fails, the index is dropped again;
    /// 5. release the session lock.
    async fn apply_building_index(
        &self,
        change: Change,
        opts: ApplyOptions,
        note: Option<&SchemaNote>,
    ) -> Result<ChangeReport> {
        let mut conn = self.pool().acquire().await?;
        lock_session(&mut conn).await?;
        // A build on a large table takes as long as it takes: no
        // `statement_timeout` (an `mcp` node's pool sets one) for this session.
        let result = match sqlx::query("SET statement_timeout = 0")
            .execute(&mut *conn)
            .await
        {
            Ok(_) => self.build_and_apply(&mut conn, &change, opts, note).await,
            Err(e) => Err(e.into()),
        };
        let unlocked = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(DDL_LOCK_KEY)
            .execute(&mut *conn)
            .await;
        let reset = sqlx::query("RESET statement_timeout")
            .execute(&mut *conn)
            .await;
        if let Some(e) = unlocked.err().or(reset.err()) {
            // Never give a connection that may still hold the lock, or that
            // lost its timeout, back to the pool: closing it releases both.
            warn!(error = %e, "could not release the DDL session lock; closing the connection");
            let _ = conn.close().await;
        }
        let report = result?;
        if report.applied {
            info!(
                node = %self.node_id,
                change = change.name(),
                version = report.version,
                class = report.class.as_str(),
                "schema change committed"
            );
            if let Err(e) = self.refresh_if_stale().await {
                warn!(error = %e, "post-commit snapshot refresh failed; sync loop will retry");
            }
        }
        Ok(report)
    }

    async fn build_and_apply(
        &self,
        conn: &mut PgConnection,
        change: &Change,
        opts: ApplyOptions,
        note: Option<&SchemaNote>,
    ) -> Result<ChangeReport> {
        // 2. plan under the lock
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        let planned = self
            .apply_in_tx(
                &mut tx,
                change,
                ApplyOptions {
                    dry_run: true,
                    confirm: opts.confirm,
                },
                true,
                true,
            )
            .await;
        tx.rollback().await?;
        let mut planned = planned?;
        planned.dry_run = false;
        if planned.operations.is_empty() {
            return Ok(planned);
        }
        if planned.class > OpClass::Instant && !opts.confirm {
            planned.confirmation_required = true;
            return Ok(planned);
        }
        // 3. build
        let built: Vec<String> = planned
            .operations
            .iter()
            .filter(|o| o.concurrently)
            .filter_map(|o| o.index.clone())
            .collect();
        drop_invalid_indexes(conn).await?;
        for op in planned.operations.iter().filter(|o| o.concurrently) {
            if let Some(name) = &op.index {
                drop_index_concurrently(conn, name).await?;
            }
            for stmt in &op.sql {
                // SAFETY of AssertSqlSafe: produced by `ddl::compile` from
                // validated identifiers.
                if let Err(e) = sqlx::query(AssertSqlSafe(stmt.clone()))
                    .execute(&mut *conn)
                    .await
                {
                    let err = ddl_error(e, stmt);
                    if let Err(c) = drop_invalid_indexes(conn).await {
                        warn!(error = %c, "could not drop the index a failed build left behind");
                    }
                    warn!(change = change.name(), error = %err, "concurrent index build failed");
                    return Err(err);
                }
            }
        }
        // 4. the registry transaction
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        let mut result = self.apply_in_tx(&mut tx, change, opts, true, true).await;
        if let Ok(report) = &result
            && report.applied
            && let Some(note) = note
            && let Err(e) = note.record(&mut tx, change, report).await
        {
            result = Err(e);
        }
        let committed = match result {
            Ok(report) if report.applied => tx.commit().await.map(|_| report).map_err(Error::from),
            Ok(report) => {
                tx.rollback().await?;
                Ok(report)
            }
            Err(e) => {
                if let Err(rb) = tx.rollback().await {
                    debug!(error = %rb, "rollback after failure failed (connection likely gone)");
                }
                Err(e)
            }
        };
        let keep = committed.as_ref().is_ok_and(|r| r.applied);
        if !keep {
            for name in &built {
                if let Err(e) = drop_index_concurrently(conn, name).await {
                    warn!(index = %name, error = %e, "could not drop an index the schema change did not keep");
                }
            }
        }
        if let Err(e) = &committed {
            warn!(change = change.name(), error = %e, "schema change failed and was rolled back");
        }
        committed
    }

    /// Drop the `INVALID` indexes of collection tables that failed or
    /// interrupted concurrent builds left behind (ADR-027). Runs only when no
    /// schema change holds the DDL lock (a build in progress is `INVALID`
    /// too); returns how many were dropped, `None` when the lock was busy.
    /// Called when the service starts.
    pub async fn drop_invalid_indexes(&self) -> Result<Option<usize>> {
        let mut conn = self.pool().acquire().await?;
        let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(DDL_LOCK_KEY)
            .fetch_one(&mut *conn)
            .await?;
        if !locked {
            return Ok(None);
        }
        let result = drop_invalid_indexes(&mut conn).await;
        let unlocked = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(DDL_LOCK_KEY)
            .execute(&mut *conn)
            .await;
        if unlocked.is_err() {
            let _ = conn.close().await;
        }
        result.map(Some)
    }

    /// Plan and apply a change on a transaction owned by the caller.
    ///
    /// Same steps as [`apply`](Self::apply) (lock timeout, DDL advisory lock,
    /// re-read under the lock, plan, registry + journal rows, DDL, NOTIFY), but
    /// nothing is committed or rolled back here: the caller owns `conn` and
    /// decides. This is what lets several schema changes and item writes share
    /// one transaction (change sets, `contentera-changeset`).
    ///
    /// After the caller commits it must call
    /// [`refresh_if_stale`](Self::refresh_if_stale) to make the change live on
    /// this node right away (other nodes get it through NOTIFY at commit).
    /// When the report says `applied: false`, nothing was written.
    pub(crate) async fn apply_in(
        &self,
        conn: &mut PgConnection,
        change: &Change,
        opts: ApplyOptions,
    ) -> Result<ChangeReport> {
        self.apply_in_tx(conn, change, opts, false, false).await
    }

    /// `concurrently`: compile the indexes that can be built concurrently as
    /// `CREATE INDEX CONCURRENTLY` and do not execute them (the caller built
    /// them before this transaction, under the session DDL lock).
    async fn apply_in_tx(
        &self,
        tx: &mut PgConnection,
        change: &Change,
        opts: ApplyOptions,
        owns_transaction: bool,
        concurrently: bool,
    ) -> Result<ChangeReport> {
        // Cheap, DB-free validation first.
        change.check()?;

        // Fail fast rather than queue behind a stuck lock or long table lock.
        sqlx::query("SET LOCAL lock_timeout = '2s'")
            .execute(&mut *tx)
            .await?;
        // Taken by this session already for a concurrent build (re-entrant).
        if !opts.dry_run {
            sqlx::query("SELECT pg_advisory_xact_lock($1)")
                .bind(DDL_LOCK_KEY)
                .execute(&mut *tx)
                .await?;
        }

        // Decide against the registry as it is now (under the lock).
        let current = store::load_collection(tx, change.collection()).await?;
        let (old, new) = change.derive(current)?;
        check_relations(tx, change, old.as_ref(), new.as_ref()).await?;
        let flex_change = old
            .as_ref()
            .or(new.as_ref())
            .is_some_and(|c| c.has_flex_part());
        if flex_change && self.flex.is_none() {
            return Err(Error::validation(
                "flex collections are not available on this server: configure CONTENTERA_FLEX_DATABASE_URL",
            ));
        }
        let plan = planner::diff(old.as_ref(), new.as_ref())?;
        if !owns_transaction && wants_settle(change) {
            return Err(Error::validation(
                "promoting a flex collection or field needs a transaction of its own and cannot be part of a change set",
            ));
        }
        if flex_change && let Some(hook) = &self.flex {
            hook.preflight(change, old.as_ref(), new.as_ref()).await?;
        }
        let compiled = plan.compile_with(concurrently)?;
        let class = plan.class();
        let current_version = store::current_version_conn(tx).await?;

        let mut report = ChangeReport {
            applied: false,
            dry_run: opts.dry_run,
            confirmation_required: false,
            version: current_version,
            class,
            operations: compiled,
            collection: new.clone(),
        };
        if opts.dry_run || plan.is_empty() {
            return Ok(report);
        }
        if plan.requires_confirmation() && !opts.confirm {
            report.confirmation_required = true;
            return Ok(report);
        }

        let version = store::bump_version(tx).await?;
        write_registry(
            tx,
            change,
            old.as_ref(),
            new.as_ref(),
            &plan,
            version,
            &self.node_id,
        )
        .await?;
        execute_ddl(tx, &report.operations, version, &self.node_id).await?;
        if flex_change && let Some(hook) = &self.flex {
            hook.apply(&mut *tx, change, old.as_ref(), new.as_ref())
                .await?;
        }

        // Delivered by Postgres only if/when this transaction commits.
        sqlx::query("SELECT pg_notify($1, $2)")
            .bind(NOTIFY_CHANNEL)
            .bind(version.to_string())
            .execute(&mut *tx)
            .await?;

        report.applied = true;
        report.version = version;
        Ok(report)
    }
}

/// Changes whose flex side stays open until the registry transaction ends.
fn wants_settle(change: &Change) -> bool {
    match change {
        Change::UpdateCollection { patch, .. } => patch.mode == Some(CollectionMode::Typed),
        Change::UpdateField { patch, .. } => patch.storage == Some(FieldStorage::Typed),
        _ => false,
    }
}

/// The checks of ADR-019 that need the rest of the schema: targets exist and
/// are typed, a collection that others point to cannot be dropped, and
/// inverse names do not clash. Skipped (one cheap query) while no relation
/// exists anywhere and the change declares none.
async fn check_relations(
    tx: &mut PgConnection,
    change: &Change,
    old: Option<&CollectionDef>,
    new: Option<&CollectionDef>,
) -> Result<()> {
    let declares = new.is_some_and(|n| !n.relations.is_empty());
    if !declares {
        let any: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ochna_relations)")
            .fetch_one(&mut *tx)
            .await?;
        if !any {
            return Ok(());
        }
    }
    let Some(name) = new.or(old).map(|c| c.name.clone()) else {
        return Ok(());
    };
    let mut schema = store::load_snapshot_in(tx).await?;
    match new {
        Some(n) => {
            schema.collections.insert(name.clone(), n.clone());
        }
        None => {
            schema.collections.remove(&name);
        }
    }
    relation::validate_in_schema(&schema, &name).map_err(|e| match (change, e) {
        // a clash introduced by a field is the field's conflict
        (Change::AddField { .. }, Error::Validation(m)) => Error::conflict(m),
        (_, e) => e,
    })
}

async fn write_registry(
    tx: &mut PgConnection,
    change: &Change,
    old: Option<&CollectionDef>,
    new: Option<&CollectionDef>,
    plan: &Plan,
    version: i64,
    node_id: &str,
) -> Result<()> {
    let collection = new.or(old).map(|c| c.name.clone()).unwrap_or_default();
    let diff = serde_json::json!({
        "change": change.name(),
        "collection": collection,
        "operations": plan.operations,
    });
    // The version row must exist before journal rows reference it.
    store::insert_version(tx, version, &diff, node_id).await?;
    match (old, new) {
        (None, Some(n)) => {
            store::insert_collection(tx, n, version).await?;
            store::sync_fields(tx, n.id, &n.fields).await?;
            store::sync_relations(tx, n.id, &n.relations).await?;
            store::sync_indexes(tx, n.id, &n.indexes).await?;
        }
        (Some(o), None) => store::delete_collection(tx, o.id).await?,
        (Some(o), Some(n)) => {
            store::sync_fields(tx, n.id, &n.fields).await?;
            if o.relations != n.relations {
                store::sync_relations(tx, n.id, &n.relations).await?;
            }
            if o.indexes != n.indexes {
                store::sync_indexes(tx, n.id, &n.indexes).await?;
            }
            if n.has_flex_part() {
                store::update_flex_settings(tx, n).await?;
            }
            store::touch_collection(tx, n, version).await?;
        }
        (None, None) => {}
    }
    Ok(())
}

/// Execute compiled DDL and journal each operation with its SQL text.
async fn execute_ddl(
    tx: &mut PgConnection,
    ops: &[CompiledOp],
    version: i64,
    node_id: &str,
) -> Result<()> {
    for (seq, op) in ops.iter().enumerate() {
        // Metadata-only steps (annotations) have no SQL and are not journaled
        // as DDL; the version row's diff records them.
        if op.sql.is_empty() {
            continue;
        }
        // Built before the transaction (see `SchemaService::build_concurrently`);
        // only journaled here.
        for stmt in op.sql.iter().filter(|_| !op.concurrently) {
            // SAFETY of AssertSqlSafe: `stmt` was produced by `ddl::compile` from
            // identifiers validated against [a-z][a-z0-9_]* and escaped literals.
            if let Err(e) = sqlx::query(AssertSqlSafe(stmt.clone()))
                .execute(&mut *tx)
                .await
            {
                return Err(ddl_error(e, stmt));
            }
        }
        let seq = i32::try_from(seq).map_err(|_| Error::Internal("too many operations".into()))?;
        store::insert_journal(
            tx,
            version,
            seq,
            &op.kind,
            op.class.as_str(),
            &op.sql.join(";\n"),
            node_id,
        )
        .await?;
    }
    Ok(())
}

/// Take the DDL lock for the session: like the transaction-level lock with
/// its 2 s `lock_timeout`, but polled, so no session setting is left behind.
async fn lock_session(conn: &mut PgConnection) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(DDL_LOCK_KEY)
            .fetch_one(&mut *conn)
            .await?;
        if locked {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(Error::Busy);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// `DROP INDEX CONCURRENTLY IF EXISTS` (outside any transaction).
async fn drop_index_concurrently(conn: &mut PgConnection, name: &str) -> Result<()> {
    let stmt = format!(
        "DROP INDEX CONCURRENTLY IF EXISTS {}",
        ident::quote_ident(name)
    );
    // SAFETY of AssertSqlSafe: a quoted identifier built by the planner.
    sqlx::query(AssertSqlSafe(stmt.clone()))
        .execute(&mut *conn)
        .await
        .map_err(|e| ddl_error(e, &stmt))?;
    Ok(())
}

/// Drop every `INVALID` index on a collection table (`c_*`) of the current
/// schema whose name is one the schema gives (`*_ix`, `*_idx`); others, such
/// as the `*_ccnew` of an operator's `REINDEX CONCURRENTLY`, are left alone.
/// The caller holds the DDL lock, so none of them is being built.
async fn drop_invalid_indexes(conn: &mut PgConnection) -> Result<usize> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT ic.relname::text FROM pg_index i \
         JOIN pg_class ic ON ic.oid = i.indexrelid \
         JOIN pg_class t ON t.oid = i.indrelid \
         JOIN pg_namespace n ON n.oid = t.relnamespace \
         WHERE NOT i.indisvalid AND n.nspname = current_schema() AND t.relname LIKE 'c\\_%' \
           AND (ic.relname LIKE '%\\_ix' OR ic.relname LIKE '%\\_idx')",
    )
    .fetch_all(&mut *conn)
    .await?;
    for name in &names {
        warn!(index = %name, "dropping an invalid index left by an interrupted build");
        drop_index_concurrently(conn, name).await?;
    }
    Ok(names.len())
}

fn ddl_error(e: sqlx::Error, sql: &str) -> Error {
    match Error::from(e) {
        Error::Busy => Error::Busy,
        other => Error::MigrationFailed {
            message: match other {
                // Strip our own "database error:" prefix; the driver message is what matters.
                Error::Database(inner) => inner.to_string(),
                e => e.to_string(),
            },
            sql: Some(sql.to_string()),
        },
    }
}
