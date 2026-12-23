//! The outbox of change events (ADR-028). A trigger of the activity log fills
//! it inside the writing transaction; whoever relays the events empties it.

use contentera_connect_macros::served;
use std::time::Duration;

use contentera_query::QueryError;
use serde_json::Value;
use sqlx::{FromRow, Postgres, Transaction};

use crate::PostgresConnector;

type Result<T> = std::result::Result<T, QueryError>;

/// An event that waits to be published.
#[derive(Debug, Clone, PartialEq, FromRow, serde::Serialize, serde::Deserialize)]
pub struct WaitingEvent {
    pub id: i64,
    pub subject: String,
    pub payload: Value,
}

/// The oldest waiting events. They keep waiting unless [`Self::published`] is
/// called.
pub(crate) struct OpenBatch {
    pub events: Vec<WaitingEvent>,
    ids: Vec<i64>,
    tx: Transaction<'static, Postgres>,
}

#[served(Database)]
impl PostgresConnector {
    /// Start to fill the outbox. It stays on until an operator turns it off
    /// (`UPDATE ochna_event_settings SET enabled = false`).
    pub async fn collect_events(&self) -> Result<()> {
        sqlx::query("UPDATE ochna_event_settings SET enabled = true WHERE NOT enabled")
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Up to `limit` events, oldest first.
    pub(crate) async fn open_waiting_events(&self, limit: i64) -> Result<OpenBatch> {
        let mut tx = self.pool.begin().await?;
        // `FOR UPDATE` without `SKIP LOCKED`: a pass that overlaps with the
        // previous leader's waits instead of overtaking its rows.
        let events = sqlx::query_as(
            "SELECT id, subject, payload FROM ochna_event_outbox \
             ORDER BY id LIMIT $1 FOR UPDATE",
        )
        .bind(limit)
        .fetch_all(&mut *tx)
        .await?;
        let ids = events.iter().map(|e: &WaitingEvent| e.id).collect();
        Ok(OpenBatch { events, ids, tx })
    }

    /// Drop events that nobody published for this long.
    pub async fn purge_events(&self, older_than: Duration) -> Result<u64> {
        let done = sqlx::query(
            "DELETE FROM ochna_event_outbox WHERE created_at < now() - make_interval(secs => $1)",
        )
        .bind(older_than.as_secs_f64())
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected())
    }
}

impl OpenBatch {
    /// Take the events out of the outbox.
    pub async fn published(mut self) -> Result<()> {
        sqlx::query("DELETE FROM ochna_event_outbox WHERE id = ANY($1)")
            .bind(self.ids)
            .execute(&mut *self.tx)
            .await?;
        self.tx.commit().await?;
        Ok(())
    }
}
