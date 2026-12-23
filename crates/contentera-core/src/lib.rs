//! Shared foundation for all Contentera crates: configuration, the error type and
//! the dynamic [`Value`] type used for record data and field defaults.

pub mod config;
pub mod database;
pub mod error;
pub mod settings;
pub mod twice;
pub mod value;

pub use config::Config;
pub use database::{DatabaseError, Trouble};
pub use error::{Error, Result};
pub use value::Value;
