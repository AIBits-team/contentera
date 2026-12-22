//! `mesh.*`: the API layer (ADR-030). GraphQL persisted queries are read
//! through `GET /graphql/persisted-queries[/{name}]` and added or dropped by
//! proposing the change set operations `graphql.persisted_query.add` and
//! `.drop`. The REST, GraphQL and SOAP endpoint settings are `settings.*`.

use contentera_changeset::ChangeOp;
use contentera_schema::SchemaSnapshot;
use serde::Deserialize;
use serde_json::{Value, json};

use super::rest::{Audience, RestRead, RestReads};
use crate::{
    CallerView, CapabilityName, CapabilityProvider, CapabilitySpec, Effect, InvokeCx, Outcome,
    Requirement, RiskHint, ToolError, args,
};

pub const ADD: &str = "mesh.graphql.persisted_query.add";
pub const DROP: &str = "mesh.graphql.persisted_query.drop";

/// `mesh.graphql.persisted_query.list` and `.get`.
pub const READS: RestReads = RestReads {
    domain: "mesh",
    reads: &[
        RestRead {
            name: "mesh.graphql.persisted_query.list",
            title: "List GraphQL persisted queries",
            description: "Every stored GraphQL query with its name, sha256 hash, text and description. Clients run \
                          one with POST /graphql and extensions.persistedQuery.sha256Hash, or documentId set to \
                          its name.",
            route: "GET /graphql/persisted-queries",
            query: &[],
            audience: Audience::Admin,
        },
        RestRead {
            name: "mesh.graphql.persisted_query.get",
            title: "Get a GraphQL persisted query",
            description: "One stored GraphQL query by name or by sha256 hash.",
            route: "GET /graphql/persisted-queries/{name}",
            query: &[],
            audience: Audience::Admin,
        },
    ],
};

pub struct MeshProvider;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AddArgs {
    name: String,
    query: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DropArgs {
    name: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

fn name_prop() -> Value {
    json!({"type": "string", "pattern": "^[A-Za-z][A-Za-z0-9_-]{0,99}$",
           "description": "The query's name: a letter, then letters, digits, _ or -."})
}

#[async_trait::async_trait]
impl CapabilityProvider for MeshProvider {
    fn domain(&self) -> &'static str {
        "mesh"
    }

    fn capabilities(&self, _snap: &SchemaSnapshot) -> Vec<CapabilitySpec> {
        vec![
            CapabilitySpec::new(
                ADD,
                "Add a GraphQL persisted query",
                format!(
                    "Propose to store a GraphQL query under a name, the same as POST /graphql/persisted-queries. The \
                     query must parse; permissions and limits are checked every time a caller runs it. Clients then \
                     send only its sha256 hash or name, and with the setting graphql.persisted_queries_only callers \
                     who are not administrators may run stored queries only. {}",
                    args::CHANGE_SET_HELP
                ),
                Effect::Propose,
                json!({
                    "type": "object",
                    "properties": {
                        "name": name_prop(),
                        "query": {"type": "string", "maxLength": 65536, "description": "The GraphQL document."},
                        "description": {"type": "string", "maxLength": 1000},
                        "title": {"type": "string", "maxLength": 200},
                        "reason": {"type": "string", "maxLength": 4000}
                    },
                    "required": ["name", "query"],
                    "additionalProperties": false
                }),
            )
            .requires(Requirement::Admin)
            .tags(&["mesh", "graphql", "persisted", "write"])
            .rest(&["POST /graphql/persisted-queries"]),
            CapabilitySpec::new(
                DROP,
                "Drop a GraphQL persisted query",
                format!(
                    "Propose to delete a stored GraphQL query, the same as DELETE /graphql/persisted-queries/{{name}}. \
                     Destructive: clients that run it get persisted_query_not_found, so a person always approves; \
                     undo stores it again. {}",
                    args::CHANGE_SET_HELP
                ),
                Effect::Propose,
                json!({
                    "type": "object",
                    "properties": {
                        "name": name_prop(),
                        "title": {"type": "string", "maxLength": 200},
                        "reason": {"type": "string", "maxLength": 4000}
                    },
                    "required": ["name"],
                    "additionalProperties": false
                }),
            )
            .risk(RiskHint::Destructive)
            .requires(Requirement::Admin)
            .tags(&["mesh", "graphql", "persisted", "write"])
            .rest(&["DELETE /graphql/persisted-queries/{name}"]),
        ]
    }

    fn tailor(&self, spec: &CapabilitySpec, view: &CallerView<'_>) -> Option<CapabilitySpec> {
        view.who.is_effective_admin().then(|| spec.clone())
    }

    async fn invoke(
        &self,
        _cx: &InvokeCx<'_>,
        name: &CapabilityName,
        a: Value,
    ) -> Result<Outcome, ToolError> {
        match name.as_str() {
            ADD => {
                let a: AddArgs = args::parse(ADD, a)?;
                Ok(Outcome::Propose {
                    title: a
                        .title
                        .unwrap_or_else(|| format!("Add the GraphQL persisted query {}", a.name)),
                    reason: a.reason.unwrap_or_default(),
                    ops: vec![ChangeOp::Ext {
                        domain: "graphql".into(),
                        op: "persisted_query.add".into(),
                        payload: json!({"name": a.name, "query": a.query, "description": a.description}),
                    }],
                })
            }
            DROP => {
                let a: DropArgs = args::parse(DROP, a)?;
                Ok(Outcome::Propose {
                    title: a
                        .title
                        .unwrap_or_else(|| format!("Drop the GraphQL persisted query {}", a.name)),
                    reason: a.reason.unwrap_or_default(),
                    ops: vec![ChangeOp::Ext {
                        domain: "graphql".into(),
                        op: "persisted_query.drop".into(),
                        payload: json!({"name": a.name}),
                    }],
                })
            }
            _ => Err(ToolError::not_found(format!("unknown capability '{name}'"))),
        }
    }
}
