//! What omnichannel publishing (ADR-014) stores: channels, posts and their
//! deliveries, clicks and the platforms' numbers. Who may approve, what fits a platform and when to try again is
//! decided by `contentera-omni`.

mod channels;
mod clicks;
mod numbers;
mod posts;
mod queue;
mod readings;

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
    PostgresConnector, Session, Signals,
    migrations::{Migrations, Step},
};

type Result<T> = std::result::Result<T, QueryError>;

/// The channel that wakes the workers.
const WAKE: &str = "contentera_omni";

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

impl PostgresConnector {
    /// Apply all pending steps; returns the names applied by this call.
    pub async fn migrate_omni(&self) -> contentera_core::Result<Vec<&'static str>> {
        MIGRATIONS.run(&self.pool).await
    }

    /// Hears when there is something to deliver.
    pub async fn delivery_signals(&self) -> Result<Signals> {
        self.signals(WAKE).await
    }
}

impl Session {
    /// Wake the workers once this session commits.
    pub async fn signal_deliveries(&mut self) -> Result<()> {
        sqlx::query("SELECT pg_notify($1, 'wake')")
            .bind(WAKE)
            .execute(self.conn())
            .await?;
        Ok(())
    }
}
