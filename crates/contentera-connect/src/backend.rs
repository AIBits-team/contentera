//! Where the items of a collection of our own live, by its mode: typed
//! tables, the flex database, or both.
//!
//! What needs a connection of each database takes the flex one first.
//! Requests that took them in different orders would wait for each other
//! once both pools are used up.

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use contentera_flex::FlexStore;
use contentera_query::{
    FieldSelector, Filter, Operation, Output, QueryError, ReadOp, Scope, SortSpec, VarContext,
};
use contentera_schema::{
    CollectionDef, CollectionMode, SchemaSnapshot,
    workflow::{DRAFT, PUBLISH_AT, PUBLISHED, STATUS, UNPUBLISH_AT},
};
use serde_json::json;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    SaveError,
    hybrid::{self, Split, ids_of},
    save::{ItemStore, Tables},
};

pub(crate) enum Backend {
    Typed,
    /// A flex collection without drafts. A save runs on the flex database and
    /// needs the main one only for the log, at the end: saves that wait while
    /// the collection moves into a table do not use up the main pool.
    Flex(FlexStore),
    /// A main transaction plus a flex side transaction: hybrid collections,
    /// flex collections with content versions, and every collection with a
    /// flex part that a change set writes ([`hybrid`]).
    Split(Split),
}

/// The answer when the flex database cannot be reached.
fn unavailable(collection: &str) -> QueryError {
    QueryError::Unavailable(format!(
        "'{collection}' keeps its data in the flex database, which is unreachable right now, retry shortly"
    ))
}

/// A connection failure on the flex database makes later flex requests fail
/// at once (until the health probe sees it answer again).
fn note_failure(flex: &FlexStore, e: &QueryError) {
    if let QueryError::Database(e) = e
        && contentera_db::is_unavailable(e)
    {
        flex.set_available(false);
    }
}

/// Replay committed writes of `collection` whose flex part is still pending.
pub(crate) async fn repair(
    main: &PgPool,
    flex: &FlexStore,
    schema: &SchemaSnapshot,
    collection: &str,
) -> Result<(), QueryError> {
    match hybrid::repair(main, flex, schema, Some(collection)).await {
        Ok(_) => Ok(()),
        Err(e @ QueryError::Database(_)) => {
            note_failure(flex, &e);
            Err(unavailable(collection))
        }
        Err(e) => Err(e),
    }
}

impl Backend {
    /// The backend of `collection`. An unknown one is served by the typed
    /// backend, which answers `unknown_collection`.
    pub fn of(
        main: &PgPool,
        flex: Option<&FlexStore>,
        schema: &SchemaSnapshot,
        collection: &str,
    ) -> Result<Backend, QueryError> {
        let Some(def) = schema
            .collection(collection)
            .filter(|d| matches!(d.mode, CollectionMode::Flex | CollectionMode::Hybrid))
        else {
            return Ok(Backend::Typed);
        };
        let flex = flex.ok_or_else(|| {
            QueryError::Unavailable(format!(
                "'{collection}' is a flex collection but this server has no flex database (CONTENTERA_FLEX_DATABASE_URL)"
            ))
        })?;
        if !flex.is_available() {
            return Err(QueryError::Unavailable(format!(
                "'{collection}' is a flex collection and the flex database is unreachable right now, retry shortly"
            )));
        }
        // Drafts are kept in the main database.
        Ok(if def.is_hybrid() || def.has_workflow() {
            let (main, flex) = (main.clone(), flex.clone());
            Backend::Split(Split::new(main, flex, def.is_hybrid(), collection))
        } else {
            Backend::Flex(flex.clone())
        })
    }

    fn flex(&self) -> Option<&FlexStore> {
        match self {
            Backend::Typed => None,
            Backend::Flex(f) => Some(f),
            Backend::Split(s) => Some(&s.flex),
        }
    }

    fn noted<T>(&self, r: Result<T, QueryError>) -> Result<T, QueryError> {
        if let (Some(flex), Err(e)) = (self.flex(), &r) {
            note_failure(flex, e);
        }
        r
    }

    /// Read in statements of its own.
    pub async fn read(
        &self,
        main: &PgPool,
        schema: &SchemaSnapshot,
        op: ReadOp,
        scope: Scope,
        vars: VarContext,
    ) -> Result<Output, QueryError> {
        let op = Operation::Read(op);
        self.noted(match self {
            Backend::Typed => contentera_query::execute(main, schema, op, scope, vars).await,
            Backend::Flex(flex) => flex.execute(op, scope, vars).await,
            Backend::Split(s) => s.run(schema, op, scope, vars).await,
        })
    }

    /// Begin a save of `collection`: on the flex database when all of it is
    /// there, on the main one otherwise. What earlier writes of the
    /// collection left pending is replayed first.
    pub async fn begin(
        &self,
        main: &PgPool,
        schema: &SchemaSnapshot,
        collection: &str,
    ) -> Result<Transaction<'static, Postgres>, QueryError> {
        if let Some(flex) = self.flex() {
            repair(main, flex, schema, collection).await?;
        }
        match self {
            Backend::Flex(flex) => self.noted(flex.pool().begin().await.map_err(Into::into)),
            Backend::Split(s) => {
                self.noted(s.open().await)?;
                Ok(main.begin().await?)
            }
            Backend::Typed => Ok(main.begin().await?),
        }
    }

    /// Whether a save commits its flex part before the main one, which holds
    /// the mark of its idempotency key.
    pub fn commits_flex_first(&self) -> bool {
        match self {
            Backend::Typed => false,
            Backend::Flex(_) => true,
            Backend::Split(s) => !s.hybrid,
        }
    }

    pub async fn commit(&self, tx: Transaction<'static, Postgres>) -> Result<(), SaveError> {
        match self {
            Backend::Split(s) => s.commit(tx).await,
            _ => Ok(tx.commit().await?),
        }
    }
}

#[async_trait]
impl ItemStore for Backend {
    async fn run_in(
        &self,
        conn: &mut PgConnection,
        schema: &SchemaSnapshot,
        op: Operation,
        scope: Scope,
        vars: VarContext,
    ) -> Result<Output, QueryError> {
        self.noted(match self {
            Backend::Typed => Tables.run_in(conn, schema, op, scope, vars).await,
            Backend::Flex(flex) => flex.execute_in(conn, op, scope, vars).await,
            Backend::Split(s) => s.run_in(conn, schema, op, scope, vars).await,
        })
    }

    async fn savepoint(&self, conn: &mut PgConnection, sql: &str) -> Result<(), QueryError> {
        Tables.savepoint(conn, sql).await?;
        match self {
            Backend::Split(s) => s.side_sql(sql).await,
            _ => Ok(()),
        }
    }

    async fn lock(
        &self,
        conn: &mut PgConnection,
        def: &CollectionDef,
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, String)>, QueryError> {
        match self {
            // A flex collection's items are entities in the flex database.
            Backend::Split(s) if !s.hybrid => {
                let locked = s.lock_entities(ids).await?;
                // That lock ends with the flex commit, which comes before the
                // one that changes the drafts. This one ends with the drafts',
                // so the next in line sees them. Whoever holds it only has
                // its commits left to do, so waiting cannot deadlock.
                let keys: Vec<String> = locked
                    .iter()
                    .map(|(id, _)| format!("{}/{id}", def.name))
                    .collect();
                sqlx::query(
                    "SELECT pg_advisory_xact_lock(hashtextextended(k, 0)) \
                     FROM UNNEST($1::text[]) AS t(k)",
                )
                .bind(keys)
                .execute(conn)
                .await?;
                Ok(locked)
            }
            _ => Tables.lock(conn, def, ids).await,
        }
    }

    async fn due(
        &self,
        conn: &mut PgConnection,
        schema: &SchemaSnapshot,
        def: &CollectionDef,
        publish: bool,
        now: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<Uuid>, QueryError> {
        if !matches!(self, Backend::Split(s) if !s.hybrid) {
            return Tables.due(conn, schema, def, publish, now, limit).await;
        }
        // Not locked here: the transition locks them and leaves alone what
        // another node changed meanwhile.
        let (due, status) = if publish {
            (PUBLISH_AT, json!([DRAFT, PUBLISHED]))
        } else {
            (UNPUBLISH_AT, json!([PUBLISHED]))
        };
        let at = now.to_rfc3339_opts(SecondsFormat::Micros, true);
        let filter = json!({ (due): { "_lte": at }, (STATUS): { "_in": status } });
        let mut op = ReadOp::new(&def.name);
        op.fields = Some(vec![FieldSelector::field("id")]);
        op.filter = Some(Filter::from_json(&filter)?);
        op.sort = vec![SortSpec::asc(due)];
        op.limit = limit;
        let vars = VarContext::anonymous();
        let found = self
            .run_in(
                conn,
                schema,
                Operation::Read(op),
                Scope::unrestricted(),
                vars,
            )
            .await?;
        Ok(ids_of(&found.rows))
    }
}
