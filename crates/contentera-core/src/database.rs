//! What went wrong in a database, in words that fit every database.

/// A failure of the database itself, as opposed to a request it refused.
/// It does not say which database, or with which driver it was reached.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, serde::Serialize, serde::Deserialize)]
#[error("{message}")]
pub struct DatabaseError {
    pub trouble: Trouble,
    /// For the log. It may name tables and columns, so it is not for clients.
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Trouble {
    /// The database cannot be reached or refuses new work right now: a lost
    /// connection, no free connection in time, a server that starts or
    /// stops. Trying again shortly may work.
    Unavailable,
    /// The statement ran longer than allowed and was cancelled; its
    /// transaction was rolled back.
    TooSlow,
    /// Somebody else held a lock for longer than the statement would wait.
    Locked,
    /// Anything else, normally a mistake in the program.
    Other,
}

impl DatabaseError {
    pub fn new(trouble: Trouble, message: impl Into<String>) -> Self {
        DatabaseError {
            trouble,
            message: message.into(),
        }
    }

    pub fn is_unavailable(&self) -> bool {
        self.trouble == Trouble::Unavailable
    }
}

/// The PostgreSQL driver's errors. Only the crates that contain the driver
/// turn this on.
#[cfg(feature = "postgres")]
mod postgres {
    use super::{DatabaseError, Trouble};
    use crate::Error;

    impl From<&sqlx::Error> for Trouble {
        fn from(e: &sqlx::Error) -> Self {
            match e {
                sqlx::Error::Io(_)
                | sqlx::Error::Tls(_)
                | sqlx::Error::PoolTimedOut
                | sqlx::Error::PoolClosed
                | sqlx::Error::WorkerCrashed => Trouble::Unavailable,
                sqlx::Error::Database(db) => match db.code().as_deref() {
                    // connection exception
                    Some(c) if c.starts_with("08") => Trouble::Unavailable,
                    // too many connections, admin shutdown, crash shutdown, cannot connect now
                    Some("53300" | "57P01" | "57P02" | "57P03") => Trouble::Unavailable,
                    // query_canceled: raised when `statement_timeout` expires.
                    Some("57014") => Trouble::TooSlow,
                    // lock_not_available: raised when `lock_timeout` expires.
                    Some("55P03") => Trouble::Locked,
                    _ => Trouble::Other,
                },
                _ => Trouble::Other,
            }
        }
    }

    impl From<sqlx::Error> for DatabaseError {
        fn from(e: sqlx::Error) -> Self {
            DatabaseError::new(Trouble::from(&e), e.to_string())
        }
    }

    impl From<sqlx::Error> for Error {
        fn from(err: sqlx::Error) -> Self {
            if let sqlx::Error::Database(db) = &err {
                match db.code().as_deref() {
                    Some("55P03") => return Error::Busy,
                    // unique_violation, duplicate_table, duplicate_column, duplicate_object
                    Some("23505" | "42P07" | "42701" | "42710") => {
                        return Error::Conflict(db.message().to_string());
                    }
                    _ => {}
                }
            }
            Error::Database(err.into())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_lost_connection_is_not_a_mistake_in_the_program() {
            let io = std::io::Error::from(std::io::ErrorKind::ConnectionReset);
            for e in [
                sqlx::Error::Io(io),
                sqlx::Error::PoolTimedOut,
                sqlx::Error::PoolClosed,
            ] {
                assert!(DatabaseError::from(e).is_unavailable());
            }
            let e = DatabaseError::from(sqlx::Error::RowNotFound);
            assert_eq!(e.trouble, Trouble::Other);
            assert!(!e.message.is_empty());
        }
    }
}
