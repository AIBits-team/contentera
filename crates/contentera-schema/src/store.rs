//! Registry persistence: loading snapshots and writing registry rows.
//!
//! All statements here are fixed strings with bound parameters (no DDL, no
//! string building). DDL lives in [`crate::ddl`] and is executed by
//! [`crate::service`].

use std::collections::HashMap;

use contentera_core::{Error, Result, Value};
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::{
    field::{FieldDef, FieldStorage, FieldType},
    index::{IndexDef, IndexKey},
    model::{CollectionDef, CollectionMode, FlexSettings, SchemaSnapshot, WorkflowMode},
    relation::{OnDelete, RelationDef, RelationKind},
};

/// What `ochna_relations.config` holds (the columns hold the rest).
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct RelationConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    on_delete: Option<OnDelete>,
    #[serde(default)]
    required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inverse: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    junction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_hint: Option<String>,
}

fn relation_from_row(row: &sqlx::postgres::PgRow) -> Result<RelationDef> {
    let kind: String = row.try_get("kind")?;
    let config: serde_json::Value = row.try_get("config")?;
    let c: RelationConfig = serde_json::from_value(config)?;
    Ok(RelationDef {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        kind: RelationKind::parse(&kind)?,
        target: row.try_get("target")?,
        on_delete: c.on_delete,
        required: c.required,
        inverse: c.inverse,
        junction: c.junction,
        description: c.description,
        agent_hint: c.agent_hint,
    })
}

fn field_from_row(row: &sqlx::postgres::PgRow) -> Result<FieldDef> {
    let ty: String = row.try_get("field_type")?;
    let default: Option<serde_json::Value> = row.try_get("default_value")?;
    Ok(FieldDef {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        field_type: FieldType::parse(&ty)?,
        nullable: row.try_get("nullable")?,
        unique: row.try_get("is_unique")?,
        default: default.map(Value::from),
        description: row.try_get("description")?,
        agent_hint: row.try_get("agent_hint")?,
        storage: FieldStorage::parse(&row.try_get::<String, _>("storage")?)?,
        indexed: row.try_get("is_indexed")?,
    })
}

fn index_from_row(row: &sqlx::postgres::PgRow) -> Result<IndexDef> {
    let fields: serde_json::Value = row.try_get("fields")?;
    Ok(IndexDef {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        fields: serde_json::from_value::<Vec<IndexKey>>(fields)?,
        unique: row.try_get("is_unique")?,
    })
}

fn collection_from_row(r: &sqlx::postgres::PgRow) -> Result<CollectionDef> {
    let mode: String = r.try_get("mode")?;
    let max: i32 = r.try_get("max_attributes")?;
    let workflow: String = r.try_get("workflow")?;
    Ok(CollectionDef {
        id: r.try_get("id")?,
        name: r.try_get("name")?,
        custom_display_name: r.try_get("display_name")?,
        show_in_menu: r.try_get("show_in_menu")?,
        description: r.try_get("description")?,
        agent_hint: r.try_get("agent_hint")?,
        mode: CollectionMode::parse(&mode)?,
        flex: FlexSettings {
            infer_attributes: r.try_get("infer_attributes")?,
            max_attributes: u32::try_from(max)
                .map_err(|_| Error::Internal("registry holds a negative max_attributes".into()))?,
        },
        workflow: WorkflowMode::parse(&workflow)?,
        fields: Vec::new(),
        relations: Vec::new(),
        indexes: Vec::new(),
    })
}

/// Cheap poll of the global version counter.
pub async fn current_version(pool: &PgPool) -> Result<i64> {
    let v: i64 = sqlx::query_scalar("SELECT version FROM ochna_schema_counter")
        .fetch_one(pool)
        .await?;
    Ok(v)
}

/// Build a snapshot of the whole registry. Runs in a single REPEATABLE READ
/// transaction so the version, collections and fields are one consistent view
/// even if a schema change commits halfway through.
pub async fn load_snapshot(pool: &PgPool) -> Result<SchemaSnapshot> {
    load_snapshot_on(&mut *pool.acquire().await?).await
}

/// [`load_snapshot`] on a connection that has no open transaction.
pub async fn load_snapshot_on(conn: &mut PgConnection) -> Result<SchemaSnapshot> {
    let mut tx = sqlx::Connection::begin(conn).await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let snapshot = load_snapshot_in(&mut tx).await?;
    tx.commit().await?;
    Ok(snapshot)
}

/// Build a snapshot of the whole registry through an open connection or
/// transaction. Inside a transaction that has applied schema changes (see
/// [`crate::SchemaService::apply_in`]) the snapshot includes those uncommitted
/// changes, which is what lets later item writes of the same transaction be
/// compiled against them.
pub async fn load_snapshot_in(conn: &mut PgConnection) -> Result<SchemaSnapshot> {
    let version: i64 = sqlx::query_scalar("SELECT version FROM ochna_schema_counter")
        .fetch_one(&mut *conn)
        .await?;

    let coll_rows = sqlx::query(
        "SELECT id, name, display_name, show_in_menu, description, agent_hint, mode, \
                infer_attributes, max_attributes, workflow \
         FROM ochna_collections ORDER BY name",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut collections: Vec<CollectionDef> = Vec::with_capacity(coll_rows.len());
    let mut index: HashMap<Uuid, usize> = HashMap::new();
    for r in &coll_rows {
        let def = collection_from_row(r)?;
        index.insert(def.id, collections.len());
        collections.push(def);
    }

    let field_rows = sqlx::query(
        "SELECT collection_id, id, name, field_type, nullable, is_unique, default_value, \
                description, agent_hint, storage, is_indexed \
         FROM ochna_fields ORDER BY collection_id, position",
    )
    .fetch_all(&mut *conn)
    .await?;
    for r in &field_rows {
        let cid: Uuid = r.try_get("collection_id")?;
        if let Some(&i) = index.get(&cid) {
            collections[i].fields.push(field_from_row(r)?);
        }
    }
    let relation_rows = sqlx::query(
        "SELECT r.source_collection_id, r.id, r.name, r.kind, r.config, t.name AS target \
         FROM ochna_relations r JOIN ochna_collections t ON t.id = r.target_collection_id \
         ORDER BY r.source_collection_id, r.position, r.name",
    )
    .fetch_all(&mut *conn)
    .await?;
    for r in &relation_rows {
        let cid: Uuid = r.try_get("source_collection_id")?;
        if let Some(&i) = index.get(&cid) {
            collections[i].relations.push(relation_from_row(r)?);
        }
    }
    let index_rows = sqlx::query(
        "SELECT collection_id, id, name, fields, is_unique FROM ochna_indexes \
         ORDER BY collection_id, position",
    )
    .fetch_all(&mut *conn)
    .await?;
    for r in &index_rows {
        let cid: Uuid = r.try_get("collection_id")?;
        if let Some(&i) = index.get(&cid) {
            collections[i].indexes.push(index_from_row(r)?);
        }
    }
    Ok(SchemaSnapshot::new(version, collections))
}

/// Load one collection by name through an open transaction/connection.
pub async fn load_collection(conn: &mut PgConnection, name: &str) -> Result<Option<CollectionDef>> {
    let Some(row) = sqlx::query(
        "SELECT id, name, display_name, show_in_menu, description, agent_hint, mode, \
                infer_attributes, max_attributes, workflow \
         FROM ochna_collections WHERE name = $1",
    )
    .bind(name)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let mut def = collection_from_row(&row)?;
    let id = def.id;
    let rows = sqlx::query(
        "SELECT id, name, field_type, nullable, is_unique, default_value, description, agent_hint, \
                storage, is_indexed \
         FROM ochna_fields WHERE collection_id = $1 ORDER BY position",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    def.fields = rows
        .iter()
        .map(field_from_row)
        .collect::<Result<Vec<_>>>()?;
    let rows = sqlx::query(
        "SELECT r.source_collection_id, r.id, r.name, r.kind, r.config, t.name AS target \
         FROM ochna_relations r JOIN ochna_collections t ON t.id = r.target_collection_id \
         WHERE r.source_collection_id = $1 ORDER BY r.position, r.name",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    def.relations = rows
        .iter()
        .map(relation_from_row)
        .collect::<Result<Vec<_>>>()?;
    let rows = sqlx::query(
        "SELECT id, name, fields, is_unique FROM ochna_indexes WHERE collection_id = $1 \
         ORDER BY position",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    def.indexes = rows
        .iter()
        .map(index_from_row)
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(def))
}

/// Bump the single global version counter and return the new version.
/// Callers hold the DDL advisory lock, so this is strictly monotonic.
pub async fn bump_version(conn: &mut PgConnection) -> Result<i64> {
    let v: i64 = sqlx::query_scalar(
        "UPDATE ochna_schema_counter SET version = version + 1 RETURNING version",
    )
    .fetch_one(conn)
    .await?;
    Ok(v)
}

pub async fn insert_version(
    conn: &mut PgConnection,
    version: i64,
    diff: &serde_json::Value,
    node_id: &str,
) -> Result<()> {
    sqlx::query("INSERT INTO ochna_schema_versions (version, diff, node_id) VALUES ($1, $2, $3)")
        .bind(version)
        .bind(diff)
        .bind(node_id)
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn insert_collection(
    conn: &mut PgConnection,
    def: &CollectionDef,
    version: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO ochna_collections \
           (id, name, table_name, created_version, updated_version, mode, infer_attributes, \
            max_attributes, description, agent_hint, workflow, display_name, show_in_menu) \
         VALUES ($1, $2, $3, $4, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(def.id)
    .bind(&def.name)
    .bind(def.table_name())
    .bind(version)
    .bind(def.mode.as_str())
    .bind(def.flex.infer_attributes)
    .bind(i32::try_from(def.flex.max_attributes).unwrap_or(i32::MAX))
    .bind(&def.description)
    .bind(&def.agent_hint)
    .bind(def.workflow.as_str())
    .bind(&def.custom_display_name)
    .bind(def.show_in_menu)
    .execute(conn)
    .await?;
    Ok(())
}

/// Record that a collection changed in `version` and store its annotations.
pub async fn touch_collection(
    conn: &mut PgConnection,
    def: &CollectionDef,
    version: i64,
) -> Result<()> {
    sqlx::query(
        "UPDATE ochna_collections SET updated_version = $2, description = $3, agent_hint = $4, \
                workflow = $5, mode = $6, display_name = $7, show_in_menu = $8 \
         WHERE id = $1",
    )
    .bind(def.id)
    .bind(version)
    .bind(&def.description)
    .bind(&def.agent_hint)
    .bind(def.workflow.as_str())
    .bind(def.mode.as_str())
    .bind(&def.custom_display_name)
    .bind(def.show_in_menu)
    .execute(conn)
    .await?;
    Ok(())
}

/// Store the flex settings of a collection.
pub async fn update_flex_settings(conn: &mut PgConnection, def: &CollectionDef) -> Result<()> {
    sqlx::query(
        "UPDATE ochna_collections SET infer_attributes = $2, max_attributes = $3 WHERE id = $1",
    )
    .bind(def.id)
    .bind(def.flex.infer_attributes)
    .bind(i32::try_from(def.flex.max_attributes).unwrap_or(i32::MAX))
    .bind(&def.description)
    .bind(&def.agent_hint)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn delete_collection(conn: &mut PgConnection, id: Uuid) -> Result<()> {
    // ochna_fields rows go with it (ON DELETE CASCADE).
    sqlx::query("DELETE FROM ochna_collections WHERE id = $1")
        .bind(id)
        .execute(conn)
        .await?;
    Ok(())
}

/// Make the registry's fields for a collection equal `fields`: delete rows
/// that are gone first (frees names for re-use), then upsert the rest.
pub async fn sync_fields(
    conn: &mut PgConnection,
    collection_id: Uuid,
    fields: &[FieldDef],
) -> Result<()> {
    let keep: Vec<Uuid> = fields.iter().map(|f| f.id).collect();
    sqlx::query("DELETE FROM ochna_fields WHERE collection_id = $1 AND NOT (id = ANY($2))")
        .bind(collection_id)
        .bind(&keep)
        .execute(&mut *conn)
        .await?;
    for (pos, f) in fields.iter().enumerate() {
        let default: Option<serde_json::Value> = f
            .default
            .clone()
            .filter(|d| !d.is_null())
            .map(serde_json::Value::from);
        let pos = i32::try_from(pos).map_err(|_| Error::Internal("too many fields".into()))?;
        sqlx::query(
            "INSERT INTO ochna_fields \
               (id, collection_id, name, position, field_type, nullable, is_unique, default_value, \
                description, agent_hint, storage, is_indexed) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT (id) DO UPDATE SET \
               name = EXCLUDED.name, position = EXCLUDED.position, field_type = EXCLUDED.field_type, \
               nullable = EXCLUDED.nullable, is_unique = EXCLUDED.is_unique, \
               default_value = EXCLUDED.default_value, description = EXCLUDED.description, \
               agent_hint = EXCLUDED.agent_hint, storage = EXCLUDED.storage, \
               is_indexed = EXCLUDED.is_indexed",
        )
        .bind(f.id)
        .bind(collection_id)
        .bind(&f.name)
        .bind(pos)
        .bind(f.field_type.as_str())
        .bind(f.nullable)
        .bind(f.unique)
        .bind(default)
        .bind(&f.description)
        .bind(&f.agent_hint)
        .bind(f.storage.as_str())
        .bind(f.indexed)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Make the registry's declared indexes of a collection equal `indexes`,
/// like [`sync_fields`].
pub async fn sync_indexes(
    conn: &mut PgConnection,
    collection_id: Uuid,
    indexes: &[IndexDef],
) -> Result<()> {
    let keep: Vec<Uuid> = indexes.iter().map(|i| i.id).collect();
    sqlx::query("DELETE FROM ochna_indexes WHERE collection_id = $1 AND NOT (id = ANY($2))")
        .bind(collection_id)
        .bind(&keep)
        .execute(&mut *conn)
        .await?;
    for (pos, i) in indexes.iter().enumerate() {
        let pos = i32::try_from(pos).map_err(|_| Error::Internal("too many indexes".into()))?;
        sqlx::query(
            "INSERT INTO ochna_indexes (id, collection_id, name, position, fields, is_unique) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, position = EXCLUDED.position, \
               fields = EXCLUDED.fields, is_unique = EXCLUDED.is_unique",
        )
        .bind(i.id)
        .bind(collection_id)
        .bind(&i.name)
        .bind(pos)
        .bind(serde_json::to_value(&i.fields)?)
        .bind(i.unique)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Make the registry's relations of a collection equal `relations`, like
/// [`sync_fields`]. Targets are looked up by name; they exist (the service
/// checked) or are the collection itself.
pub async fn sync_relations(
    conn: &mut PgConnection,
    collection_id: Uuid,
    relations: &[RelationDef],
) -> Result<()> {
    let keep: Vec<Uuid> = relations.iter().map(|r| r.id).collect();
    sqlx::query(
        "DELETE FROM ochna_relations WHERE source_collection_id = $1 AND NOT (id = ANY($2))",
    )
    .bind(collection_id)
    .bind(&keep)
    .execute(&mut *conn)
    .await?;
    for (pos, r) in relations.iter().enumerate() {
        let pos = i32::try_from(pos).map_err(|_| Error::Internal("too many relations".into()))?;
        let config = serde_json::to_value(RelationConfig {
            on_delete: r.on_delete,
            required: r.required,
            inverse: r.inverse.clone(),
            junction: r.junction.clone(),
            description: r.description.clone(),
            agent_hint: r.agent_hint.clone(),
        })?;
        let done = sqlx::query(
            "INSERT INTO ochna_relations \
               (id, name, source_collection_id, target_collection_id, kind, config, position) \
             SELECT $1, $2, $3, t.id, $5, $6, $7 FROM ochna_collections t WHERE t.name = $4 \
             ON CONFLICT (id) DO UPDATE SET \
               name = EXCLUDED.name, target_collection_id = EXCLUDED.target_collection_id, \
               kind = EXCLUDED.kind, config = EXCLUDED.config, position = EXCLUDED.position",
        )
        .bind(r.id)
        .bind(&r.name)
        .bind(collection_id)
        .bind(&r.target)
        .bind(r.kind.as_str())
        .bind(config)
        .bind(pos)
        .execute(&mut *conn)
        .await?;
        if done.rows_affected() != 1 {
            return Err(Error::validation(format!(
                "relation '{}': target collection '{}' does not exist",
                r.name, r.target
            )));
        }
    }
    Ok(())
}

pub async fn insert_journal(
    conn: &mut PgConnection,
    version: i64,
    seq: i32,
    operation: &str,
    class: &str,
    sql_text: &str,
    node_id: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO ochna_migrations (version, seq, operation, class, sql_text, node_id) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(version)
    .bind(seq)
    .bind(operation)
    .bind(class)
    .bind(sql_text)
    .bind(node_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Version counter read through an open transaction (sees our own bump).
pub async fn current_version_conn(conn: &mut PgConnection) -> Result<i64> {
    let v: i64 = sqlx::query_scalar("SELECT version FROM ochna_schema_counter")
        .fetch_one(conn)
        .await?;
    Ok(v)
}
