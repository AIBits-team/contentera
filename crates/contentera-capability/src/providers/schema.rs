//! `schema.*`: the data model as the caller may see it.

use contentera_changeset::ChangeOp;
use contentera_schema::{FieldType, SchemaSnapshot};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    CallerView, CapabilityName, CapabilityProvider, CapabilitySpec, Effect, InvokeCx, Outcome,
    RiskHint, ToolError, args, describe,
};

pub const DESCRIBE: &str = "schema.describe";
pub const COLLECTION_DESCRIBE: &str = "schema.collection.describe";

pub struct SchemaProvider;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CollectionArgs {
    collection: String,
}

/// The schema writes: (capability, change set action, title, risk, REST route).
const WRITES: [(&str, &str, &str, RiskHint, &str); 11] = [
    (
        "schema.collection.create",
        "create_collection",
        "Create a collection",
        RiskHint::Instant,
        "POST /schema/collections",
    ),
    (
        "schema.collection.update",
        "update_collection",
        "Change a collection",
        RiskHint::Instant,
        "PATCH /schema/collections/{name}",
    ),
    (
        "schema.collection.drop",
        "drop_collection",
        "Drop a collection",
        RiskHint::Destructive,
        "DELETE /schema/collections/{name}",
    ),
    (
        "schema.field.add",
        "add_field",
        "Add a field",
        RiskHint::Instant,
        "POST /schema/collections/{name}/fields",
    ),
    (
        "schema.field.update",
        "update_field",
        "Change a field",
        RiskHint::Rewrite,
        "PATCH /schema/collections/{name}/fields/{field}",
    ),
    (
        "schema.field.drop",
        "drop_field",
        "Drop a field",
        RiskHint::Destructive,
        "DELETE /schema/collections/{name}/fields/{field}",
    ),
    (
        "schema.relation.add",
        "add_relation",
        "Add a relation",
        RiskHint::Instant,
        "POST /schema/collections/{name}/relations",
    ),
    (
        "schema.relation.update",
        "update_relation",
        "Change a relation",
        RiskHint::Rewrite,
        "PATCH /schema/collections/{name}/relations/{relation}",
    ),
    (
        "schema.relation.drop",
        "drop_relation",
        "Drop a relation",
        RiskHint::Destructive,
        "DELETE /schema/collections/{name}/relations/{relation}",
    ),
    (
        "schema.index.add",
        "add_index",
        "Add an index",
        RiskHint::Rewrite,
        "POST /schema/collections/{name}/indexes",
    ),
    (
        "schema.index.drop",
        "drop_index",
        "Drop an index",
        RiskHint::Instant,
        "DELETE /schema/collections/{name}/indexes/{index}",
    ),
];

fn field_def_schema() -> Value {
    let types: Vec<&str> = FieldType::ALL.iter().map(|t| t.as_str()).collect();
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string", "description": "Lower case, letters, digits and _."},
            "type": {"type": "string", "enum": types},
            "nullable": {"type": "boolean", "default": true},
            "unique": {"type": "boolean", "default": false},
            "default": {"description": "Default value for new items."},
            "description": {"type": "string"},
            "agent_hint": {"type": "string", "description": "Guidance for AI agents about this field."},
            "indexed": {"type": "boolean", "default": false,
                        "description": "Keep an index on the field (filters and an ascending sort on it)."}
        },
        "required": ["name", "type"],
        "additionalProperties": false
    })
}

/// A declared index as `POST .../indexes` takes it (ADR-027).
fn index_def_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string", "description": "Lower case, letters, digits and _."},
            "fields": {"type": "array", "minItems": 1, "maxItems": 8, "items": {"type": "string"},
                       "description": "The fields in order, like a list sort: \"-score\" is descending. Use the \
                       order of the sort the index should serve: lists sort by these fields, then by id."},
            "unique": {"type": "boolean", "default": false,
                       "description": "No two items may have the same values in these fields."}
        },
        "required": ["name", "fields"],
        "additionalProperties": false
    })
}

/// A typed relation as `POST .../relations` takes it (ADR-019).
fn relation_def_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string", "description": "Lower case, letters, digits and _. A many_to_one is written \
                     through its key field <name>_id, a many_to_many as the list of linked ids under <name>."},
            "kind": {"type": "string", "enum": ["many_to_one", "many_to_many"]},
            "target": {"type": "string", "description": "The related collection (typed; may be this one)."},
            "on_delete": {"type": "string", "enum": ["restrict", "cascade", "set_null"],
                          "description": "When a target item is deleted. Default restrict (many_to_one), cascade \
                          (many_to_many); set_null only for an optional many_to_one."},
            "required": {"type": "boolean", "default": false, "description": "many_to_one only: the key may not be null."},
            "inverse": {"type": "string", "description": "Name of the read-only inverse on the target (optional)."},
            "description": {"type": "string"},
            "agent_hint": {"type": "string", "description": "Guidance for AI agents about this relation."}
        },
        "required": ["name", "kind", "target"],
        "additionalProperties": false
    })
}

fn write_schema(action: &str) -> Value {
    let collection = json!({"type": "string", "description": "The collection."});
    let mut props = match action {
        "create_collection" => json!({
            "name": {"type": "string", "description": "Name of the new collection (lower case)."},
            "fields": {"type": "array", "items": field_def_schema(), "maxItems": 200},
            "display_name": {"type": "string", "maxLength": 100,
                             "description": "The name people see. Generated from the name when absent."},
            "show_in_menu": {"type": "boolean", "default": true,
                             "description": "false leaves the collection out of the admin's Content menu."},
            "description": {"type": "string", "description": "What the collection holds."},
            "agent_hint": {"type": "string", "description": "Guidance for AI agents."},
            "workflow": {"type": "string", "enum": ["none", "draft_publish"], "default": "none",
                         "description": "draft_publish gives the collection a content workflow."},
            "relations": {"type": "array", "items": relation_def_schema(), "maxItems": 64,
                          "description": "Typed relations to other typed collections (ADR-019)."},
            "indexes": {"type": "array", "items": index_def_schema(), "maxItems": 32,
                        "description": "Indexes that keep filtered and sorted lists fast on large collections."}
        }),
        "update_collection" => json!({
            "collection": collection,
            "patch": {"type": "object", "additionalProperties": false, "properties": {
                "display_name": {"type": ["string", "null"], "maxLength": 100},
                "show_in_menu": {"type": "boolean"},
                "description": {"type": ["string", "null"]},
                "agent_hint": {"type": ["string", "null"]},
                "workflow": {"type": "string", "enum": ["none", "draft_publish"]}
            }}
        }),
        "add_field" => json!({"collection": collection, "field": field_def_schema()}),
        "update_field" => json!({
            "collection": collection,
            "field": {"type": "string", "description": "The field to change."},
            "patch": {"type": "object", "additionalProperties": false, "properties": {
                "name": {"type": "string"},
                "type": field_def_schema()["properties"]["type"].clone(),
                "nullable": {"type": "boolean"},
                "unique": {"type": "boolean"},
                "default": {},
                "description": {"type": ["string", "null"]},
                "agent_hint": {"type": ["string", "null"]},
                "indexed": {"type": "boolean"}
            }}
        }),
        "drop_field" => json!({"collection": collection, "field": {"type": "string"}}),
        "add_relation" => json!({"collection": collection, "relation": relation_def_schema()}),
        "update_relation" => json!({
            "collection": collection,
            "relation": {"type": "string", "description": "The relation to change."},
            "patch": {"type": "object", "additionalProperties": false, "properties": {
                "on_delete": relation_def_schema()["properties"]["on_delete"].clone(),
                "required": {"type": "boolean"},
                "inverse": {"type": ["string", "null"]},
                "description": {"type": ["string", "null"]},
                "agent_hint": {"type": ["string", "null"]}
            }}
        }),
        "drop_relation" => json!({"collection": collection, "relation": {"type": "string"}}),
        "add_index" => json!({"collection": collection, "index": index_def_schema()}),
        "drop_index" => {
            json!({"collection": collection, "index": {"type": "string", "description": "The index name."}})
        }
        _ => json!({"collection": collection}),
    };
    let required: Vec<&str> = match action {
        "create_collection" => vec!["name"],
        "update_collection" | "update_field" => vec!["collection", "patch"],
        "add_field" | "drop_field" => vec!["collection", "field"],
        "update_relation" => vec!["collection", "relation", "patch"],
        "add_relation" | "drop_relation" => vec!["collection", "relation"],
        "add_index" | "drop_index" => vec!["collection", "index"],
        _ => vec!["collection"],
    };
    props["title"] = json!({"type": "string", "maxLength": 200, "description": "Title of the change set (optional)."});
    props["reason"] = json!({"type": "string", "maxLength": 4000, "description": "Why; shown to the approver (optional)."});
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

impl SchemaProvider {
    /// The capabilities that do not depend on the schema.
    pub fn fixed() -> Vec<CapabilitySpec> {
        vec![
            CapabilitySpec::new(
                DESCRIBE,
                "Describe schema",
                "List the content collections you can read in this Contentera, with their fields, field types, \
                 descriptions and agent hints. Call this first to learn the data model. Collections and fields \
                 you are not allowed to read are not listed.",
                Effect::Read,
                json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
            )
            .tags(&["schema", "model", "collections"])
            .rest(&["GET /schema"]),
            CapabilitySpec::new(
                COLLECTION_DESCRIBE,
                "Describe collection",
                "Describe one collection in detail: every readable field with its type, nullability, uniqueness, \
                 default, description, agent hint and the filter operators it supports, plus the system fields \
                 (id, created_at, updated_at). Use it before building a filter for search_items or count_items.",
                Effect::Read,
                json!({
                    "type": "object",
                    "properties": { "collection": super::collection_prop() },
                    "required": ["collection"],
                    "additionalProperties": false
                }),
            )
            .tags(&["schema", "model", "fields"]),
        ]
    }

    /// The schema writes, as change sets.
    pub fn writes() -> Vec<CapabilitySpec> {
        WRITES
            .iter()
            .map(|(name, action, title, risk, route)| {
                CapabilitySpec::new(
                    name,
                    title,
                    format!(
                        "{title} (change set operation schema/{action}, the same body as {route}). {}",
                        args::CHANGE_SET_HELP
                    ),
                    Effect::Propose,
                    write_schema(action),
                )
                .risk(*risk)
                .tags(&["schema", "model", "write"])
                .rest(std::slice::from_ref(route))
            })
            .collect()
    }
}

/// Turn the arguments of a schema write into its change set operation.
fn schema_op(action: &str, a: Value) -> Result<(ChangeOp, Option<String>, String), ToolError> {
    let Value::Object(mut m) = a else {
        return Err(ToolError::invalid_arguments("arguments must be an object"));
    };
    let title = m
        .remove("title")
        .and_then(|v| v.as_str().map(str::to_string));
    let reason = m
        .remove("reason")
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    m.insert("kind".into(), json!("schema"));
    m.insert("action".into(), json!(action));
    let op: ChangeOp = serde_json::from_value(Value::Object(m))
        .map_err(|e| ToolError::invalid_arguments(format!("not a valid {action}: {e}")))?;
    Ok((op, title, reason))
}

/// `schema.describe` for one caller.
pub async fn describe_schema(cx: &InvokeCx<'_>) -> Value {
    let mut collections = Vec::new();
    for c in cx.snapshot.collections.values() {
        if let Ok(readable) = cx.reads.readable_fields(cx.who, &c.name).await {
            collections.push(describe::collection_summary(c, &readable));
        }
    }
    json!({
        "schema_version": cx.snapshot.version,
        "collections": collections,
        "system_fields": ["id", "created_at", "updated_at"],
        "notes": "Only collections and fields you may read are listed. Use describe_collection for types, \
                  nullability and filter operators.",
    })
}

/// `schema.collection.describe` for one caller.
pub async fn describe_collection(cx: &InvokeCx<'_>, name: &str) -> Result<Value, ToolError> {
    // Permission first, like a REST read: an unknown collection and a
    // forbidden one look the same to a caller without access.
    let readable = cx.reads.readable_fields(cx.who, name).await?;
    let c = cx.snapshot.collection(name).ok_or_else(|| {
        ToolError::new(
            404,
            "unknown_collection",
            format!("collection '{name}' does not exist"),
        )
    })?;
    let mut v = describe::collection_detail(c, &readable);
    v["schema_version"] = json!(cx.snapshot.version);
    Ok(v)
}

#[async_trait::async_trait]
impl CapabilityProvider for SchemaProvider {
    fn domain(&self) -> &'static str {
        "schema"
    }

    fn capabilities(&self, _snap: &SchemaSnapshot) -> Vec<CapabilitySpec> {
        let mut out = Self::fixed();
        out.extend(Self::writes());
        out
    }

    /// Schema writes are shown to administrators, and to agents, which may
    /// propose them for a person to approve (ADR-012); the change set service
    /// decides either way.
    fn tailor(&self, spec: &CapabilitySpec, view: &CallerView<'_>) -> Option<CapabilitySpec> {
        if spec.effect == Effect::Propose && !view.who.is_effective_admin() && !view.who.is_agent()
        {
            return None;
        }
        Some(spec.clone())
    }

    async fn invoke(
        &self,
        cx: &InvokeCx<'_>,
        name: &CapabilityName,
        a: Value,
    ) -> Result<Outcome, ToolError> {
        match name.as_str() {
            DESCRIBE => {
                let _: NoArgs = args::parse(DESCRIBE, a)?;
                Ok(Outcome::Data(describe_schema(cx).await))
            }
            COLLECTION_DESCRIBE => {
                let a: CollectionArgs = args::parse(COLLECTION_DESCRIBE, a)?;
                Ok(Outcome::Data(describe_collection(cx, &a.collection).await?))
            }
            other => match WRITES.iter().find(|w| w.0 == other) {
                Some((_, action, title, _, _)) => {
                    let (op, t, reason) = schema_op(action, a)?;
                    Ok(Outcome::Propose {
                        title: t.unwrap_or_else(|| title.to_string()),
                        reason,
                        ops: vec![op],
                    })
                }
                None => Err(ToolError::not_found(format!(
                    "unknown capability '{other}'"
                ))),
            },
        }
    }
}
