//! Saves on a change set's transaction (ADR-012), which the caller commits.
//! Collections with a flex part are written on the run's [`ChangeSetSide`].
//!
//! Change sets bring their own connection, so this is not part of the
//! [`Connector`](crate::Connector) contract. A session replaces it when
//! change sets move behind the contract themselves (DC2).

use std::collections::HashMap;

use contentera_audit::actions;
use contentera_db::idempotency::Claim;
use contentera_query::{Filter, Operation, QueryError, ReadOp, Record, Scope, VarContext};
use contentera_schema::{SchemaSnapshot, ident::quote_ident};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use crate::{
    ActivityNote, Author, PostgresConnector, SaveError, SavePackage, Saved,
    activity::SYSTEM_FIELDS,
    backend::{Backend, repair},
    hybrid::{ChangeSetSide, Split},
    save::{self, Entry, ItemStore},
};

impl PostgresConnector {
    /// The flex side of one run of a change set; `None` without a flex
    /// database.
    pub fn change_set_side(&self) -> Option<ChangeSetSide> {
        let flex = self.flex.clone()?;
        Some(ChangeSetSide::new(self.pool.clone(), flex))
    }

    /// Run a package on `conn`, with its activity entries. Nothing is
    /// committed.
    pub async fn save_in(
        &self,
        conn: &mut PgConnection,
        side: Option<&ChangeSetSide>,
        schema: &SchemaSnapshot,
        p: &SavePackage,
    ) -> Result<Saved, SaveError> {
        let backend = self.in_change_set(side, schema, &p.collection).await?;
        let (saved, entries) = save::apply(&backend, conn, schema, p).await?;
        save::record(&self.audit, conn, p.claim.as_ref(), entries).await?;
        Ok(saved)
    }

    /// The backend of `collection` on the run's shared flex side. Pending
    /// redo rows of the collection are replayed first, once per run, before
    /// the run holds any of its locks.
    async fn in_change_set(
        &self,
        side: Option<&ChangeSetSide>,
        schema: &SchemaSnapshot,
        collection: &str,
    ) -> Result<Backend, QueryError> {
        let backend = self.backend(schema, collection)?;
        let (flex, hybrid) = match &backend {
            Backend::Typed => return Ok(backend),
            Backend::Flex(flex) => (flex, false),
            Backend::Split(s) => (&s.flex, s.hybrid),
        };
        let side = side.ok_or_else(|| {
            QueryError::Internal(format!("no flex side for the change set on '{collection}'"))
        })?;
        if side.first_use(collection) {
            repair(&self.pool, flex, schema, collection).await?;
        }
        let (main, flex) = (self.pool.clone(), flex.clone());
        let split = Split::in_change_set(main, flex, hybrid, collection, side);
        Ok(Backend::Split(split))
    }

    /// The whole item `key` of a collection with a flex part, for a change
    /// set's before-state: read without any scope, after locking it (its
    /// typed row, or its flex entity). Fields of the flex part that `fields`
    /// asks for and the item lacks are `null`.
    pub async fn read_item_in(
        &self,
        conn: &mut PgConnection,
        side: Option<&ChangeSetSide>,
        schema: &SchemaSnapshot,
        collection: &str,
        key: Uuid,
        fields: Option<&[String]>,
    ) -> Result<Option<Record>, QueryError> {
        let def = schema
            .collection(collection)
            .ok_or_else(|| QueryError::UnknownCollection(collection.to_string()))?;
        let backend = self.in_change_set(side, schema, collection).await?;
        let Backend::Split(split) = &backend else {
            return Err(QueryError::Internal(
                "not a flex or hybrid collection".into(),
            ));
        };
        if def.is_hybrid() {
            let table = quote_ident(&def.table_name());
            let lock = format!("SELECT 1 FROM {table} WHERE \"id\" = $1 FOR UPDATE");
            sqlx::query(AssertSqlSafe(lock))
                .bind(key)
                .execute(&mut *conn)
                .await?;
        } else {
            split.lock_only(&[key]).await?;
        }
        let mut op = ReadOp::new(collection);
        op.filter = Some(Filter::from_json(&json!({ "id": key }))?);
        op.limit = 1;
        let (op, scope) = (Operation::Read(op), Scope::unrestricted());
        let out = backend
            .run_in(conn, schema, op, scope, VarContext::anonymous())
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

    /// Put back the flex part of an item a change set deleted, with its
    /// system columns, and record the restore as a create. The caller has
    /// inserted the item's table row, if the collection has a table.
    #[allow(clippy::too_many_arguments)]
    pub async fn restore_in(
        &self,
        conn: &mut PgConnection,
        side: Option<&ChangeSetSide>,
        schema: &SchemaSnapshot,
        collection: &str,
        id: Uuid,
        data: &Record,
        by: Author,
        claim: Option<&Claim>,
    ) -> Result<(), SaveError> {
        let def = schema
            .collection(collection)
            .ok_or_else(|| QueryError::UnknownCollection(collection.to_string()))?;
        let backend = self.in_change_set(side, schema, collection).await?;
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
        let full = save::full_rows(&backend, conn, schema, collection, &[id], &vars).await?;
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
        save::record(&self.audit, conn, claim, vec![entry]).await
    }
}
