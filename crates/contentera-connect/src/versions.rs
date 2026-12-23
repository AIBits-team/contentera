//! The stored draft versions of published items (ADR-017). Everything runs
//! inside the transaction that holds the lock of the item's published row,
//! which is what serialises everybody who touches one item's draft.

use crate::log::Result;
use std::collections::HashMap;

use contentera_audit::{Actor, ActorKind, versions::DraftVersion};
use serde_json::{Map, Value};
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

fn actor(kind: &str, id: Uuid, on_behalf_of: Option<Uuid>) -> Actor {
    Actor {
        kind: ActorKind::parse(kind).unwrap_or(ActorKind::System),
        id,
        on_behalf_of,
    }
}

fn draft_row(r: &PgRow) -> Result<DraftVersion> {
    let patch: Value = r.try_get("patch")?;
    let on_behalf_of: Option<Uuid> = r.try_get("on_behalf_of")?;
    Ok(DraftVersion {
        collection: r.try_get("collection")?,
        item_key: r.try_get("item_key")?,
        version: r.try_get("version")?,
        patch: match patch {
            Value::Object(m) => m,
            _ => Map::new(),
        },
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
        created_by: actor(
            &r.try_get::<String, _>("created_kind")?,
            r.try_get("created_by")?,
            None,
        ),
        updated_by: actor(
            &r.try_get::<String, _>("updated_kind")?,
            r.try_get("updated_by")?,
            on_behalf_of,
        ),
    })
}

/// The drafts of `keys` of `collection`, keyed by item.
pub async fn get_drafts(
    conn: &mut PgConnection,
    collection: &str,
    keys: &[Uuid],
) -> Result<HashMap<Uuid, DraftVersion>> {
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        "SELECT collection, item_key, version, patch, created_at, updated_at, created_by, \
                created_kind, updated_by, updated_kind, on_behalf_of \
         FROM ochna_item_drafts WHERE collection = $1 AND item_key = ANY($2)",
    )
    .bind(collection)
    .bind(keys)
    .fetch_all(&mut *conn)
    .await?;
    let mut out = HashMap::with_capacity(rows.len());
    for r in &rows {
        let d = draft_row(r)?;
        out.insert(d.item_key, d);
    }
    Ok(out)
}

/// Insert the draft of `key` or replace its patch; returns the new version
/// token. `created_*` is kept when the draft already exists.
pub async fn save_draft(
    conn: &mut PgConnection,
    collection: &str,
    key: Uuid,
    patch: &Map<String, Value>,
    by: Actor,
) -> Result<i64> {
    let version: i64 = sqlx::query_scalar(
        "INSERT INTO ochna_item_drafts \
            (collection, item_key, patch, created_by, created_kind, updated_by, updated_kind, on_behalf_of) \
         VALUES ($1, $2, $3, $4, $5, $4, $5, $6) \
         ON CONFLICT (collection, item_key) DO UPDATE SET \
            version = nextval('ochna_item_draft_version_seq'), patch = EXCLUDED.patch, \
            updated_at = now(), updated_by = EXCLUDED.updated_by, \
            updated_kind = EXCLUDED.updated_kind, on_behalf_of = EXCLUDED.on_behalf_of \
         RETURNING version",
    )
    .bind(collection)
    .bind(key)
    .bind(Value::Object(patch.clone()))
    .bind(by.id)
    .bind(by.kind.as_str())
    .bind(by.on_behalf_of)
    .fetch_one(&mut *conn)
    .await?;
    Ok(version)
}

/// Delete the drafts of `keys`; returns how many existed.
pub async fn delete_drafts(
    conn: &mut PgConnection,
    collection: &str,
    keys: &[Uuid],
) -> Result<u64> {
    if keys.is_empty() {
        return Ok(0);
    }
    Ok(
        sqlx::query("DELETE FROM ochna_item_drafts WHERE collection = $1 AND item_key = ANY($2)")
            .bind(collection)
            .bind(keys)
            .execute(&mut *conn)
            .await?
            .rows_affected(),
    )
}

/// Delete every draft of `collection` (the collection was dropped or turned
/// its workflow off); returns how many there were.
pub async fn delete_collection_drafts(conn: &mut PgConnection, collection: &str) -> Result<u64> {
    Ok(
        sqlx::query("DELETE FROM ochna_item_drafts WHERE collection = $1")
            .bind(collection)
            .execute(&mut *conn)
            .await?
            .rows_affected(),
    )
}

/// A field of `collection` was dropped: drop it from its drafts too.
pub async fn drop_field_in_drafts(
    conn: &mut PgConnection,
    collection: &str,
    field: &str,
) -> Result<u64> {
    Ok(sqlx::query(
        "UPDATE ochna_item_drafts SET patch = patch - $2::text \
         WHERE collection = $1 AND patch ? $2::text",
    )
    .bind(collection)
    .bind(field)
    .execute(&mut *conn)
    .await?
    .rows_affected())
}

/// A field of `collection` was renamed: rename it in its drafts too.
pub async fn rename_field_in_drafts(
    conn: &mut PgConnection,
    collection: &str,
    from: &str,
    to: &str,
) -> Result<u64> {
    Ok(sqlx::query(
        "UPDATE ochna_item_drafts \
         SET patch = (patch - $2::text) || jsonb_build_object($3::text, patch -> $2::text) \
         WHERE collection = $1 AND patch ? $2::text",
    )
    .bind(collection)
    .bind(from)
    .bind(to)
    .execute(&mut *conn)
    .await?
    .rows_affected())
}
