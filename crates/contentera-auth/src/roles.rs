//! Roles and what they permit. The `_in` functions work inside a session of
//! the caller (a change set's), who reloads the policy after its commit.

use std::collections::HashSet;

use contentera_connect::{
    Session,
    accounts::{NewRoleRow, PermissionRow, RoleChange, RoleDrop},
};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    error::{AuthError, Result},
    models::{ADMIN_ROLE_NAME, NewRole, PUBLIC_ROLE_NAME, PermissionInput, Role, RoleUpdate},
    policy::PermissionRecord,
    service::AuthService,
};

impl AuthService {
    pub async fn create_role(&self, new: NewRole) -> Result<Role> {
        let mut session = self.db.session().await?;
        let role = create_role_in(&mut session, None, new).await?;
        session.commit().await?;
        Ok(role)
    }

    pub async fn update_role(&self, id: Uuid, upd: RoleUpdate) -> Result<Role> {
        let mut session = self.db.session().await?;
        let role = update_role_in(&mut session, id, upd).await?;
        session.commit().await?;
        Ok(role)
    }

    /// Delete a role. Fails with `RoleInUse` while any user has it and for the
    /// built-in role. Its permissions are deleted with it.
    pub async fn delete_role(&self, id: Uuid) -> Result<()> {
        let mut session = self.db.session().await?;
        delete_role_in(&mut session, id).await?;
        session.commit().await?;
        self.policy_changed().await
    }

    pub async fn get_role(&self, id: Uuid) -> Result<Role> {
        let role = self.db.role(id).await?;
        role.ok_or(AuthError::NotFound("role"))?.try_into()
    }

    /// All stored roles (the Public pseudo role is not listed; see [`Role::public`]).
    pub async fn list_roles(&self) -> Result<Vec<Role>> {
        let roles = self.db.roles().await?;
        roles.into_iter().map(Role::try_from).collect()
    }

    /// Replace ALL permissions of `role_id` (`None` = the Public pseudo role)
    /// with `permissions`, atomically. Duplicate (collection, action) pairs in
    /// the input are rejected with `DuplicatePermission`. The other nodes hear
    /// of it; this node reloads immediately.
    pub async fn set_permissions(
        &self,
        role_id: Option<Uuid>,
        permissions: Vec<PermissionInput>,
    ) -> Result<Vec<PermissionRecord>> {
        let mut session = self.db.session().await?;
        let out = replace_permissions_in(&mut session, role_id, permissions).await?;
        session.commit().await?;
        self.policy_changed().await?;
        Ok(out)
    }

    /// Reload the permission snapshot now (after a change made in another
    /// session, for example a change set's).
    pub async fn reload_policy(&self) -> Result<()> {
        self.policy_changed().await
    }

    /// Stored permissions of one role (`None` = Public).
    pub async fn list_permissions(&self, role_id: Option<Uuid>) -> Result<Vec<PermissionRecord>> {
        let rows = self.db.permissions(role_id).await?;
        rows.into_iter().map(PermissionRecord::try_from).collect()
    }
}

fn validate_role_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AuthError::invalid("role name must be 1 to 100 characters"));
    }
    if name.chars().any(char::is_control) {
        return Err(AuthError::invalid("role name contains control characters"));
    }
    let lower = name.to_lowercase();
    if lower == PUBLIC_ROLE_NAME.to_lowercase() || lower == ADMIN_ROLE_NAME.to_lowercase() {
        return Err(AuthError::invalid(format!(
            "'{name}' is a reserved role name"
        )));
    }
    Ok(name.to_string())
}

/// Identifier shape shared with the schema registry: `[a-z][a-z0-9_]*`, <= 63.
fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && s.len() <= 63
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn validate_permission(mut p: PermissionInput) -> Result<PermissionInput> {
    if !is_identifier(&p.collection) {
        return Err(AuthError::invalid(format!(
            "invalid collection name '{}'",
            p.collection
        )));
    }
    if let Some(fields) = p.fields.take() {
        if fields.iter().any(|f| f == "*") {
            p.fields = None; // wildcard = all fields
        } else {
            let mut out: Vec<String> = Vec::with_capacity(fields.len());
            for f in fields {
                if !is_identifier(&f) {
                    return Err(AuthError::invalid(format!("invalid field name '{f}'")));
                }
                if !out.contains(&f) {
                    out.push(f);
                }
            }
            p.fields = Some(out);
        }
    }
    for (what, v) in [
        ("filter", &p.filter),
        ("validation", &p.validation),
        ("presets", &p.presets),
    ] {
        if let Some(v) = v
            && !matches!(v, Value::Object(_))
        {
            return Err(AuthError::invalid(format!("{what} must be a JSON object")));
        }
    }
    Ok(p)
}

/// Create a role (with this id, or a new one). A role without permissions
/// changes no one's rights until users get it.
pub async fn create_role_in(session: &mut Session, id: Option<Uuid>, new: NewRole) -> Result<Role> {
    let name = validate_role_name(&new.name)?;
    let role = NewRoleRow {
        id,
        name: &name,
        description: new.description.trim(),
        admin_access: new.admin_access,
        app_access: new.app_access,
        approve_change_sets: new.approve_change_sets.as_str(),
    };
    let role = session.add_role(role).await?;
    role.ok_or(AuthError::RoleExists)?.try_into()
}

/// One stored role, locked for the rest of the session.
pub async fn role_for_update_in(session: &mut Session, id: Uuid) -> Result<Option<Role>> {
    session.lock_role(id).await?.map(Role::try_from).transpose()
}

pub async fn update_role_in(session: &mut Session, id: Uuid, upd: RoleUpdate) -> Result<Role> {
    let name = upd.name.as_deref().map(validate_role_name).transpose()?;
    let current = session
        .lock_role(id)
        .await?
        .ok_or(AuthError::NotFound("role"))?;
    if current.is_system {
        if name.as_ref().is_some_and(|n| *n != current.name) {
            return Err(AuthError::invalid("the built-in role cannot be renamed"));
        }
        if upd.admin_access == Some(false) {
            return Err(AuthError::invalid(
                "the built-in role must keep administrator access",
            ));
        }
    }
    let change = RoleChange {
        name: name.as_deref(),
        description: upd.description.as_deref().map(str::trim),
        admin_access: upd.admin_access,
        app_access: upd.app_access,
        approve_change_sets: upd.approve_change_sets.map(|l| l.as_str()),
    };
    let role = session.change_role(id, change).await?;
    role.ok_or(AuthError::RoleExists)?.try_into()
}

/// See [`AuthService::delete_role`].
pub async fn delete_role_in(session: &mut Session, id: Uuid) -> Result<()> {
    match session.drop_role(id).await? {
        RoleDrop::Deleted => Ok(()),
        RoleDrop::Missing => Err(AuthError::NotFound("role")),
        RoleDrop::InUse => Err(AuthError::RoleInUse),
    }
}

/// Validate and replace the permissions of a role (`None` = Public).
pub async fn replace_permissions_in(
    session: &mut Session,
    role_id: Option<Uuid>,
    permissions: Vec<PermissionInput>,
) -> Result<Vec<PermissionRecord>> {
    let mut rows = Vec::with_capacity(permissions.len());
    let mut seen = HashSet::new();
    for p in permissions {
        let p = validate_permission(p)?;
        if !seen.insert((p.collection.clone(), p.action)) {
            return Err(AuthError::DuplicatePermission);
        }
        rows.push(PermissionRow {
            id: Uuid::new_v4(),
            role_id,
            collection: p.collection,
            action: p.action.as_str().into(),
            fields: p.fields,
            filter: p.filter,
            validation: p.validation,
            presets: p.presets,
        });
    }
    if !session.replace_permissions(role_id, &rows).await? {
        return Err(AuthError::NotFound("role"));
    }
    rows.into_iter().map(PermissionRecord::try_from).collect()
}

/// The stored permissions of a role (`None` = Public), in the form
/// [`replace_permissions_in`] takes (the inverse of a change set's
/// permission operation).
pub async fn permission_inputs_in(
    session: &mut Session,
    role_id: Option<Uuid>,
) -> Result<Vec<PermissionInput>> {
    let rows = session.permissions(role_id).await?;
    rows.into_iter()
        .map(|p| {
            Ok(PermissionInput {
                collection: p.collection,
                action: p.action.parse()?,
                fields: p.fields,
                filter: p.filter,
                validation: p.validation,
                presets: p.presets,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::policy::Action;

    #[test]
    fn role_name_rules() {
        assert_eq!(validate_role_name("  Editors ").unwrap(), "Editors");
        assert!(validate_role_name("").is_err());
        assert!(validate_role_name("   ").is_err());
        assert!(validate_role_name(&"x".repeat(101)).is_err());
        assert!(validate_role_name("public").is_err());
        assert!(validate_role_name("ADMINISTRATOR").is_err());
        assert!(validate_role_name("a\nb").is_err());
    }

    #[test]
    fn permission_validation() {
        let ok = PermissionInput {
            fields: Some(vec!["title".into(), "title".into(), "body".into()]),
            filter: Some(json!({"a": 1})),
            ..PermissionInput::new("articles", Action::Read)
        };
        let ok = validate_permission(ok).unwrap();
        assert_eq!(ok.fields, Some(vec!["title".into(), "body".into()]));

        let star = PermissionInput {
            fields: Some(vec!["*".into()]),
            ..PermissionInput::new("articles", Action::Read)
        };
        assert_eq!(validate_permission(star).unwrap().fields, None);

        for bad_collection in ["", "Articles", "a-b", "1a", "a b", "a;drop"] {
            assert!(
                validate_permission(PermissionInput::new(bad_collection, Action::Read)).is_err(),
                "{bad_collection}"
            );
        }
        let bad_field = PermissionInput {
            fields: Some(vec!["ok".into(), "bad field".into()]),
            ..PermissionInput::new("a", Action::Read)
        };
        assert!(validate_permission(bad_field).is_err());
        let bad_filter = PermissionInput {
            filter: Some(json!([1, 2])),
            ..PermissionInput::new("a", Action::Read)
        };
        assert!(validate_permission(bad_filter).is_err());
        let bad_presets = PermissionInput {
            presets: Some(json!("x")),
            ..PermissionInput::new("a", Action::Create)
        };
        assert!(validate_permission(bad_presets).is_err());
    }
}
