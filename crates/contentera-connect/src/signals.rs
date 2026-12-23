//! Signals that the copies of the server send each other through the main
//! database.

use std::time::Duration;

use contentera_query::QueryError;
use sqlx::postgres::PgListener;

use crate::PostgresConnector;

/// Hears one channel, on a connection of its own.
pub struct Signals(PgListener);

impl PostgresConnector {
    pub(crate) async fn signals(&self, channel: &str) -> Result<Signals, QueryError> {
        let mut listener = PgListener::connect_with(&self.pool).await?;
        listener.listen(channel).await?;
        Ok(Signals(listener))
    }
}

impl Signals {
    /// Wait for the next signal and return its text. `None` when the
    /// connection was lost, so signals may have been missed.
    pub async fn next_text(&mut self) -> Option<String> {
        let signal = self.0.try_recv().await.ok()??;
        Some(signal.payload().to_string())
    }

    /// Wait for the next signal. Also returns after a lost connection came
    /// back, because signals may have been missed meanwhile. `false` when the
    /// database is being closed: the connection must be given back, or
    /// closing would wait for it forever.
    pub async fn next(&mut self) -> bool {
        loop {
            match self.0.try_recv().await {
                Ok(_) => return true,
                Err(sqlx::Error::PoolClosed) => return false,
                Err(e) => {
                    tracing::warn!(error = %e, "waiting for signals failed; retrying");
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }
}
