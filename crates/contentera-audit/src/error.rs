//! Errors of the audit crate.

use thiserror::Error;

/// A caller passed something the log cannot store (bad action name, ...).
#[derive(Debug, Error)]
#[error("invalid audit record: {0}")]
pub struct InvalidRecord(pub String);

pub type Result<T, E = InvalidRecord> = std::result::Result<T, E>;
