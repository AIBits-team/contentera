//! Extension operations of the core (ADR-030): roles (`security` class) and
//! the item steps that are not item writes (scheduling a publication,
//! discarding a pending draft version). Both run on the change set's
//! transaction through the same code as their REST routes.

use async_trait::async_trait;
use contentera_auth::{
    Accountability, Action, ApprovalLevel, AuthService, AutonomyLevel, NewRole, PermissionInput,
    RoleUpdate,
};
use contentera_changeset::{
    ChangeOp, ExtApplied, ExtCx, ExtPlan, GateError, ItemGate, OpHandler, PermissionVerdict,
    ext_payload, invalid_ext, read_typed_row,
};
use contentera_query::{Target, WorkflowOp};
use contentera_schema::{
    OpClass,
    workflow::{PUBLISH_AT, UNPUBLISH_AT},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{enforce::Enforcer, error::ApiError};

/// The REST error as a gate error (code and message kept).
async fn gate_error(e: ApiError) -> GateError {
    use axum::response::IntoResponse;
    let resp = e.into_response();
    let status = resp.status().as_u16();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap_or_default();
    let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    GateError {
        status,
        code: v["error"]["code"]
            .as_str()
            .unwrap_or("internal_error")
            .into(),
        message: v["error"]["message"]
            .as_str()
            .unwrap_or("internal error")
            .into(),
    }
}

fn auth_error(e: contentera_auth::AuthError) -> GateError {
    GateError {
        status: 400,
        code: e.code().into(),
        message: e.to_string(),
    }
}

fn ext(domain: &str, op: &str, payload: Value) -> ChangeOp {
    ChangeOp::Ext {
        domain: domain.into(),
        op: op.into(),
        payload,
    }
}

// ------------------------------------------------------------------ roles

// No `deny_unknown_fields` with `flatten`: the capability's input schema
// refuses unknown keys, and so does a REST body.
#[derive(Debug, Deserialize)]
struct CreateRole {
    /// Set by the inverse of a delete, to bring the same role back.
    #[serde(default)]
    id: Option<Uuid>,
    #[serde(flatten)]
    role: NewRole,
}

#[derive(Debug, Deserialize)]
struct UpdateRole {
    id: Uuid,
    #[serde(flatten)]
    update: RoleUpdate,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteRole {
    id: Uuid,
}

enum RoleOp {
    Create(CreateRole),
    Update(UpdateRole),
    Delete(DeleteRole),
}

fn role_op(op: &str, payload: &Value) -> Result<RoleOp, GateError> {
    match op {
        "create" => {
            let c: CreateRole = ext_payload(op, payload)?;
            if c.role.name.trim().is_empty() {
                return Err(invalid_ext("a role needs a name"));
            }
            Ok(RoleOp::Create(c))
        }
        "update" => Ok(RoleOp::Update(ext_payload(op, payload)?)),
        "delete" => Ok(RoleOp::Delete(ext_payload(op, payload)?)),
        other => Err(invalid_ext(format!(
            "unknown roles operation '{other}' (expected create, update or delete)"
        ))),
    }
}

fn join(a: String, b: String) -> String {
    if a.is_empty() || b.is_empty() {
        a + &b
    } else {
        format!("{a}, {b}")
    }
}

/// The rights an operation sets, in words. The person who approves decides by
/// the summary: what a role may do has to be in it, whatever title the author
/// chose.
fn rights(admin: Option<bool>, app: Option<bool>, approve: Option<ApprovalLevel>) -> String {
    let on = |what: &str, v: Option<bool>| match v {
        Some(true) => what.to_string(),
        Some(false) => format!("no {what}"),
        None => String::new(),
    };
    let approve = approve.map_or(String::new(), |l| {
        format!("approves change sets: {}", l.as_str())
    });
    join(
        join(on("ADMINISTRATOR ACCESS", admin), on("app access", app)),
        approve,
    )
}

/// The `roles` extension domain: create, update and delete roles. Always
/// `security` class; permissions of a role are the `permission` operation.
pub struct RolesOps {
    pub auth: AuthService,
}

#[async_trait]
impl OpHandler for RolesOps {
    fn domain(&self) -> &'static str {
        "roles"
    }

    fn validate(&self, op: &str, payload: &Value) -> Result<ExtPlan, GateError> {
        let summary = match role_op(op, payload)? {
            RoleOp::Create(c) => {
                let r = &c.role;
                let mut gets = rights(
                    Some(r.admin_access).filter(|on| *on),
                    Some(r.app_access).filter(|on| *on),
                    Some(r.approve_change_sets).filter(|l| *l != ApprovalLevel::None),
                );
                if gets.is_empty() {
                    gets = "no rights of its own".into();
                }
                format!("create role '{}': {gets}", r.name.trim())
            }
            RoleOp::Update(u) => {
                let new = &u.update;
                let mut to = rights(new.admin_access, new.app_access, new.approve_change_sets);
                if let Some(name) = &new.name {
                    to = join(format!("name '{}'", name.trim()), to);
                }
                if new.description.is_some() {
                    to = join(to, "a new description".into());
                }
                format!("change role {}: {to}", u.id)
            }
            RoleOp::Delete(d) => format!("delete role {}", d.id),
        };
        Ok(ExtPlan::new(OpClass::Security, summary))
    }

    /// Administrators only; an agent never changes its own cap role.
    fn verdict(&self, who: &Accountability, op: &str, payload: &Value) -> PermissionVerdict {
        if !who.is_effective_admin() {
            return PermissionVerdict::denied("managing roles needs an administrator");
        }
        let target = match role_op(op, payload) {
            Ok(RoleOp::Update(u)) => Some(u.id),
            Ok(RoleOp::Delete(d)) => Some(d.id),
            _ => None,
        };
        let own = who.agent_cap.as_ref().and_then(|c| c.cap_role_id);
        if who.is_agent() && target.is_some() && (target == own || target == who.role_id) {
            return PermissionVerdict::denied("an agent never changes its own role");
        }
        PermissionVerdict::allowed()
    }

    async fn apply(
        &self,
        conn: &mut PgConnection,
        _cx: &ExtCx<'_>,
        op: &str,
        payload: &Value,
    ) -> Result<ExtApplied, GateError> {
        match role_op(op, payload)? {
            RoleOp::Create(c) => {
                let role = contentera_auth::create_role_in(conn, c.id, c.role)
                    .await
                    .map_err(auth_error)?;
                Ok(ExtApplied {
                    affected_rows: 1,
                    inverse: Some(vec![ext("roles", "delete", json!({"id": role.id}))]),
                    warnings: vec![format!("the new role's id is {}", role.id)],
                })
            }
            RoleOp::Update(u) => {
                let before = contentera_auth::role_for_update_in(conn, u.id)
                    .await
                    .map_err(auth_error)?
                    .ok_or_else(|| auth_error(contentera_auth::AuthError::NotFound("role")))?;
                let upd = &u.update;
                let mut back = serde_json::Map::new();
                back.insert("id".into(), json!(u.id));
                if upd.name.is_some() {
                    back.insert("name".into(), json!(before.name));
                }
                if upd.description.is_some() {
                    back.insert("description".into(), json!(before.description));
                }
                if upd.admin_access.is_some() {
                    back.insert("admin_access".into(), json!(before.admin_access));
                }
                if upd.app_access.is_some() {
                    back.insert("app_access".into(), json!(before.app_access));
                }
                if upd.approve_change_sets.is_some() {
                    back.insert(
                        "approve_change_sets".into(),
                        json!(before.approve_change_sets),
                    );
                }
                contentera_auth::update_role_in(conn, u.id, u.update)
                    .await
                    .map_err(auth_error)?;
                Ok(ExtApplied {
                    affected_rows: 1,
                    inverse: Some(vec![ext("roles", "update", Value::Object(back))]),
                    warnings: Vec::new(),
                })
            }
            RoleOp::Delete(d) => {
                let before = contentera_auth::role_for_update_in(conn, d.id)
                    .await
                    .map_err(auth_error)?
                    .ok_or_else(|| auth_error(contentera_auth::AuthError::NotFound("role")))?;
                let permissions: Vec<PermissionInput> =
                    contentera_auth::permission_inputs_in(conn, Some(d.id))
                        .await
                        .map_err(auth_error)?;
                contentera_auth::delete_role_in(conn, d.id)
                    .await
                    .map_err(auth_error)?;
                let mut inverse = vec![ext(
                    "roles",
                    "create",
                    json!({
                        "id": before.id,
                        "name": before.name,
                        "description": before.description,
                        "admin_access": before.admin_access,
                        "app_access": before.app_access,
                        "approve_change_sets": before.approve_change_sets,
                    }),
                )];
                if !permissions.is_empty() {
                    inverse.push(ChangeOp::Permission {
                        role: Some(d.id),
                        permissions,
                    });
                }
                Ok(ExtApplied {
                    affected_rows: 1,
                    inverse: Some(inverse),
                    warnings: Vec::new(),
                })
            }
        }
    }

    async fn committed(&self, _op: &str, _payload: &Value) {
        if let Err(e) = self.auth.reload_policy().await {
            tracing::warn!(error = %e, "post-apply policy reload failed; NOTIFY will retry");
        }
    }
}

// ------------------------------------------------------------------ items

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Schedule {
    collection: String,
    key: Uuid,
    /// RFC 3339 in the future; `null` clears it; absent leaves it alone.
    #[serde(default, deserialize_with = "double_option")]
    publish_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    unpublish_at: Option<Option<String>>,
}

fn double_option<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<String>>, D::Error> {
    Ok(Some(Option::<String>::deserialize(d)?))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DiscardDraft {
    collection: String,
    key: Uuid,
}

enum ItemOp {
    Schedule(Schedule),
    Discard(DiscardDraft),
}

fn item_op(op: &str, payload: &Value) -> Result<ItemOp, GateError> {
    match op {
        "schedule" => {
            let s: Schedule = ext_payload(op, payload)?;
            if s.publish_at.is_none() && s.unpublish_at.is_none() {
                return Err(invalid_ext(
                    "a schedule sets or clears publish_at, unpublish_at or both",
                ));
            }
            Ok(ItemOp::Schedule(s))
        }
        "discard_draft" => Ok(ItemOp::Discard(ext_payload(op, payload)?)),
        other => Err(invalid_ext(format!(
            "unknown items operation '{other}' (expected schedule or discard_draft)"
        ))),
    }
}

/// The `items` extension domain: `schedule` (like `PUT` and `DELETE
/// /items/{collection}/{id}/schedule`, needs the `publish` permission and,
/// to apply without a person, autonomy level `publish`) and `discard_draft`
/// (like `DELETE /items/{collection}/{id}/draft`; destructive: the pending
/// version is lost, so a person approves).
pub struct ItemsOps {
    pub enforcer: Enforcer,
}

#[async_trait]
impl OpHandler for ItemsOps {
    fn domain(&self) -> &'static str {
        "items"
    }

    fn validate(&self, op: &str, payload: &Value) -> Result<ExtPlan, GateError> {
        Ok(match item_op(op, payload)? {
            ItemOp::Schedule(s) => ExtPlan::new(
                OpClass::Instant,
                format!(
                    "schedule item {} of '{}' (publish_at {}, unpublish_at {})",
                    s.key,
                    s.collection,
                    show(&s.publish_at),
                    show(&s.unpublish_at)
                ),
            )
            .min_level(AutonomyLevel::Publish),
            ItemOp::Discard(d) => ExtPlan::new(
                OpClass::Destructive,
                format!(
                    "discard the pending draft version of item {} of '{}'",
                    d.key, d.collection
                ),
            ),
        })
    }

    fn verdict(&self, who: &Accountability, op: &str, payload: &Value) -> PermissionVerdict {
        let (collection, actions): (String, &[Action]) = match item_op(op, payload) {
            Ok(ItemOp::Schedule(s)) => (s.collection, &[Action::Publish]),
            Ok(ItemOp::Discard(d)) => (d.collection, &[Action::Update, Action::Publish]),
            Err(e) => return PermissionVerdict::denied(e.message),
        };
        let mut last = String::new();
        for a in actions {
            match self.enforcer.check(who, &collection, *a, &[]) {
                Ok(()) => return PermissionVerdict::allowed(),
                Err(r) => last = r,
            }
        }
        PermissionVerdict::denied(last)
    }

    async fn apply(
        &self,
        conn: &mut PgConnection,
        cx: &ExtCx<'_>,
        op: &str,
        payload: &Value,
    ) -> Result<ExtApplied, GateError> {
        match item_op(op, payload)? {
            ItemOp::Schedule(s) => {
                let fields = [PUBLISH_AT.to_string(), UNPUBLISH_AT.to_string()];
                let typed = cx
                    .snapshot
                    .collection(&s.collection)
                    .is_some_and(|c| !c.has_flex_part());
                let before = if typed {
                    read_typed_row(conn, &cx.snapshot, &s.collection, s.key, Some(&fields)).await?
                } else {
                    match self
                        .enforcer
                        .read_item_in(
                            conn,
                            cx.stores,
                            cx.snapshot.clone(),
                            &s.collection,
                            s.key,
                            Some(&fields),
                        )
                        .await
                    {
                        Ok(r) => r,
                        Err(e) => return Err(gate_error(e).await),
                    }
                };
                let Some(before) = before else {
                    return Err(GateError {
                        status: 404,
                        code: "not_found".into(),
                        message: format!("item {} of '{}' does not exist", s.key, s.collection),
                    });
                };
                let rows = match self
                    .enforcer
                    .workflow_in(
                        conn,
                        cx.stores,
                        cx.snapshot.clone(),
                        cx.who,
                        &s.collection,
                        Target::Id(s.key.into()),
                        WorkflowOp::Schedule {
                            publish_at: s.publish_at.clone(),
                            unpublish_at: s.unpublish_at.clone(),
                        },
                        cx.change_set,
                    )
                    .await
                {
                    Ok(r) => r,
                    Err(e) => return Err(gate_error(e).await),
                };
                if rows.is_empty() {
                    return Err(GateError {
                        status: 404,
                        code: "not_found".into(),
                        message: format!(
                            "item {} of '{}' is not visible to the author",
                            s.key, s.collection
                        ),
                    });
                }
                let mut back = serde_json::Map::new();
                back.insert("collection".into(), json!(s.collection));
                back.insert("key".into(), json!(s.key));
                if s.publish_at.is_some() {
                    back.insert(
                        PUBLISH_AT.into(),
                        before.get(PUBLISH_AT).cloned().unwrap_or(Value::Null),
                    );
                }
                if s.unpublish_at.is_some() {
                    back.insert(
                        UNPUBLISH_AT.into(),
                        before.get(UNPUBLISH_AT).cloned().unwrap_or(Value::Null),
                    );
                }
                // A time already past cannot be scheduled again: undo clears it.
                let now = chrono::Utc::now();
                for k in [PUBLISH_AT, UNPUBLISH_AT] {
                    if let Some(t) = back.get(k).and_then(Value::as_str)
                        && chrono::DateTime::parse_from_rfc3339(t).is_ok_and(|t| t <= now)
                    {
                        back.insert(k.into(), Value::Null);
                    }
                }
                Ok(ExtApplied {
                    affected_rows: rows.len() as u64,
                    inverse: Some(vec![ext("items", "schedule", Value::Object(back))]),
                    warnings: Vec::new(),
                })
            }
            ItemOp::Discard(d) => {
                let out = self
                    .enforcer
                    .discard_draft_in(
                        conn,
                        cx.stores,
                        cx.snapshot.clone(),
                        cx.who,
                        &d.collection,
                        d.key,
                        cx.change_set,
                    )
                    .await;
                let discarded = match out {
                    Ok(n) => n,
                    Err(e) => return Err(gate_error(e).await),
                };
                Ok(ExtApplied {
                    affected_rows: u64::from(discarded),
                    // Nothing to undo when nothing was discarded.
                    inverse: (!discarded).then(Vec::new),
                    warnings: vec![if discarded {
                        "irreversible: the pending draft version is discarded; its content stays in the activity log"
                            .into()
                    } else {
                        "no change: the item has no pending draft version".into()
                    }],
                })
            }
        }
    }
}

fn show(v: &Option<Option<String>>) -> String {
    match v {
        None => "unchanged".into(),
        Some(None) => "cleared".into(),
        Some(Some(t)) => t.clone(),
    }
}
