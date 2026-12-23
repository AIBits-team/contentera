//! Who may do what, as stored: roles and their permissions. What the values
//! mean and which are allowed is decided by `contentera-auth`.

mod roles;

use contentera_core::Result;
use sqlx::PgPool;

use crate::migrations::{Migrations, Step};

pub use roles::{NewRoleRow, PermissionRow, RoleChange, RoleDrop, RoleRow};

pub(crate) const MIGRATIONS: Migrations = Migrations {
    what: "accounts",
    table: "ochna_auth_migrations",
    lock: 0x6f63_686e_6175_7468, // 'ochnauth'
    steps: STEPS,
};

pub const STEPS: &[Step] = &[
    Step {
        name: "0001_roles_users",
        sql: include_str!("../../migrations/accounts/0001_roles_users.sql"),
    },
    Step {
        name: "0002_permissions",
        sql: include_str!("../../migrations/accounts/0002_permissions.sql"),
    },
    Step {
        name: "0003_tokens",
        sql: include_str!("../../migrations/accounts/0003_tokens.sql"),
    },
    Step {
        name: "0004_agents",
        sql: include_str!("../../migrations/accounts/0004_agents.sql"),
    },
    Step {
        name: "0005_publish_action",
        sql: include_str!("../../migrations/accounts/0005_publish_action.sql"),
    },
    Step {
        name: "0006_approvers_and_budgets",
        sql: include_str!("../../migrations/accounts/0006_approvers_and_budgets.sql"),
    },
    Step {
        name: "0007_agent_token_usage",
        sql: include_str!("../../migrations/accounts/0007_agent_token_usage.sql"),
    },
    Step {
        name: "0008_capability_scopes",
        sql: include_str!("../../migrations/accounts/0008_capability_scopes.sql"),
    },
];

/// Create or upgrade the tables of roles, permissions, users and agents.
/// Returns the names of the steps applied by this call.
pub async fn migrate(pool: &PgPool) -> Result<Vec<&'static str>> {
    MIGRATIONS.run(pool).await
}
