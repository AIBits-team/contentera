//! The activity entries and revisions of written items (ADR-009), recorded
//! inside the write's own transaction.

use std::borrow::Cow;

use std::collections::HashMap;

use contentera_audit::{ActivityRecord, Actor, RevisionRecord, actions, delta, pick};
use contentera_query::Record;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{SaveError, log};

/// Columns the server sets itself; a delta leaves them out.
pub const SYSTEM_FIELDS: [&str; 3] = ["id", "created_at", "updated_at"];

/// What a write says about itself in the activity log.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ActivityNote {
    pub actor: Actor,
    pub ip: Option<String>,
    pub collection: String,
    /// One of [`actions`]: `item.create`, `item.update`, `item.delete` or a
    /// content workflow step, which is an update of the status fields.
    pub action: Cow<'static, str>,
    /// Fields the write set (patch keys plus presets), for the delta of an
    /// update whose item has no earlier revision.
    pub touched: Vec<String>,
    /// The change set the write belongs to, if any.
    pub change_set: Option<Uuid>,
    /// The item as it was before, by key, where that is not what the latest
    /// revision holds (ADR-017).
    pub before: HashMap<String, Record>,
    /// Extra keys of an item's activity summary, by key.
    pub extra: HashMap<String, Value>,
}

/// Append one activity and one revision for each of `keys` on `conn`. `full`
/// holds every column of the written rows by key (empty for deletes).
pub async fn record(
    conn: &mut PgConnection,
    note: &ActivityNote,
    keys: Vec<String>,
    full: &HashMap<String, Record>,
) -> Result<(), SaveError> {
    let created = note.action == actions::ITEM_CREATE;
    let deleted = note.action == actions::ITEM_DELETE;
    let updated = note.action == actions::ITEM_UPDATE;
    let workflow = !(created || deleted || updated);
    let mut previous = if created || deleted {
        HashMap::new()
    } else {
        log::latest_data(conn, &note.collection, &keys).await?
    };
    for (k, row) in &note.before {
        previous.insert(k.clone(), row.clone());
    }

    let bulk = keys.len();
    let mut entries = Vec::with_capacity(bulk);
    for key in keys {
        let (data, change) = if deleted {
            (None, None)
        } else {
            let row = full.get(&key).ok_or_else(|| {
                SaveError::Internal(format!("written row {key} not visible to its transaction"))
            })?;
            let d = match previous.get(&key) {
                None if !created => pick(row, &note.touched),
                prev => delta(prev, row, &SYSTEM_FIELDS),
            };
            (Some(Value::Object(row.clone())), Some(d))
        };
        let mut summary = json!({});
        if let Some(d) = &change {
            summary["fields"] = json!(d.keys().collect::<Vec<_>>());
        }
        if bulk > 1 {
            summary["bulk"] = json!(bulk);
        }
        if workflow && let Some(row) = full.get(&key) {
            for f in contentera_schema::workflow::FIELDS {
                if let Some(v) = row.get(f) {
                    summary[f] = v.clone();
                }
            }
        }
        if let Some(Value::Object(extra)) = note.extra.get(&key) {
            for (k, v) in extra {
                summary[k] = v.clone();
            }
        }
        let activity = ActivityRecord::new(note.actor, &*note.action)
            .item(note.collection.as_str(), key.clone())
            .ip(note.ip.clone())
            .change_set(note.change_set)
            .summary(summary);
        let revision = RevisionRecord {
            collection: note.collection.clone(),
            item_key: key,
            data,
            delta: change.map(Value::Object),
        };
        entries.push((activity, Some(revision)));
    }
    log::record_batch(conn, entries).await?;
    Ok(())
}
