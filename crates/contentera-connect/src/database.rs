//! What the rest of the server holds: our own databases, opened here or
//! reached through a Database Connect service.

use std::{
    collections::HashMap,
    sync::LazyLock,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use contentera_audit::{
    Activity, ActivityFilter, ActivityRecord, Page, Recorded, Revision, versions::DraftVersion,
};
use contentera_db::PoolSettings;
use contentera_flex::FlexStore;
use contentera_query::{Output, QueryError};
use contentera_schema::{ApplyOptions, Change, ChangeReport, SchemaSnapshot};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    Abilities, Connector, Health, LogError, PostgresConnector, ReadRequest, SaveError, SavePackage,
    Saved, SchemaService, Service, Signals,
    lead::{Duty, OpenLead},
    monitoring::{Connections, OpenPass},
    outbox::{OpenBatch, WaitingEvent},
    remote::client::{Held, Remote},
    session::OpenSession,
};

type Result<T, E = QueryError> = std::result::Result<T, E>;

/// Our own databases. Most of its calls are generated from those of
/// [`PostgresConnector`] (see `contentera-connect-macros`).
#[derive(Clone)]
pub enum Database {
    Here(PostgresConnector),
    There(Remote),
}

/// The transactions of a change set or of another change with several steps.
/// Dropping it undoes what was not committed.
pub enum Session {
    Here(Box<OpenSession>),
    There(Box<Held>),
}

/// The pass over the whole cluster, which one copy makes at a time. Nothing
/// of it is kept without [`Self::commit`].
pub enum MonitoringPass {
    Here(OpenPass),
    There(Box<Held>),
}

/// Holds a duty while it exists.
pub enum Lead {
    Here(OpenLead),
    There(Box<Held>),
}

/// The oldest waiting events. They are locked until the batch is dropped,
/// and stay in the outbox unless it is [`published`](Self::published).
pub struct EventBatch {
    pub events: Vec<WaitingEvent>,
    held: Batch,
}

enum Batch {
    Here(OpenBatch),
    There(Box<Held>),
}

impl From<PostgresConnector> for Database {
    fn from(c: PostgresConnector) -> Self {
        Database::Here(c)
    }
}

impl From<PgPool> for Database {
    fn from(pool: PgPool) -> Self {
        Database::new(pool)
    }
}

impl Database {
    pub fn new(pool: PgPool) -> Self {
        let here = Database::Here(PostgresConnector::new(pool));
        #[cfg(feature = "through-service")]
        let here = here.through_service(None);
        here
    }

    /// Open the main database. Fails when it does not answer in time.
    pub async fn connect(url: &str, settings: PoolSettings) -> contentera_core::Result<Self> {
        Ok(PostgresConnector::connect(url, settings).await?.into())
    }

    /// Reach the databases through a service. Fails when no copy of it
    /// answers within `bound`, or none can reach the main database.
    pub async fn dial(service: Service, bound: Duration) -> contentera_core::Result<Self> {
        let until = Instant::now() + bound;
        let db = Database::There(Remote::dial(service, bound).await?);
        loop {
            match db.health().await {
                Ok(_) => return Ok(db),
                Err(e) if Instant::now() >= until => return Err(e.into()),
                Err(e) => tracing::warn!(error = %e, "database not reachable yet; retrying"),
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    /// Whether another process has the databases.
    pub fn is_remote(&self) -> bool {
        matches!(self, Database::There(_))
    }

    /// Create or update the tables of the main database. The process that
    /// has the database does it.
    pub async fn migrate(&self) -> contentera_core::Result<()> {
        match self {
            Database::Here(on) => on.migrate().await,
            Database::There(_) => Ok(()),
        }
    }

    /// Give every connection back. No new one is handed out from the moment
    /// this is called; the future ends when the last one is back.
    pub fn close(&self) -> impl Future<Output = ()> + '_ {
        let closing = match self {
            Database::Here(on) => Some(on.close()),
            Database::There(_) => None,
        };
        async move {
            if let Some(closing) = closing {
                closing.await;
            }
        }
    }

    pub fn is_closed(&self) -> bool {
        matches!(self, Database::Here(on) if on.is_closed())
    }

    /// Serve flex and hybrid collections from `flex`. A service brings its
    /// own.
    pub fn with_flex(self, flex: Option<FlexStore>) -> Self {
        match self {
            Database::Here(on) => Database::Here(on.with_flex(flex)),
            // The service that a test runs has no such store.
            #[cfg(feature = "through-service")]
            Database::There(on) if flex.is_some() => {
                Database::Here(PostgresConnector::new(on.pool().clone()).with_flex(flex))
            }
            there => there,
        }
    }

    /// Whether the database for flex collections answers; `None` without one.
    pub fn flex_available(&self) -> Option<bool> {
        match self {
            Database::Here(on) => on.flex.as_ref().map(FlexStore::is_available),
            Database::There(on) => on.flex_available(),
        }
    }

    /// For tests that look at the tables.
    pub fn pool(&self) -> &PgPool {
        match self {
            Database::Here(on) => on.pool(),
            #[cfg(feature = "through-service")]
            Database::There(on) => on.pool(),
            #[cfg(not(feature = "through-service"))]
            Database::There(_) => panic!("the database is in another process"),
        }
    }

    /// The connections that this process has open to the main database.
    pub fn connections(&self) -> Connections {
        match self {
            Database::Here(on) => on.connections(),
            Database::There(_) => Connections {
                open: 0,
                used: 0,
                max: 0,
            },
        }
    }

    /// Replay the flex part of committed hybrid writes whose flex commit was
    /// lost (ADR-023); returns how many items were repaired.
    pub async fn repair(&self, schema: &SchemaSnapshot) -> Result<u64> {
        match self {
            Database::Here(on) => on.repair(schema).await,
            Database::There(on) => on.ask("repair", &(schema.version,)).await,
        }
    }

    pub fn log(&self) -> ActivityLog {
        ActivityLog::new(self.clone())
    }

    /// Open the transactions of a change set.
    pub async fn session(&self) -> Result<Session> {
        Ok(match self {
            Database::Here(on) => Session::Here(Box::new(on.open_session().await?)),
            Database::There(on) => {
                let ((), held) = on.hold::<_, _, QueryError>("session", &()).await?;
                Session::There(held)
            }
        })
    }

    /// Begin the pass over the whole cluster. `None` while another copy
    /// makes it.
    pub async fn monitoring_pass(&self) -> Result<Option<MonitoringPass>> {
        Ok(match self {
            Database::Here(on) => on.open_monitoring_pass().await?.map(MonitoringPass::Here),
            Database::There(on) => {
                let (mine, held) = on
                    .hold::<_, bool, QueryError>("monitoring_pass", &())
                    .await?;
                mine.then_some(MonitoringPass::There(held))
            }
        })
    }

    /// Take over `duty`; `None` while another copy has it.
    pub async fn try_lead(&self, duty: Duty) -> Result<Option<Lead>> {
        Ok(match self {
            Database::Here(on) => on.open_lead(duty).await?.map(Lead::Here),
            Database::There(on) => {
                let (got, held) = on.hold::<_, bool, QueryError>("try_lead", &(duty,)).await?;
                got.then_some(Lead::There(held))
            }
        })
    }

    /// The oldest `limit` events that wait.
    pub async fn waiting_events(&self, limit: i64) -> Result<EventBatch> {
        Ok(match self {
            Database::Here(on) => {
                let mut batch = on.open_waiting_events(limit).await?;
                EventBatch {
                    events: std::mem::take(&mut batch.events),
                    held: Batch::Here(batch),
                }
            }
            Database::There(on) => {
                let (events, held) = on
                    .hold::<_, Vec<WaitingEvent>, QueryError>("waiting_events", &(limit,))
                    .await?;
                EventBatch {
                    events,
                    held: Batch::There(held),
                }
            }
        })
    }

    /// Hears every new or changed change set; the text is its id.
    pub async fn review_signals(&self) -> Result<Signals> {
        self.signals(crate::change_sets::REVIEW).await
    }

    /// Hears when there is something to deliver.
    pub async fn delivery_signals(&self) -> Result<Signals> {
        self.signals(crate::omni::WAKE).await
    }

    /// Hears every change of the permissions, whoever made it.
    pub async fn permission_signals(&self) -> Result<Signals> {
        self.signals(crate::accounts::roles::CHANGED).await
    }

    /// Apply a schema change where the databases are.
    pub(crate) async fn apply_there(
        &self,
        change: &Change,
        opts: ApplyOptions,
        note: Option<&crate::SchemaNote>,
    ) -> Option<contentera_core::Result<ChangeReport>> {
        match self {
            Database::Here(_) => None,
            Database::There(on) => Some(on.call("apply", &(change, opts, note)).await),
        }
    }
}

#[async_trait]
impl Connector for Database {
    fn abilities(&self) -> &Abilities {
        static ALL: LazyLock<Abilities> = LazyLock::new(Abilities::all);
        &ALL
    }

    async fn health(&self) -> Result<Health> {
        match self {
            Database::Here(on) => on.health().await,
            Database::There(on) => on.ask("health", &()).await,
        }
    }

    async fn read(&self, schema: &SchemaSnapshot, request: ReadRequest) -> Result<Output> {
        match self {
            Database::Here(on) => on.read(schema, request).await,
            Database::There(on) => on.ask("read", &(schema.version, request)).await,
        }
    }

    async fn pending(
        &self,
        collection: &str,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, DraftVersion>, LogError> {
        match self {
            Database::Here(on) => on.pending(collection, ids).await,
            Database::There(on) => on.ask("pending", &(collection, ids)).await,
        }
    }

    async fn save(
        &self,
        schema: &SchemaSnapshot,
        package: SavePackage,
    ) -> Result<Saved, SaveError> {
        match self {
            Database::Here(on) => on.save(schema, package).await,
            Database::There(on) => on.call("save", &(schema.version, package)).await,
        }
    }
}

impl Session {
    /// Apply a schema change of the change set.
    pub async fn change_schema(
        &mut self,
        service: &SchemaService,
        change: &Change,
        opts: ApplyOptions,
    ) -> contentera_core::Result<ChangeReport> {
        match self {
            Session::Here(on) => on.change_schema(service, change, opts).await,
            Session::There(on) => on.call("change_schema", &(change, opts)).await,
        }
    }
}

impl Lead {
    /// Whether the duty is still ours: the database may have restarted or
    /// closed the connection.
    pub async fn still_held(&mut self) -> bool {
        match self {
            Lead::Here(on) => on.still_held().await,
            Lead::There(on) => on
                .call::<_, Result<bool>>("still_held", &())
                .await
                .unwrap_or(false),
        }
    }
}

impl EventBatch {
    /// Remove the events from the outbox.
    pub async fn published(self) -> Result<()> {
        match self.held {
            Batch::Here(on) => on.published().await,
            Batch::There(mut on) => on.call("published", &()).await,
        }
    }
}

/// Writes and reads the activity log and revisions. Cheap to clone.
#[derive(Clone)]
pub struct ActivityLog(Database);

impl ActivityLog {
    pub fn new(db: impl Into<Database>) -> Self {
        ActivityLog(db.into())
    }

    /// Append an activity that belongs to no other change.
    pub async fn append(&self, activity: ActivityRecord) -> Result<Recorded, LogError> {
        self.0.append_activity(activity).await
    }

    /// Activities matching `filter`, newest first, and the total when asked.
    pub async fn list_activity(
        &self,
        filter: &ActivityFilter,
        page: Page,
    ) -> Result<(Vec<Activity>, Option<i64>), LogError> {
        self.0.list_activity(filter, page).await
    }

    /// Revisions of one item, newest first, and the total when asked.
    pub async fn list_revisions(
        &self,
        collection: &str,
        item_key: &str,
        page: Page,
    ) -> Result<(Vec<Revision>, Option<i64>), LogError> {
        self.0.list_revisions(collection, item_key, page).await
    }

    /// One revision by id.
    pub async fn get_revision(&self, id: i64) -> Result<Option<Revision>, LogError> {
        self.0.get_revision(id).await
    }
}
