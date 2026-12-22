//! `settings.*`: the runtime settings of the API layer and auth (ADR-030).
//! Reads are answered by `GET /settings[/{key}]`; `settings.set` proposes
//! the change set operation `settings.set` (security class for `auth.*`,
//! which always waits for a person who is an administrator).

use contentera_changeset::ChangeOp;
use contentera_core::settings::{self, SettingClass};
use contentera_schema::SchemaSnapshot;
use serde::Deserialize;
use serde_json::{Value, json};

use super::rest::{Audience, RestRead, RestReads};
use crate::{
    CallerView, CapabilityName, CapabilityProvider, CapabilitySpec, Effect, InvokeCx, Outcome,
    Requirement, RiskHint, ToolError, args,
};

pub const SET: &str = "settings.set";

/// `settings.list` and `settings.get`.
pub const READS: RestReads = RestReads {
    domain: "settings",
    reads: &[
        RestRead {
            name: "settings.list",
            title: "List settings",
            description: "Every runtime setting of the REST, GraphQL and SOAP endpoints and of authentication, with \
                          its value in force, default, source (stored or default), type, class (instant or \
                          security) and description. Filter with group: rest, graphql, soap or auth.",
            route: "GET /settings",
            query: &[(
                "group",
                "string",
                "Only this group: rest, graphql, soap or auth.",
            )],
            audience: Audience::Admin,
        },
        RestRead {
            name: "settings.get",
            title: "Get a setting",
            description: "One runtime setting by key (for example rest.max_limit or graphql.persisted_queries_only).",
            route: "GET /settings/{key}",
            query: &[],
            audience: Audience::Admin,
        },
    ],
};

pub struct SettingsProvider;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SetArgs {
    key: String,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

fn keys_help() -> String {
    settings::ALL
        .iter()
        .map(|d| {
            let class = match d.class {
                SettingClass::Instant => "",
                SettingClass::Security => " [security: a person always approves]",
            };
            format!("{}{class}: {}", d.key, d.description)
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

#[async_trait::async_trait]
impl CapabilityProvider for SettingsProvider {
    fn domain(&self) -> &'static str {
        "settings"
    }

    fn capabilities(&self, _snap: &SchemaSnapshot) -> Vec<CapabilitySpec> {
        let keys: Vec<&str> = settings::ALL.iter().map(|d| d.key).collect();
        vec![
            CapabilitySpec::new(
                SET,
                "Change a setting",
                format!(
                    "Propose to set a runtime setting of the API layer or authentication (value null resets it to its \
                     default), the same as PUT or DELETE /settings/{{key}}. The settings: {}. Settings under auth. are \
                     security class: they always wait for the approval of an administrator who is a person, at every \
                     autonomy level. Undo restores the previous value. {}",
                    keys_help(),
                    args::CHANGE_SET_HELP
                ),
                Effect::Propose,
                json!({
                    "type": "object",
                    "properties": {
                        "key": {"type": "string", "enum": keys, "description": "The setting, as settings.list shows it."},
                        "value": {"type": ["boolean", "integer", "null"], "description": "The new value; null resets to the default."},
                        "title": {"type": "string", "maxLength": 200},
                        "reason": {"type": "string", "maxLength": 4000}
                    },
                    "required": ["key", "value"],
                    "additionalProperties": false
                }),
            )
            .risk(RiskHint::Security)
            .requires(Requirement::Admin)
            .tags(&["settings", "mesh", "rest", "graphql", "soap", "auth", "write"])
            .rest(&["PUT /settings/{key}", "DELETE /settings/{key}"]),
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
        if name.as_str() != SET {
            return Err(ToolError::not_found(format!("unknown capability '{name}'")));
        }
        let a: SetArgs = args::parse(SET, a)?;
        let def = settings::find(&a.key)
            .ok_or_else(|| ToolError::invalid_arguments(format!("no setting '{}'", a.key)))?;
        if !a.value.is_null() {
            def.validate(&a.value)
                .map_err(ToolError::invalid_arguments)?;
        }
        let title = a.title.unwrap_or_else(|| match &a.value {
            Value::Null => format!("Reset the setting {}", def.key),
            v => format!("Set {} to {v}", def.key),
        });
        Ok(Outcome::Propose {
            title,
            reason: a.reason.unwrap_or_default(),
            ops: vec![ChangeOp::Ext {
                domain: "settings".into(),
                op: "set".into(),
                payload: json!({ "key": def.key, "value": a.value }),
            }],
        })
    }
}
