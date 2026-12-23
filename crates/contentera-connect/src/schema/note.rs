//! Recording a schema change in the activity log (ADR-009).

use crate::idempotency::{Claim, MarkError, mark_committed};
use crate::log::LogError;
use contentera_audit::{ActivityRecord, Actor, RevisionRecord, SCHEMA_COLLECTION, actions};
use contentera_core::{Error, Result};
use contentera_schema::{Change, ChangeReport};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{log, versions};

/// Who makes a schema change, for the activity log: `schema.apply` with a
/// revision of the collection's definition under the `$schema` pseudo
/// collection.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SchemaNote {
    pub actor: Actor,
    pub ip: Option<String>,
    /// The change set that applies the change, if any.
    pub change_set: Option<Uuid>,
    /// Marked together with the change (ADR-021).
    pub claim: Option<Claim>,
}

fn core(e: LogError) -> Error {
    match e {
        LogError::Database(d) => d.into(),
        other => Error::Internal(other.to_string()),
    }
}

impl SchemaNote {
    /// Inside the change's own transaction.
    pub(crate) async fn record(
        &self,
        conn: &mut PgConnection,
        change: &Change,
        report: &ChangeReport,
    ) -> Result<()> {
        let name = change.collection().to_string();
        // Pending draft versions (ADR-017) follow the schema: a dropped
        // collection, or one that turned its workflow off, has none any
        // more; a dropped or renamed field is dropped or renamed in them.
        match change {
            Change::DropCollection { collection } => {
                versions::delete_collection_drafts(conn, collection)
                    .await
                    .map_err(core)?;
            }
            Change::UpdateCollection { collection, .. } => {
                if report
                    .collection
                    .as_ref()
                    .is_some_and(|d| !d.has_workflow())
                {
                    versions::delete_collection_drafts(conn, collection)
                        .await
                        .map_err(core)?;
                }
            }
            Change::DropField { collection, field } => {
                versions::drop_field_in_drafts(conn, collection, field)
                    .await
                    .map_err(core)?;
            }
            Change::UpdateField {
                collection,
                field,
                patch,
            } => {
                if let Some(to) = patch.name.as_deref().filter(|to| *to != field.as_str()) {
                    versions::rename_field_in_drafts(conn, collection, field, to)
                        .await
                        .map_err(core)?;
                }
            }
            _ => {}
        }
        let data = match &report.collection {
            Some(def) => {
                Some(serde_json::to_value(def).map_err(|e| Error::Internal(e.to_string()))?)
            }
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
        if let Some(claim) = &self.claim {
            mark_committed(conn, claim).await.map_err(|e| match e {
                MarkError::Superseded => Error::Conflict(e.to_string()),
                MarkError::Database(d) => d.into(),
            })?;
        }
        let activity = ActivityRecord::new(self.actor, actions::SCHEMA_APPLY)
            .item(SCHEMA_COLLECTION, name.clone())
            .ip(self.ip.clone())
            .change_set(self.change_set)
            .summary(summary);
        let revision = RevisionRecord {
            collection: SCHEMA_COLLECTION.to_string(),
            item_key: name,
            data,
            delta: Some(json!({ "change": change.name(), "operations": operations })),
        };
        log::record(conn, activity, Some(revision))
            .await
            .map_err(core)?;
        Ok(())
    }
}
