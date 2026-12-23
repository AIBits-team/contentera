//! Work that only one copy of the server does at a time.

use std::time::Duration;

use contentera_query::QueryError;
use sqlx::PgConnection;

use crate::PostgresConnector;

/// The longest a look at the lead may take before it counts as lost.
const CHECK_BOUND: Duration = Duration::from_secs(5);

/// What there is one leader for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Duty {
    /// Scheduled publishing.
    Scheduler,
    /// Publishing the change events.
    EventRelay,
    /// Backups.
    Backups,
}

impl Duty {
    /// The key of the advisory lock. Copies of different versions compete for
    /// the same one, so it never changes.
    fn key(self) -> i64 {
        i64::from_be_bytes(match self {
            Duty::Scheduler => *b"ochnasch",
            Duty::EventRelay => *b"ochnarly",
            Duty::Backups => *b"ochnabkp",
        })
    }
}

/// The lead of one duty, held by a database connection of its own: it ends
/// when this is dropped or the connection breaks.
pub struct OpenLead(PgConnection);

impl PostgresConnector {
    /// Take the lead. `None` when another copy has it.
    pub(crate) async fn open_lead(&self, duty: Duty) -> Result<Option<OpenLead>, QueryError> {
        let mut conn = self.pool.acquire().await?;
        let got: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(duty.key())
            .fetch_one(&mut *conn)
            .await?;
        // A connection that holds the lock never goes back to the pool.
        Ok(got.then(|| OpenLead(conn.detach())))
    }
}

impl OpenLead {
    /// Whether the connection still answers, and with it the lead is ours.
    pub async fn still_held(&mut self) -> bool {
        let check = sqlx::query("SELECT 1").execute(&mut self.0);
        matches!(tokio::time::timeout(CHECK_BOUND, check).await, Ok(Ok(_)))
    }
}
