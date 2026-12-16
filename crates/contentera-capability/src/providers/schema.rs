//! `schema.*`: the data model as the caller may see it.

use contentera_schema::SchemaSnapshot;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    CapabilityName, CapabilityProvider, CapabilitySpec, Effect, InvokeCx, Outcome, ToolError, args,
    describe,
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
        Self::fixed()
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
            other => Err(ToolError::not_found(format!(
                "unknown capability '{other}'"
            ))),
        }
    }
}
