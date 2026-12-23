//! Recording schema changes in the activity log ([`contentera_audit`],
//! ADR-009), through [`SchemaAudit`], an [`ApplyHook`] that runs inside the
//! schema change's transaction. Item writes are recorded with the save itself
//! ([`contentera_connect::save`]).

use contentera_audit::{
    ActivityRecord, Actor, AuditService, RevisionRecord, SCHEMA_COLLECTION, actions,
};
use contentera_auth::Accountability;
use contentera_connect::ApplyHook;
use contentera_schema::{Change, ChangeReport};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::ApiError;

/// Map an audit failure: the client sees `internal error`, the log the cause.
pub fn audit_error(e: contentera_audit::AuditError) -> ApiError {
    ApiError::internal(format!("activity log: {e}"))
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
