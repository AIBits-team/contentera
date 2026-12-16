//! `change_sets.*`: proposing changes and following them up.

use contentera_changeset::ChangeOp;
use contentera_schema::SchemaSnapshot;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    CapabilityName, CapabilityProvider, CapabilitySpec, Effect, InvokeCx, Outcome, ToolError,
    args::{self, CHANGE_SET_HELP},
};

pub const CREATE: &str = "change_sets.create";
pub const GET: &str = "change_sets.get";
pub const LIST: &str = "change_sets.list";

pub struct ChangeSetsProvider;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeArgs {
    title: String,
    #[serde(default)]
    reason: String,
    ops: Vec<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeSetArgs {
    id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    limit: Option<u32>,
}

/// Parse change set operations from their JSON form.
pub fn parse_ops(ops: Vec<Value>) -> Result<Vec<ChangeOp>, ToolError> {
    if ops.is_empty() {
        return Err(ToolError::invalid_arguments(
            "ops must contain at least one operation",
        ));
    }
    ops.into_iter()
        .enumerate()
        .map(|(i, v)| {
            serde_json::from_value::<ChangeOp>(v).map_err(|e| {
                ToolError::invalid_arguments(format!("ops[{i}] is not a valid operation: {e}"))
                    .with_details(json!({ "op": i }))
            })
        })
        .collect()
}

impl ChangeSetsProvider {
    pub fn fixed() -> Vec<CapabilitySpec> {
        vec![
            CapabilitySpec::new(
                CREATE,
                "Propose changes",
                format!(
                    "Propose changes to the content or the schema of this Contentera as one change set. {CHANGE_SET_HELP} \
                     Operations (JSON objects with a kind): \
                     {{\"kind\": \"schema\", \"action\": \"create_collection\", \"name\": \"product\", \"fields\": [{{\"name\": \"title\", \"type\": \"string\", \"nullable\": false}}], \"description\": \"...\", \"agent_hint\": \"...\"}}; \
                     {{\"kind\": \"schema\", \"action\": \"add_field\", \"collection\": \"product\", \"field\": {{\"name\": \"price\", \"type\": \"decimal\"}}}}; \
                     {{\"kind\": \"schema\", \"action\": \"update_field\", \"collection\": \"product\", \"field\": \"title\", \"patch\": {{\"description\": \"...\", \"nullable\": true}}}}; \
                     {{\"kind\": \"schema\", \"action\": \"update_collection\", \"collection\": \"product\", \"patch\": {{\"description\": \"...\", \"agent_hint\": \"...\"}}}}; \
                     {{\"kind\": \"schema\", \"action\": \"drop_field\", \"collection\": \"product\", \"field\": \"price\"}}; \
                     {{\"kind\": \"schema\", \"action\": \"drop_collection\", \"collection\": \"product\"}}; \
                     {{\"kind\": \"item_create\", \"collection\": \"product\", \"data\": {{\"title\": \"Mug\"}}, \"draft\": true}}; \
                     {{\"kind\": \"item_update\", \"collection\": \"product\", \"key\": \"<item id>\", \"data\": {{\"title\": \"Big mug\"}}}}; \
                     {{\"kind\": \"item_delete\", \"collection\": \"product\", \"key\": \"<item id>\"}}. \
                     Field types: string, text, integer, bigint, boolean, decimal, timestamp, uuid, json. \
                     Operations run in order in one transaction, so later ones may use what earlier ones create. \
                     Returns the change set id, status, risk, decision, whether it was applied, and a plan preview \
                     per operation. When the decision is needs_approval, tell the user a person must approve change \
                     set <id> in Contentera, and check back with get_change_set."
                ),
                Effect::Propose,
                json!({
                    "type": "object",
                    "properties": {
                        "title": {
                            "type": "string",
                            "maxLength": 200,
                            "description": "Short title a person reviewing the change will read, e.g. \"Add a products collection\"."
                        },
                        "reason": {
                            "type": "string",
                            "maxLength": 4000,
                            "description": "Why the change is needed (who asked, what for). Shown to the approver."
                        },
                        "ops": {
                            "type": "array",
                            "minItems": 1,
                            "maxItems": 200,
                            "items": { "type": "object", "additionalProperties": true },
                            "description": "The operations, in order (see the tool description for their shapes)."
                        }
                    },
                    "required": ["title", "ops"],
                    "additionalProperties": false
                }),
            )
            .tags(&["change_sets", "write", "propose"])
            .rest(&["POST /change-sets"]),
            CapabilitySpec::new(
                GET,
                "Get change set",
                "Get one of your change sets by id: status (proposed = waiting for a person, applied, rejected, \
                 failed, undone), risk, the last decision with its reasons, and the plan per operation. Use it to \
                 check whether a person approved a change you proposed.",
                Effect::Read,
                json!({
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "format": "uuid", "description": "The change set id from propose_changes." }
                    },
                    "required": ["id"],
                    "additionalProperties": false
                }),
            )
            .tags(&["change_sets", "approval"])
            .rest(&["GET /change-sets/{id}"]),
            CapabilitySpec::new(
                LIST,
                "List change sets",
                "List the change sets you proposed, newest first, optionally only those with one status \
                 (proposed, applied, rejected, failed, undone). Returns id, title, status, risk, decision outcome \
                 and timestamps for each.",
                Effect::Read,
                json!({
                    "type": "object",
                    "properties": {
                        "status": {
                            "type": "string",
                            "enum": ["proposed", "applied", "rejected", "failed", "undone"],
                            "description": "Only change sets with this status."
                        },
                        "limit": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": 100,
                            "default": 20,
                            "description": "At most this many."
                        }
                    },
                    "additionalProperties": false
                }),
            )
            .tags(&["change_sets", "approval"])
            .rest(&["GET /change-sets"]),
        ]
    }
}

#[async_trait::async_trait]
impl CapabilityProvider for ChangeSetsProvider {
    fn domain(&self) -> &'static str {
        "change_sets"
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
            CREATE => {
                let a: ProposeArgs = args::parse(CREATE, a)?;
                Ok(Outcome::Propose {
                    title: a.title,
                    reason: a.reason,
                    ops: parse_ops(a.ops)?,
                })
            }
            GET => {
                let a: ChangeSetArgs = args::parse(GET, a)?;
                let id = args::parse_id(&a.id)?;
                Ok(Outcome::Data(cx.reads.get_change_set(cx.who, id).await?))
            }
            LIST => {
                let a: ListArgs = args::parse(LIST, a)?;
                let limit = a.limit.unwrap_or(20);
                if !(1..=100).contains(&limit) {
                    return Err(ToolError::invalid_arguments(
                        "limit must be between 1 and 100",
                    ));
                }
                Ok(Outcome::Data(
                    cx.reads.list_change_sets(cx.who, a.status, limit).await?,
                ))
            }
            other => Err(ToolError::not_found(format!(
                "unknown capability '{other}'"
            ))),
        }
    }
}
