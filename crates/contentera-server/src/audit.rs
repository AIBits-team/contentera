//! Recording item writes in the activity log ([`contentera_audit`], ADR-009).
//!
//! Called by the enforcement point ([`crate::enforce`]) after the post-write
//! checks passed, so every protocol (REST, GraphQL, SOAP) is covered by one
//! code path. A plain save of a typed collection is recorded by Database
//! Connect instead, with the same [`activity::record`]. For typed collections the log is written inside the write's own
//! transaction, so a rolled-back write leaves no log; for flex collections
//! (another database) it is written in a main-database transaction that
//! commits right after the flex write. Schema changes are recorded through [`SchemaAudit`], an
//! [`ApplyHook`] that runs inside the schema change's transaction.
//!
//! Bulk writes record **one activity and one revision per item** (so item
//! history and per-item filters stay exact), in three statements per batch;
//! each activity's summary carries `bulk: n` when the write touched more than
//! one item. There is no cap beyond the write's own limits: a filter-targeted
//! bulk update already returns (and therefore holds) every row it changed.

use std::collections::HashMap;

use contentera_audit::{
    ActivityRecord, Actor, AuditService, RevisionRecord, SCHEMA_COLLECTION, actions,
};
use contentera_auth::{Accountability, Action};
use contentera_connect::{ActivityNote, activity};
use contentera_query::Record;
use contentera_schema::{ApplyHook, Change, ChangeReport};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::ApiError;

/// Map an audit failure: the client sees `internal error`, the log the cause.
pub fn audit_error(e: contentera_audit::AuditError) -> ApiError {
    ApiError::internal(format!("activity log: {e}"))
}

/// Everything needed to record one item write.
pub struct ItemWrite<'a> {
    pub who: &'a Accountability,
    pub collection: &'a str,
    pub action: Action,
    /// Ids of the rows the write touched.
    pub ids: &'a [Uuid],
    /// Fields the write set (patch keys plus presets), for the delta of an
    /// update whose item has no earlier revision.
    pub touched: Vec<String>,
    /// Every column of the written rows, keyed by id (empty for deletes).
    pub full: HashMap<String, Record>,
    /// The change set the write belongs to, if any.
    pub change_set: Option<Uuid>,
    /// Record the write as this actor instead of `who` (the scheduler acts as
    /// the system).
    pub actor: Option<Actor>,
    /// A content workflow step (`item.publish`, `item.unpublish`,
    /// `item.schedule`): recorded under this action instead of `item.update`,
    /// with the item's new status in the summary. The revision is the usual
    /// full snapshot plus the delta against the previous revision.
    pub workflow: Option<&'static str>,
    /// The item as it was before this write, when that is not what the latest
    /// revision holds (ADR-017: saving a draft version or publishing one
    /// does not start from the previous revision's snapshot). The delta is
    /// taken against these rows instead.
    pub before: HashMap<String, Record>,
    /// Extra keys for an item's activity summary (the draft version, ...),
    /// keyed by item id.
    pub extra: HashMap<String, Value>,
}

/// The activity of a plain write; `None` for what is not one.
pub fn item_action(action: Action) -> Option<&'static str> {
    match action {
        Action::Create => Some(actions::ITEM_CREATE),
        Action::Update => Some(actions::ITEM_UPDATE),
        Action::Delete => Some(actions::ITEM_DELETE),
        Action::Read | Action::Publish => None,
    }
}

/// Record `w` on `conn` (the write's transaction for typed collections, a
/// transaction on the main database for flex ones).
pub async fn record_items(
    audit: &AuditService,
    conn: &mut PgConnection,
    w: ItemWrite<'_>,
) -> Result<(), ApiError> {
    if w.ids.is_empty() {
        return Ok(());
    }
    let Some(action) = w.workflow.or(item_action(w.action)) else {
        return Ok(());
    };
    let note = ActivityNote {
        actor: w.actor.unwrap_or_else(|| Actor::from_accountability(w.who)),
        ip: w.who.ip.clone(),
        collection: w.collection.to_string(),
        action,
        touched: w.touched,
        change_set: w.change_set,
        before: w.before,
        extra: w.extra,
    };
    let keys = w.ids.iter().map(Uuid::to_string).collect();
    // A keyed request's write commits with its log entry (ADR-021).
    crate::idempotency::mark_committed(conn).await?;
    activity::record(audit, conn, &note, keys, &w.full)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// Records an applied schema change as `schema.apply` with a revision of the
/// collection definition under the `$schema` pseudo collection.
pub struct SchemaAudit<'a> {
    pub audit: &'a AuditService,
    pub who: &'a Accountability,
    /// The change set that applied the change, if any.
    pub change_set: Option<Uuid>,
}

impl ApplyHook for SchemaAudit<'_> {
    async fn after_apply(
        &self,
        tx: &mut PgConnection,
        change: &Change,
        report: &ChangeReport,
    ) -> contentera_core::Result<()> {
        let name = change.collection().to_string();
        // Pending draft versions (ADR-017) follow the schema: a dropped
        // collection, or one that turned its workflow off, has none any
        // more; a dropped or renamed field is dropped or renamed in them.
        let db = |e: contentera_audit::AuditError| match e {
            contentera_audit::AuditError::Database(d) => contentera_core::Error::from(d),
            other => contentera_core::Error::Internal(other.to_string()),
        };
        match change {
            Change::DropCollection { collection } => {
                contentera_audit::versions::delete_collection_drafts(tx, collection)
                    .await
                    .map_err(db)?;
            }
            Change::UpdateCollection { collection, .. } => {
                if report
                    .collection
                    .as_ref()
                    .is_some_and(|d| !d.has_workflow())
                {
                    contentera_audit::versions::delete_collection_drafts(tx, collection)
                        .await
                        .map_err(db)?;
                }
            }
            Change::DropField { collection, field } => {
                contentera_audit::versions::drop_field_in_drafts(tx, collection, field)
                    .await
                    .map_err(db)?;
            }
            Change::UpdateField {
                collection,
                field,
                patch,
            } => {
                if let Some(to) = patch.name.as_deref().filter(|to| *to != field.as_str()) {
                    contentera_audit::versions::rename_field_in_drafts(tx, collection, field, to)
                        .await
                        .map_err(db)?;
                }
            }
            _ => {}
        }
        let data = match &report.collection {
            Some(def) => Some(
                serde_json::to_value(def)
                    .map_err(|e| contentera_core::Error::Internal(e.to_string()))?,
            ),
            None => None,
        };
        let operations: Vec<Value> = report
            .operations
            .iter()
            .map(|o| json!({ "kind": o.kind, "class": o.class.as_str(), "description": o.description }))
            .collect();
        let summary = json!({
            "change": change.name(),
            "schema_version": report.version,
            "class": report.class.as_str(),
            "operations": report.operations.iter().map(|o| o.kind.clone()).collect::<Vec<_>>(),
        });
        crate::idempotency::mark_committed_core(tx).await?;
        let activity =
            ActivityRecord::new(Actor::from_accountability(self.who), actions::SCHEMA_APPLY)
                .item(SCHEMA_COLLECTION, name.clone())
                .ip(self.who.ip.clone())
                .change_set(self.change_set)
                .summary(summary);
        let revision = RevisionRecord {
            collection: SCHEMA_COLLECTION.to_string(),
            item_key: name,
            data,
            delta: Some(json!({ "change": change.name(), "operations": operations })),
        };
        self.audit
            .record(tx, activity, Some(revision))
            .await
            .map_err(|e| match e {
                contentera_audit::AuditError::Database(d) => contentera_core::Error::from(d),
                other => contentera_core::Error::Internal(other.to_string()),
            })?;
        Ok(())
    }
}
