//! Roles and permissions.

use chrono::{DateTime, Utc};
use contentera_connect_macros::served;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow};
use uuid::Uuid;

use super::{Result, has_code};
use crate::{PostgresConnector, session::OpenSession};

/// Where a trigger announces every change of the permissions.
pub(crate) const CHANGED: &str = "ochna_auth";

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct RoleRow {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub admin_access: bool,
    pub app_access: bool,
    pub is_system: bool,
    pub approve_change_sets: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const ROLE: &str = "id, name, description, admin_access, app_access, is_system, \
     approve_change_sets, created_at, updated_at";

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct NewRoleRow<'a> {
    /// `None` for a new one.
    pub id: Option<Uuid>,
    pub name: &'a str,
    pub description: &'a str,
    pub admin_access: bool,
    pub app_access: bool,
    pub approve_change_sets: &'a str,
}

/// `None` keeps what is stored.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct RoleChange<'a> {
    #[serde(borrow)]
    pub name: Option<&'a str>,
    #[serde(borrow)]
    pub description: Option<&'a str>,
    pub admin_access: Option<bool>,
    pub app_access: Option<bool>,
    #[serde(borrow)]
    pub approve_change_sets: Option<&'a str>,
}

/// What became of a role that should be deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RoleDrop {
    Deleted,
    Missing,
    /// Someone has it, or it is built in.
    InUse,
}

#[derive(Debug, Clone, PartialEq, FromRow, serde::Serialize, serde::Deserialize)]
pub struct PermissionRow {
    pub id: Uuid,
    /// `None`: everyone who is not signed in.
    pub role_id: Option<Uuid>,
    pub collection: String,
    pub action: String,
    pub fields: Option<Vec<String>>,
    pub filter: Option<Value>,
    pub validation: Option<Value>,
    pub presets: Option<Value>,
}

const PERMISSION: &str = "id, role_id, collection, action, fields, filter, validation, presets";

fn permissions_of() -> String {
    format!(
        "SELECT {PERMISSION} FROM ochna_permissions \
         WHERE role_id IS NOT DISTINCT FROM $1 ORDER BY collection, action"
    )
}

#[served(Database)]
impl PostgresConnector {
    #[reads]
    pub async fn role(&self, id: Uuid) -> Result<Option<RoleRow>> {
        let sql = format!("SELECT {ROLE} FROM ochna_roles WHERE id = $1");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// By name.
    #[reads]
    pub async fn roles(&self) -> Result<Vec<RoleRow>> {
        let sql = format!("SELECT {ROLE} FROM ochna_roles ORDER BY lower(name)");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .fetch_all(&self.pool)
            .await?)
    }

    /// Those of every role.
    #[reads]
    pub async fn all_permissions(&self) -> Result<Vec<PermissionRow>> {
        let sql = format!("SELECT {PERMISSION} FROM ochna_permissions");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .fetch_all(&self.pool)
            .await?)
    }

    #[reads]
    pub async fn permissions(&self, role: Option<Uuid>) -> Result<Vec<PermissionRow>> {
        Ok(sqlx::query_as(AssertSqlSafe(permissions_of()))
            .bind(role)
            .fetch_all(&self.pool)
            .await?)
    }
}

#[served(Session)]
impl OpenSession {
    /// `None` when the name (or the id) is taken.
    pub async fn add_role(&mut self, new: NewRoleRow<'_>) -> Result<Option<RoleRow>> {
        let sql = format!(
            "INSERT INTO ochna_roles (id, name, description, admin_access, app_access, \
             approve_change_sets) VALUES (COALESCE($1, gen_random_uuid()), $2, $3, $4, $5, $6) \
             ON CONFLICT DO NOTHING RETURNING {ROLE}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(new.id)
            .bind(new.name)
            .bind(new.description)
            .bind(new.admin_access)
            .bind(new.app_access)
            .bind(new.approve_change_sets)
            .fetch_optional(self.conn())
            .await?)
    }

    /// The role stays as it is until the end of the session.
    pub async fn lock_role(&mut self, id: Uuid) -> Result<Option<RoleRow>> {
        let sql = format!("SELECT {ROLE} FROM ochna_roles WHERE id = $1 FOR UPDATE");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(self.conn())
            .await?)
    }

    /// Change a role that [`lock_role`](Self::lock_role) found. `None` when
    /// the new name is taken; the session can then only be rolled back (to a
    /// savepoint).
    pub async fn change_role(
        &mut self,
        id: Uuid,
        change: RoleChange<'_>,
    ) -> Result<Option<RoleRow>> {
        let sql = format!(
            "UPDATE ochna_roles SET name = COALESCE($2, name), \
             description = COALESCE($3, description), \
             admin_access = COALESCE($4, admin_access), \
             app_access = COALESCE($5, app_access), \
             approve_change_sets = COALESCE($6, approve_change_sets), updated_at = now() \
             WHERE id = $1 RETURNING {ROLE}"
        );
        let changed = sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .bind(change.name)
            .bind(change.description)
            .bind(change.admin_access)
            .bind(change.app_access)
            .bind(change.approve_change_sets)
            .fetch_one(self.conn())
            .await;
        match changed {
            Ok(role) => Ok(Some(role)),
            Err(e) if has_code(&e, &["23505"]) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Delete a role with its permissions. Whether someone has it is decided
    /// by the foreign key, so nobody can get it in between.
    pub async fn drop_role(&mut self, id: Uuid) -> Result<RoleDrop> {
        // So that a refusal leaves the session usable.
        self.sql("SAVEPOINT ochna_delete_role").await?;
        let deleted = sqlx::query("DELETE FROM ochna_roles WHERE id = $1 AND NOT is_system")
            .bind(id)
            .execute(self.conn())
            .await;
        let deleted = match deleted {
            Ok(done) => done.rows_affected() > 0,
            Err(e) => {
                self.sql("ROLLBACK TO SAVEPOINT ochna_delete_role").await?;
                return if has_code(&e, &["23503", "23001"]) {
                    Ok(RoleDrop::InUse)
                } else {
                    Err(e.into())
                };
            }
        };
        self.sql("RELEASE SAVEPOINT ochna_delete_role").await?;
        if deleted {
            return Ok(RoleDrop::Deleted);
        }
        let built_in: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ochna_roles WHERE id = $1)")
                .bind(id)
                .fetch_one(self.conn())
                .await?;
        Ok(if built_in {
            RoleDrop::InUse
        } else {
            RoleDrop::Missing
        })
    }

    pub async fn permissions(&mut self, role: Option<Uuid>) -> Result<Vec<PermissionRow>> {
        Ok(sqlx::query_as(AssertSqlSafe(permissions_of()))
            .bind(role)
            .fetch_all(self.conn())
            .await?)
    }

    /// Replace all permissions of a role. Writers of the same role take
    /// turns. `false` when there is no such role.
    pub async fn replace_permissions(
        &mut self,
        role: Option<Uuid>,
        permissions: &[PermissionRow],
    ) -> Result<bool> {
        let conn = self.conn();
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!(
                "ochna_auth:perm:{}",
                role.map(|r| r.to_string()).unwrap_or_default()
            ))
            .execute(&mut *conn)
            .await?;
        if let Some(role) = role {
            let found = sqlx::query("SELECT 1 FROM ochna_roles WHERE id = $1 FOR SHARE")
                .bind(role)
                .fetch_optional(&mut *conn)
                .await?;
            if found.is_none() {
                return Ok(false);
            }
        }
        sqlx::query("DELETE FROM ochna_permissions WHERE role_id IS NOT DISTINCT FROM $1")
            .bind(role)
            .execute(&mut *conn)
            .await?;
        for p in permissions {
            let sql = format!(
                "INSERT INTO ochna_permissions ({PERMISSION}) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"
            );
            sqlx::query(AssertSqlSafe(sql))
                .bind(p.id)
                .bind(role)
                .bind(&p.collection)
                .bind(&p.action)
                .bind(&p.fields)
                .bind(&p.filter)
                .bind(&p.validation)
                .bind(&p.presets)
                .execute(&mut *conn)
                .await?;
        }
        Ok(true)
    }
}
