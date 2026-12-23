//! Accounts, as stored: users, agents, their tokens, and what their roles permit. What the values
//! mean and which are allowed is decided by `contentera-auth`.

pub(crate) mod agents;
pub(crate) mod roles;
pub(crate) mod tokens;
pub(crate) mod users;

use contentera_query::QueryError;
use sqlx::PgPool;

use crate::migrations::{Migrations, Step};

pub use agents::{
    AgentChange, AgentRightsRow, AgentRow, AgentTokenRow, AgentUsageRow, AgentWrite, Counted,
    Counting, NewAgentRow, Spent,
};
pub use roles::{NewRoleRow, PermissionRow, RoleChange, RoleDrop, RoleRow};
pub use tokens::{
    NewRefreshToken, NewTokenRow, RefreshTokenRow, TokenOf, TokenRow, TokenState, UserTokenRow,
};
pub use users::{NewUserRow, SignInRow, UserChange, UserRow, UserWrite};

type Result<T> = std::result::Result<T, QueryError>;

/// Whether the database refused a statement with one of these codes: `23505`
/// for a value that must be unique, `23503` and `23001` for a missing (or
/// still used) row on the other side of a reference.
fn has_code(e: &sqlx::Error, codes: &[&str]) -> bool {
    e.as_database_error()
        .and_then(|e| e.code())
        .is_some_and(|c| codes.contains(&&*c))
}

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
pub async fn migrate(pool: &PgPool) -> contentera_core::Result<Vec<&'static str>> {
    MIGRATIONS.run(pool).await
}
