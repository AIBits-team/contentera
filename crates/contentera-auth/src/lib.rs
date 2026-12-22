//! Authentication and authorisation for Contentera.
//!
//! * [`migrate`]: this crate's own, idempotent migrations.
//! * [`AuthService`]: users, roles, permissions, login, refresh-token rotation,
//!   API tokens, bearer verification, bootstrap.
//! * [`PolicyEngine`]: the in-memory policy evaluator (`resolve`).
//! * [`Accountability`]: who is calling (user, agent or anonymous), with the
//!   agent's [`AutonomyLevel`].
//! * Agents (ADR-010): [`AuthService::create_agent`] and friends, agent tokens.
//!
//! See the README for the data model and token lifecycle.

mod accountability;
mod agents;
mod approval;
mod budget;
mod cluster;
mod config;
mod error;
mod migrate;
mod models;
mod password;
mod policy;
pub mod scope;
mod secret;
mod service;
mod session;
mod sessions;
mod throttle;
mod tokens;

pub use accountability::{Accountability, Actor, AgentCap, AutonomyLevel};
pub use approval::ApprovalLevel;
pub use budget::{AgentUsage, Budget, BudgetOutcome, BudgetUse, next_reset};
pub use cluster::{PolicyBroadcast, RevocationCache};
pub use config::AuthConfig;
pub use error::{AuthError, Result};
pub use migrate::{STEPS as MIGRATION_STEPS, Step as MigrationStep, checksum, migrate};
pub use models::{
    ADMIN_ROLE_NAME, Agent, AgentStatus, AgentTokenInfo, AgentUpdate, ApiTokenInfo,
    BootstrapOutcome, CreatedAgentToken, CreatedApiToken, NewAgent, NewRole, NewUser,
    PUBLIC_ROLE_NAME, PermissionInput, Role, RoleUpdate, TokenPair, User, UserStatus, UserUpdate,
};
pub use password::{
    MAX_PASSWORD_LEN, MIN_PASSWORD_LEN, PasswordParams, PasswordService, normalize_email,
    validate_password,
};
pub use policy::{
    Action, ListenerHandle, NOTIFY_CHANNEL, PermissionRecord, PolicyEngine, PolicySnapshot,
    ResolvedPermission, intersect,
};
pub use scope::CapabilityScope;
pub use secret::SecretString;
pub use service::{
    AuthService, create_role_in, delete_role_in, permission_inputs_in, replace_permissions_in,
    role_for_update_in, update_role_in,
};
pub use session::{RefreshDecision, RefreshState, evaluate_refresh};
pub use sessions::bearer_from_header;
pub use throttle::{LoginLimiter, MemoryLoginThrottle, NoLimit, ThrottleConfig};
pub use tokens::{
    AGENT_TOKEN_PREFIX, API_TOKEN_PREFIX, AccessClaims, JwtCodec, MIN_JWT_SECRET_BYTES,
    REFRESH_TOKEN_PREFIX, is_api_token,
};
