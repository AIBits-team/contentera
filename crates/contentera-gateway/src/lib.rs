//! The gateway in front of split service roles (ADR-004, ADR-028, ADR-029).
//!
//! The crate is in two layers. The core (every module but `engine_pingora`)
//! decides: which pool serves a path ([`routing`]), which nodes are in
//! rotation ([`health`]), which of them may serve a request given its schema
//! version ([`pinning`]), which one gets it ([`balancer`]), and whether a
//! failed attempt is repeated ([`retry`]); [`gateway::Gateway`] ties them
//! together and answers the gateway's own `/health`, `/ready` and `/metrics`.
//! It knows nothing about sockets or proxy engines and is tested without one.
//! The engine moves bytes and asks the core at each step.

pub mod balancer;
pub mod config;
pub mod engine_pingora;
pub mod gateway;
pub mod health;
pub mod pinning;
pub mod retry;
pub mod routing;
pub mod upstream;

pub use balancer::{Balancer, Candidate, P2c, RequestInfo};
pub use config::GatewayConfig;
pub use gateway::{Gateway, InFlight, LocalResponse, Selected};
pub use retry::{Attempt, Failure, RetryPolicy};
pub use upstream::{Health, Upstream};
