//! What omnichannel publishing (ADR-014) stores: channels, posts and their
//! deliveries, clicks and the platforms' numbers. Who may approve, what fits a platform and when to try again is
//! decided by `contentera-omni`.

use contentera_connect_macros::served;
pub(crate) mod channels;
pub(crate) mod clicks;
pub(crate) mod numbers;
pub(crate) mod posts;
pub(crate) mod queue;
pub(crate) mod readings;

use contentera_query::QueryError;

pub use channels::{ChannelRecord, ChannelSecretRow, ChannelTarget, ChannelWrite, NewChannelRow};
pub use numbers::{
    GroupBy, LatestNumber, MeasuredChannel, MeasuredDelivery, PastNumber, SummaryFilter, SummaryRow,
};
pub use posts::{
    AttemptRecord, DeliveryFilter, DeliveryRecord, NewDeliveryRow, NewPostRow, PostChange,
    PostFilter, PostRecord, Requeue, TrackedLink,
};
pub use queue::{
    AttemptEnd, Bucket, CountedFailure, DeliveryContent, DueDelivery, Lease, LostDelivery,
    StartedDelivery,
};
pub use readings::{DueChannel, DueReading, Reading, ReadingState};

use crate::{
    PostgresConnector,
    migrations::{Migrations, Step},
    session::OpenSession,
};

type Result<T> = std::result::Result<T, QueryError>;

/// The channel that wakes the workers.
pub(crate) const WAKE: &str = "contentera_omni";

const MIGRATIONS: Migrations = Migrations {
    what: "omni",
    table: "ochna_omni_migrations",
    lock: 0x6f63_686e_616f_6d6e, // 'ochnaomn'
    steps: STEPS,
};

/// All steps, in order. Never edit a released step: append a new one.
pub const STEPS: &[Step] = &[
    Step {
        name: "0001_omni",
        sql: include_str!("../../migrations/omni/0001_omni.sql"),
    },
    Step {
        name: "0002_publishing_channels",
        sql: include_str!("../../migrations/omni/0002_publishing_channels.sql"),
    },
    Step {
        name: "0003_custom_http",
        sql: include_str!("../../migrations/omni/0003_custom_http.sql"),
    },
    Step {
        name: "0004_clicks",
        sql: include_str!("../../migrations/omni/0004_clicks.sql"),
    },
    Step {
        name: "0005_metrics",
        sql: include_str!("../../migrations/omni/0005_metrics.sql"),
    },
    Step {
        name: "0006_click_days",
        sql: include_str!("../../migrations/omni/0006_click_days.sql"),
    },
];

#[served(Database)]
impl PostgresConnector {
    /// Apply all pending steps; returns the names applied by this call.
    pub async fn migrate_omni(&self) -> contentera_core::Result<Vec<String>> {
        let applied = MIGRATIONS.run(&self.pool).await?;
        Ok(applied.into_iter().map(String::from).collect())
    }
}

#[served(Session)]
impl OpenSession {
    /// Wake the workers once this session commits.
    pub async fn signal_deliveries(&mut self) -> Result<()> {
        sqlx::query("SELECT pg_notify($1, 'wake')")
            .bind(WAKE)
            .execute(self.conn())
            .await?;
        Ok(())
    }
}
