//! Pending draft versions of published items (ADR-017).
//!
//! A collection with the `draft_publish` workflow keeps its published item in
//! its own table; an edit of a published item is stored here instead, as a
//! sparse `patch` (the fields the draft changes), until it is published or
//! discarded.

use chrono::{DateTime, Utc};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::model::Actor;

/// A pending draft version of one item.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DraftVersion {
    pub collection: String,
    pub item_key: Uuid,
    /// Opaque, strictly increasing: changes on every save, never reused.
    pub version: i64,
    /// The changed fields and their new values.
    pub patch: Map<String, Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub created_by: Actor,
    pub updated_by: Actor,
}

/// Put the patch of a draft over `row` (the item as stored): a field is
/// replaced only when `row` has it, so a read that selected some fields, or
/// that the caller's permissions limit, shows exactly those fields.
/// `updated_at` takes the draft's time.
pub fn overlay(row: &mut Map<String, Value>, draft: &DraftVersion) {
    for (k, v) in &draft.patch {
        if row.contains_key(k) {
            row.insert(k.clone(), v.clone());
        }
    }
    if row.contains_key("updated_at") {
        row.insert(
            "updated_at".into(),
            Value::String(
                draft
                    .updated_at
                    .to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn draft(patch: Value) -> DraftVersion {
        DraftVersion {
            collection: "post".into(),
            item_key: Uuid::nil(),
            version: 7,
            patch: patch.as_object().cloned().unwrap(),
            created_at: Utc::now(),
            updated_at: "2026-12-08T10:00:00Z".parse().unwrap(),
            created_by: Actor::system(),
            updated_by: Actor::system(),
        }
    }

    #[test]
    fn overlay_replaces_only_fields_the_row_has() {
        let mut row = json!({"id": "1", "title": "old", "updated_at": "x"})
            .as_object()
            .cloned()
            .unwrap();
        overlay(&mut row, &draft(json!({"title": "new", "hidden": 1})));
        assert_eq!(row["title"], "new");
        assert!(
            !row.contains_key("hidden"),
            "a field the read does not show stays hidden"
        );
        assert_eq!(row["updated_at"], "2026-12-08T10:00:00.000000Z");
    }
}
