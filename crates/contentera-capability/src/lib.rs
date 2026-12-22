//! The capability framework of Contentera (ADR-020).
//!
//! A *capability* is one thing an agent can do (search articles, add a
//! field, propose a change set). A *provider* is the code of one element that
//! declares its capabilities and runs them ([`CapabilityProvider`]). The
//! [`CapabilityRegistry`] collects providers, derives and caches the
//! catalogue each caller may see, searches it, and runs a capability the same
//! way every time; `contentera-mcp` renders it as MCP tools.
//!
//! The rules:
//!
//! * Reads go through the enforcement point ([`Reads`], implemented by
//!   `contentera-server` on its `Enforcer`).
//! * Writes never run directly: a provider returns change set operations
//!   ([`Outcome::Propose`]) and the registry hands them to the change set
//!   service ([`Host::propose`]), which plans, decides and applies them.
//! * No permission logic here: what a caller may see and do is what REST
//!   would allow it.

pub mod args;
pub mod describe;
mod error;
mod host;
mod provider;
pub mod providers;
mod registry;
pub mod shape;
mod spec;
pub mod toolsets;
pub mod validate;

pub use error::ToolError;
pub use host::{Access, Host, InvokeRecord, JobRequest, JobState, JobStatus, ReadParams, Reads};
pub use provider::{CallerView, CapabilityProvider, InvokeCx, JobOutcome, Outcome};
pub use registry::{
    CapabilityRegistry, Catalogue, Filters, Hit, Invoked, Visible, job_change_set_id,
};
pub use shape::Limits;
pub use spec::{
    CapabilityName, CapabilitySpec, Effect, MAX_NAME_LEN, Requirement, RiskHint, Stability, VERBS,
};
pub use toolsets::Toolset;
