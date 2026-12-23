//! How calls travel: a name, arguments and an answer as MessagePack.

use std::{future::Future, pin::Pin};

use contentera_core::database::{DatabaseError, Trouble};
use contentera_query::QueryError;
use serde::{Serialize, de::DeserializeOwned};

use crate::{LogError, SaveError};

pub(crate) type Answering<'a> = Pin<Box<dyn Future<Output = Result<Vec<u8>, Refused>> + Send + 'a>>;

/// Runs one call on a `T`. A call that ends the `T` takes it out.
pub(crate) type Handler<T> = for<'a> fn(&'a mut Option<T>, &'a [u8]) -> Answering<'a>;

/// A call by its name.
pub(crate) type Entry<T> = (&'static str, Handler<T>);

/// A call that did not run.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Refused {
    #[error("this copy does not know the call")]
    Unknown,
    #[error("unreadable: {0}")]
    Unreadable(String),
    #[error("what the call works on has ended")]
    Ended,
}

pub(crate) fn write<T: Serialize>(value: &T) -> Result<Vec<u8>, Refused> {
    rmp_serde::to_vec_named(value).map_err(|e| Refused::Unreadable(e.to_string()))
}

pub(crate) fn read<'a, T: serde::Deserialize<'a>>(body: &'a [u8]) -> Result<T, Refused> {
    rmp_serde::from_slice(body).map_err(|e| Refused::Unreadable(e.to_string()))
}

/// No answer came. Whether the call took effect is unknown.
#[derive(Debug, Clone)]
pub(crate) struct Lost {
    pub trouble: Trouble,
    pub message: String,
}

impl Lost {
    pub fn unavailable(message: impl Into<String>) -> Self {
        Lost {
            trouble: Trouble::Unavailable,
            message: message.into(),
        }
    }

    /// A mistake in the program, such as two versions that do not fit.
    pub fn broken(message: impl Into<String>) -> Self {
        Lost {
            trouble: Trouble::Other,
            message: message.into(),
        }
    }
}

impl From<Lost> for DatabaseError {
    fn from(l: Lost) -> Self {
        DatabaseError::new(l.trouble, format!("database service: {}", l.message))
    }
}

impl From<Lost> for contentera_core::Error {
    fn from(l: Lost) -> Self {
        contentera_core::Error::Database(l.into())
    }
}

impl From<Lost> for QueryError {
    fn from(l: Lost) -> Self {
        QueryError::Database(l.into())
    }
}

impl From<Lost> for LogError {
    fn from(l: Lost) -> Self {
        LogError::Database(l.into())
    }
}

impl From<Lost> for SaveError {
    fn from(l: Lost) -> Self {
        SaveError::Query(l.into())
    }
}

/// What a call answers: it can also say that no answer came.
pub(crate) trait Answer: DeserializeOwned {
    fn lost(why: Lost) -> Self;
}

impl<T: DeserializeOwned, E: DeserializeOwned + From<Lost>> Answer for Result<T, E> {
    fn lost(why: Lost) -> Self {
        Err(why.into())
    }
}
