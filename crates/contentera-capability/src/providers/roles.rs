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
pub const CREATE: &str = "roles.create";
pub const UPDATE: &str = "roles.update";
pub const DELETE: &str = "roles.delete";

fn role_fields(with_id: bool) -> Value {
    let mut p = json!({
        "name": {"type": "string", "minLength": 1, "maxLength": 100},
        "description": {"type": "string", "maxLength": 1000},
        "admin_access": {"type": "boolean", "description": "Administrators may do everything; a person always approves this."},
        "app_access": {"type": "boolean", "description": "May sign in to the admin app and read the schema."},
        "approve_change_sets": {"type": "string", "enum": ["none", "instant", "rewrite", "destructive"],
            "description": "The highest risk class of change set holders may approve (ADR-015)."}
    });
    if with_id {
        p["id"] = json!({"type": "string", "format": "uuid"});
    }
    p
}

/// A roles write: always security class, administrators only.
fn role_spec(
    name: &str,
    title: &str,
    what: &str,
    mut props: Value,
    required: &[&str],
    route: &'static str,
) -> CapabilitySpec {
    props["title"] = json!({"type": "string", "maxLength": 200});
    props["reason"] = json!({"type": "string", "maxLength": 4000});
    CapabilitySpec::new(
        name,
        title,
        format!(
            "{what} Security class: it always waits for the approval of an administrator who is a person, at every \
             autonomy level. {}",
            args::CHANGE_SET_HELP
        ),
        Effect::Propose,
        json!({"type": "object", "properties": props, "required": required, "additionalProperties": false}),
    )
    .risk(RiskHint::Security)
    .requires(Requirement::Admin)
    .tags(&["roles", "security", "write"])
    .rest(&[route])
}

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
            role_spec(
                CREATE,
                "Create a role",
                "Propose a new role, the same body as POST /roles: name, description, admin_access, app_access and \
                 approve_change_sets (none, instant, rewrite, destructive). It has no permissions until \
                 roles.permissions.set gives it some.",
                role_fields(false),
                &["name"],
                "POST /roles",
            ),
            role_spec(
                UPDATE,
                "Change a role",
                "Propose to change a role's name, description, admin_access, app_access or approve_change_sets, the \
                 same body as PATCH /roles/{id}. An agent never changes its own role.",
                role_fields(true),
                &["id"],
                "PATCH /roles/{id}",
            ),
            role_spec(
                DELETE,
                "Delete a role",
                "Propose to delete a role and its permissions, like DELETE /roles/{id}; refused while a user has it, \
                 and for the built-in administrator role. Undo brings it back with its permissions.",
                json!({"id": {"type": "string", "format": "uuid"}}),
                &["id"],
                "DELETE /roles/{id}",
            ),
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
        if let Some(op) = match name.as_str() {
            CREATE => Some("create"),
            UPDATE => Some("update"),
            DELETE => Some("delete"),
            _ => None,
        } {
            let mut payload = a.as_object().cloned().unwrap_or_default();
            let title = payload
                .remove("title")
                .and_then(|v| v.as_str().map(str::to_string));
            let reason = payload
                .remove("reason")
                .and_then(|v| v.as_str().map(str::to_string));
            let label = payload
                .get("name")
                .or_else(|| payload.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string();
            return Ok(Outcome::Propose {
                title: title.unwrap_or_else(|| format!("{} role {label}", capitalise(op))),
                reason: reason.unwrap_or_default(),
                ops: vec![ChangeOp::Ext {
                    domain: "roles".into(),
                    op: op.into(),
                    payload: Value::Object(payload),
                }],
            });
        }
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

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}
