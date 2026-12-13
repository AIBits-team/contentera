//! Errors. The data-path functions return [`contentera_query::QueryError`] so that
//! adapters can map flex and typed collections with the same code; registry
//! management and connection failures use it too (`InvalidOperation`,
//! `Conflict`, `UnknownCollection`, ...).

pub use contentera_query::{QueryError, Result};
