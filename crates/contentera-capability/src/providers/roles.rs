//! `roles.permissions.set`: change who may do what, as a change set
//! (Security risk: a person always approves, an administrator).

use contentera_auth::PermissionInput;
use contentera_changeset::ChangeOp;
use contentera_schema::SchemaSnapshot;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    CallerView, CapabilityName, CapabilityProvider, CapabilitySpec, Effect, InvokeCx, Outcome,
    Requirement, RiskHint, ToolError, args,
};

pub const PERMISSIONS_SET: &str = "roles.permissions.set";

pub struct RolesProvider;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SetArgs {
    role: String,
    permissions: Vec<PermissionInput>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

fn permission_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "collection": {"type": "string"},
            "action": {"type": "string", "enum": ["create", "read", "update", "delete", "publish"]},
            "fields": {"type": ["array", "null"], "items": {"type": "string"},
                       "description": "The fields the action covers; omit or null for all."},
            "filter": {"type": ["object", "null"], "description": "Row filter (filter language); null = all rows."},
            "validation": {"type": ["object", "null"], "description": "A filter written rows must match."},
            "presets": {"type": ["object", "null"], "description": "Values set on create and update."}
        },
        "required": ["collection", "action"],
        "additionalProperties": false
    })
}

#[async_trait::async_trait]
impl CapabilityProvider for RolesProvider {
    fn domain(&self) -> &'static str {
        "roles"
    }

    fn capabilities(&self, _snap: &SchemaSnapshot) -> Vec<CapabilitySpec> {
        vec![
            CapabilitySpec::new(
                PERMISSIONS_SET,
                "Set a role's permissions",
                format!(
                    "Propose to replace every permission of a role (the same body as PUT /roles/{{id}}/permissions; \
                     role \"public\" for the Public role): per collection and action, the fields, row filter, \
                     validation and presets. Permission changes always wait for an administrator's approval, at \
                     every autonomy level; undo puts the previous permissions back. {}",
                    args::CHANGE_SET_HELP
                ),
                Effect::Propose,
                json!({
                    "type": "object",
                    "properties": {
                        "role": {"type": "string", "description": "The role id, or \"public\"."},
                        "permissions": {"type": "array", "items": permission_schema(), "maxItems": 500},
                        "title": {"type": "string", "maxLength": 200},
                        "reason": {"type": "string", "maxLength": 4000}
                    },
                    "required": ["role", "permissions"],
                    "additionalProperties": false
                }),
            )
            .risk(RiskHint::Security)
            .requires(Requirement::Admin)
            .tags(&["roles", "permissions", "security", "write"])
            .rest(&["PUT /roles/{id}/permissions"]),
        ]
    }

    /// Administrators only (an agent with administrator rights may propose;
    /// a person who is an administrator approves).
    fn tailor(&self, spec: &CapabilitySpec, view: &CallerView<'_>) -> Option<CapabilitySpec> {
        view.who.is_effective_admin().then(|| spec.clone())
    }

    async fn invoke(
        &self,
        _cx: &InvokeCx<'_>,
        name: &CapabilityName,
        a: Value,
    ) -> Result<Outcome, ToolError> {
        if name.as_str() != PERMISSIONS_SET {
            return Err(ToolError::not_found(format!("unknown capability '{name}'")));
        }
        let a: SetArgs = args::parse(PERMISSIONS_SET, a)?;
        let role = match a.role.as_str() {
            "public" => None,
            r => Some(Uuid::parse_str(r).map_err(|_| {
                ToolError::invalid_arguments("role must be a role id or \"public\"")
            })?),
        };
        let label = role.map_or("the Public role".to_string(), |r| format!("role {r}"));
        Ok(Outcome::Propose {
            title: a
                .title
                .unwrap_or_else(|| format!("Set the permissions of {label}")),
            reason: a.reason.unwrap_or_default(),
            ops: vec![ChangeOp::Permission {
                role,
                permissions: a.permissions,
            }],
        })
    }
}
