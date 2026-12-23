//! A change set's run (ADR-012): many writes that commit together, on one
//! transaction of the main database and one of the flex database (ADR-023).
//!
//! A session keeps its transactions open between calls, so it is not part
//! of the [`Connector`](crate::Connector) contract: only the database that
//! holds the change sets themselves offers one.

use std::collections::HashMap;

use crate::idempotency::{self, Claim};
use contentera_audit::{ActivityRecord, actions};
use contentera_query::{
    Bind, FieldSelector, Filter, Operation, Output, QueryError, ReadOp, Record, Scope, VarContext,
    bind_all,
    coerce::{Mode, coerce},
    execute_in,
};
use contentera_schema::{
    ApplyOptions, Change, ChangeReport, FieldType, SchemaSnapshot,
    ident::{quote_ident, table_name},
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    ActivityNote, Author, PostgresConnector, SaveError, SavePackage, Saved,
    activity::SYSTEM_FIELDS,
    backend::{Backend, repair},
    hybrid::{ChangeSetSide, Split},
    log,
    save::{self, Entry, ItemStore},
    schema::{DDL_LOCK_KEY, SchemaNote, SchemaService, store},
};

const TRIAL: &str = "contentera_change_replan";

/// Dropping it without [`commit`](Self::commit) rolls everything back.
pub struct Session {
    main: PostgresConnector,
    tx: Transaction<'static, Postgres>,
    /// `None` without a flex database.
    side: Option<ChangeSetSide>,
}

impl PostgresConnector {
    pub async fn session(&self) -> Result<Session, QueryError> {
        Ok(Session {
            tx: self
                .pool
                .begin()
                .await
                .map_err(|e| QueryError::Database(e.into()))?,
            side: self.side(),
            main: self.clone(),
        })
    }

    fn side(&self) -> Option<ChangeSetSide> {
        let flex = self.flex.clone()?;
        Some(ChangeSetSide::new(self.pool.clone(), flex))
    }
}

impl Session {
    /// The main transaction, for the parts of a change set that do not go
    /// through Database Connect yet: permissions, settings and the
    /// change set's own record.
    pub fn conn(&mut self) -> &mut PgConnection {
        &mut self.tx
    }

    /// Hold the schema as it is until the end. Waits at most two seconds for
    /// this and every later lock.
    pub async fn lock_schema(&mut self) -> Result<(), QueryError> {
        self.sql("SET LOCAL lock_timeout = '2s'").await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(DDL_LOCK_KEY)
            .execute(&mut *self.tx)
            .await
            .map_err(|e| QueryError::Database(e.into()))?;
        Ok(())
    }

    /// The schema version, this session's own changes included.
    pub async fn schema_version(&mut self) -> contentera_core::Result<i64> {
        store::current_version_conn(&mut self.tx).await
    }

    /// The schema, this session's own changes included.
    pub async fn schema(&mut self) -> contentera_core::Result<SchemaSnapshot> {
        store::load_snapshot_in(&mut self.tx).await
    }

    /// Plan and apply one schema change; the other nodes hear of it when the
    /// session commits. This node learns it with
    /// [`refresh_if_stale`](SchemaService::refresh_if_stale) after that.
    pub async fn change_schema(
        &mut self,
        service: &SchemaService,
        change: &Change,
        opts: ApplyOptions,
    ) -> contentera_core::Result<ChangeReport> {
        service.apply_in(&mut self.tx, change, opts).await
    }

    /// Run a fixed statement on the main transaction.
    pub(crate) async fn sql(&mut self, sql: &str) -> Result<(), QueryError> {
        sqlx::query(AssertSqlSafe(sql.to_string()))
            .execute(&mut *self.tx)
            .await
            .map_err(|e| QueryError::Database(e.into()))?;
        Ok(())
    }

    /// No statement may take longer than this.
    pub async fn limit_statements(&mut self, seconds: u32) -> Result<(), QueryError> {
        self.sql(&format!("SET LOCAL statement_timeout = '{seconds}s'"))
            .await
    }

    /// `verb` is `SAVEPOINT`, `RELEASE SAVEPOINT` or `ROLLBACK TO SAVEPOINT`;
    /// `name` is a fixed name.
    pub async fn savepoint(&mut self, verb: &str, name: &str) -> Result<(), QueryError> {
        self.sql(&format!("{verb} {name}")).await?;
        match &self.side {
            Some(side) => side.savepoint(verb, name).await,
            None => Ok(()),
        }
    }

    /// Begin a dry run before the first write; [`end_trial`](Self::end_trial)
    /// takes everything since back.
    pub async fn begin_trial(&mut self) -> Result<(), QueryError> {
        self.sql(&format!("SAVEPOINT {TRIAL}")).await
    }

    pub async fn end_trial(&mut self) -> Result<(), QueryError> {
        // A new flex side: the old one also remembers which items it wrote.
        self.side = self.main.side();
        self.sql(&format!("ROLLBACK TO SAVEPOINT {TRIAL}")).await
    }

    /// Record what the flex side must become, so that it can be repeated if
    /// its commit is lost. Nothing may be written after it.
    pub async fn prepare(&mut self) -> Result<(), QueryError> {
        match &self.side {
            Some(side) => side.prepare(&mut self.tx).await,
            None => Ok(()),
        }
    }

    /// Commit after [`prepare`](Self::prepare). The main commit decides; the
    /// flex side follows, and is repaired if its commit is lost.
    pub async fn commit(self) -> Result<(), QueryError> {
        self.tx
            .commit()
            .await
            .map_err(|e| QueryError::Database(e.into()))?;
        if let Some(side) = self.side {
            side.finish().await;
        }
        Ok(())
    }

    pub async fn rollback(self) -> Result<(), QueryError> {
        self.tx
            .rollback()
            .await
            .map_err(|e| QueryError::Database(e.into()))
    }

    /// Add an activity to the log, and mark the idempotency claim with it
    /// (ADR-021).
    pub async fn record(
        &mut self,
        claim: Option<&Claim>,
        activity: ActivityRecord,
    ) -> Result<(), SaveError> {
        if let Some(claim) = claim {
            idempotency::mark_committed(&mut self.tx, claim).await?;
        }
        log::record(&mut self.tx, activity, None).await?;
        Ok(())
    }

    /// Add a change made with [`change_schema`](Self::change_schema) to the log.
    pub async fn record_schema(
        &mut self,
        note: &SchemaNote,
        change: &Change,
        report: &ChangeReport,
    ) -> contentera_core::Result<()> {
        note.record(&mut self.tx, change, report).await
    }

    /// Run a package with its activity entries.
    pub async fn save(
        &mut self,
        schema: &SchemaSnapshot,
        p: &SavePackage,
    ) -> Result<Saved, SaveError> {
        let backend = self.backend(schema, &p.collection).await?;
        let (saved, entries) = save::apply(&backend, &mut self.tx, schema, p).await?;
        save::record(&mut self.tx, p.claim.as_ref(), entries).await?;
        Ok(saved)
    }

    /// Items of a typed collection, whatever the caller may see.
    pub async fn read(
        &mut self,
        schema: &SchemaSnapshot,
        op: ReadOp,
    ) -> Result<Output, QueryError> {
        let (op, scope) = (Operation::Read(op), Scope::unrestricted());
        execute_in(&mut self.tx, schema, op, scope, VarContext::anonymous()).await
    }

    /// How many items the table of `collection` has.
    pub async fn count(&mut self, collection: &str) -> Result<u64, QueryError> {
        // The name was validated by the registry.
        let table = quote_ident(&table_name(collection));
        let n: i64 = sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(&mut *self.tx)
            .await?;
        Ok(u64::try_from(n).unwrap_or(0))
    }

    /// The backend of `collection` on the run's shared flex side. Pending
    /// redo rows of the collection are replayed first, once per run, before
    /// the run holds any of its locks.
    async fn backend(
        &self,
        schema: &SchemaSnapshot,
        collection: &str,
    ) -> Result<Backend, QueryError> {
        let backend = self.main.backend(schema, collection)?;
        let (flex, hybrid) = match &backend {
            Backend::Typed => return Ok(backend),
            Backend::Flex(flex) => (flex, false),
            Backend::Split(s) => (&s.flex, s.hybrid),
        };
        let side = self.side.as_ref().ok_or_else(|| {
            QueryError::Internal(format!("no flex side for the change set on '{collection}'"))
        })?;
        if side.first_use(collection) {
            repair(&self.main.pool, flex, schema, collection).await?;
        }
        let (main, flex) = (self.main.pool.clone(), flex.clone());
        let split = Split::in_change_set(main, flex, hybrid, collection, side);
        Ok(Backend::Split(split))
    }

    /// The whole item `key`, for the state before a write: read without any
    /// scope after locking it (its row, or its flex entity). `fields` narrows
    /// it; those of the flex part that the item lacks are `null`.
    pub async fn read_item(
        &mut self,
        schema: &SchemaSnapshot,
        collection: &str,
        key: Uuid,
        fields: Option<&[String]>,
    ) -> Result<Option<Record>, QueryError> {
        let def = schema
            .collection(collection)
            .ok_or_else(|| QueryError::UnknownCollection(collection.to_string()))?;
        let backend = self.backend(schema, collection).await?;
        match &backend {
            Backend::Split(split) if !def.is_hybrid() => {
                split.lock_only(&[key]).await?;
            }
            _ => {
                let table = quote_ident(&def.table_name());
                let lock = format!("SELECT 1 FROM {table} WHERE \"id\" = $1 FOR UPDATE");
                sqlx::query(AssertSqlSafe(lock))
                    .bind(key)
                    .execute(&mut *self.tx)
                    .await?;
            }
        }
        let mut op = ReadOp::new(collection);
        op.filter = Some(Filter::from_json(&json!({ "id": key }))?);
        op.limit = 1;
        if let (Backend::Typed, Some(fields)) = (&backend, fields) {
            let known = fields.iter().filter(|f| def.field(f).is_some());
            let mut wanted: Vec<_> = known.map(FieldSelector::field).collect();
            wanted.push(FieldSelector::field("id"));
            op.fields = Some(wanted);
        }
        let (op, scope) = (Operation::Read(op), Scope::unrestricted());
        let out = backend
            .run_in(&mut self.tx, schema, op, scope, VarContext::anonymous())
            .await?;
        let Some(mut row) = out.rows.into_iter().next() else {
            return Ok(None);
        };
        if let (Backend::Split(_), Some(fields)) = (&backend, fields) {
            row.retain(|k, _| k == "id" || fields.contains(k));
            for f in fields {
                if def.stores_in_flex(f) && !row.contains_key(f) {
                    row.insert(f.clone(), Value::Null);
                }
            }
        }
        Ok(Some(row))
    }

    /// Put back an item that a change set deleted, with its system columns,
    /// and record it as a create.
    pub async fn restore(
        &mut self,
        schema: &SchemaSnapshot,
        collection: &str,
        data: &Record,
        by: Author,
        claim: Option<&Claim>,
    ) -> Result<(), SaveError> {
        let def = schema
            .collection(collection)
            .ok_or_else(|| QueryError::UnknownCollection(collection.to_string()))?;
        let id = data
            .get("id")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| QueryError::InvalidValue {
                field: "id".into(),
                message: "a restored row needs its 'id'".into(),
            })?;
        let backend = self.backend(schema, collection).await?;
        if matches!(backend, Backend::Typed) || def.is_hybrid() {
            let mut row = data.clone();
            row.retain(|k, _| !def.stores_in_flex(k));
            self.insert_row(schema, collection, &row).await?;
        }
        if let Backend::Split(split) = &backend {
            let mut part = data.clone();
            part.retain(|k, v| {
                !SYSTEM_FIELDS.contains(&k.as_str()) && def.stores_in_flex(k) && !v.is_null()
            });
            let text = |k: &str| data.get(k).and_then(Value::as_str);
            // A hybrid item's times are in its table row.
            let times = text("created_at")
                .zip(text("updated_at"))
                .filter(|_| !def.is_hybrid());
            split.restore(id, part, times).await?;
        }
        let vars = VarContext::anonymous();
        let full =
            save::full_rows(&backend, &mut self.tx, schema, collection, &[id], &vars).await?;
        let entry = Entry {
            note: ActivityNote {
                actor: by.actor,
                ip: by.ip,
                collection: collection.to_string(),
                action: actions::ITEM_CREATE,
                touched: Vec::new(),
                change_set: by.change_set,
                before: HashMap::new(),
                extra: HashMap::from([(id.to_string(), json!({ "restored": true }))]),
            },
            keys: vec![id.to_string()],
            full,
        };
        save::record(&mut self.tx, claim, vec![entry]).await
    }

    /// Insert a whole table row, system columns included. Identifiers come
    /// from the snapshot (validated names, quoted), values are bound.
    async fn insert_row(
        &mut self,
        schema: &SchemaSnapshot,
        collection: &str,
        data: &Record,
    ) -> Result<(), QueryError> {
        let def = schema
            .collection(collection)
            .ok_or_else(|| QueryError::UnknownCollection(collection.to_string()))?;
        let mut cols = Vec::with_capacity(data.len());
        let mut binds: Vec<Bind> = Vec::with_capacity(data.len());
        for (k, v) in data {
            let ty = match k.as_str() {
                "id" => FieldType::Uuid,
                "created_at" | "updated_at" => FieldType::Timestamp,
                f => {
                    def.field(f)
                        .ok_or_else(|| QueryError::UnknownField {
                            collection: collection.to_string(),
                            field: f.to_string(),
                        })?
                        .field_type
                }
            };
            cols.push(quote_ident(k));
            binds.push(if v.is_null() {
                Bind::Null(ty)
            } else {
                coerce(ty, k, v, Mode::Write)?
            });
        }
        let values: Vec<String> = binds
            .iter()
            .enumerate()
            .map(|(i, b)| b.placeholder(i + 1))
            .collect();
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            quote_ident(&def.table_name()),
            cols.join(", "),
            values.join(", ")
        );
        bind_all(&sql, &binds).execute(&mut *self.tx).await?;
        Ok(())
    }
}
