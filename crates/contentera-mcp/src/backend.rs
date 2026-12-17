//! The seam between this crate and the server. The trait itself lives in
//! `contentera-capability` ([`contentera_capability::Host`]); `Backend` is
//! its name here. `contentera-server` implements it on top of its `Enforcer`,
//! so an MCP tool call goes through exactly the same permission resolution,
//! scope building and SQL compilation as a REST request. This crate contains
//! no authorisation logic.

pub use contentera_capability::{Host as Backend, ReadParams, Reads, ToolError};
