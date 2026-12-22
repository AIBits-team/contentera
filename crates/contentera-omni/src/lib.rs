//! Omnichannel publishing for Contentera (ADR-014): publish one post to
//! multiple channels with approvals, retries
//! and rate limits.
//!
//! * [`Omni`] is the engine: channels (connected accounts with encrypted
//!   credentials, [`vault`]), posts (content + targets, approved by someone
//!   with the publish ability, [`authz`]) and deliveries (one row per post
//!   and channel, a state machine claimed with `FOR UPDATE SKIP LOCKED`).
//! * [`Channel`] is the adapter contract; [`adapters`] implements the eight channel kinds.
//! * [`Omni::tick`] / [`Omni::spawn_worker`] run the scheduler.
//! * With the `test-support` feature, [`testing`] has faithful mock servers of
//!   the platforms with fault injection.
//!
//! The crate has no dependency on `contentera-server`: the server mounts it (routes
//! and a background worker), and a separate service role can run
//! [`Omni::spawn_worker`] alone later (ADR-004).

pub mod adapters;
pub mod authz;
pub mod backoff;
pub mod channel;
mod clicks;
pub use clicks::{Visit, is_robot};
mod analytics;
mod collector;
pub mod config;
pub mod error;
pub mod http;
pub mod metrics;
mod migrate;
pub mod model;
mod secret_ref;
mod service;
pub mod urlcheck;
pub mod vault;
mod worker;

#[cfg(feature = "test-support")]
pub mod testing;

pub use analytics::{CSV_COLUMNS, GroupBy, SummaryQuery};
pub use authz::{ANALYTICS, Access, CHANNELS, POSTS, PUBLISH};
pub use channel::{
    AccountInfo, Capabilities, Channel, ChannelError, ErrorClass, Kind, Media, PublishRequest,
    Published, Transport,
};
pub use config::{OmniConfig, OmniSettings};
pub use error::{OmniError, Result};
pub use metrics::{Metric, MetricValue, MetricsSupport, PostMetrics};
pub use migrate::{STEPS as MIGRATION_STEPS, Step as MigrationStep, checksum, migrate};
pub use model::*;
pub use secret_ref::{canonical_destination, consumer};
pub use service::{Omni, actions};
pub use vault::{ChannelSecrets, Vault};
pub use worker::WorkerHandle;
