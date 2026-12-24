//! The Contentera HTTP server as a library, so integration tests can run several
//! in-process nodes against one database.
//!
//! Layout: [`routes`] are thin REST handlers, [`enforce`] is the single point
//! where permissions meet `contentera-query` (ADR-003), [`extract`] authenticates
//! requests, [`openapi`] renders the live API description.

pub mod admin_site;
pub mod ai;
pub mod audit;
pub mod backups;
pub mod budget;
pub mod changesets;
mod client_ip;
pub mod cluster;
pub mod config;
pub mod connect;
pub mod enforce;
pub mod error;
pub mod events;
pub mod ext_ops;
pub mod extract;
pub mod graphql;
pub mod idempotency;
pub mod jobs;
pub mod leader;
pub mod mcp;
pub mod metrics;
pub mod monitor;
pub mod openapi;
pub mod persisted;
pub mod routes;
pub mod settings;
pub mod state;
pub mod valkey;

use std::time::Duration;

use axum::Router;
use contentera_auth::{AuthService, ListenerHandle};
use contentera_connect::{
    Database, Duty, FlexRuntime, Host, PoolSettings, PostgresConnector, SchemaService,
    schema::sync::{self, SyncConfig, SyncTasks},
};
use contentera_core::{Config, Error, Result};

pub use config::{
    AdminBootstrap, CorsPolicy, McpDatabase, SchedulerOptions, ServerOptions, ServiceRole,
};
pub use idempotency::IdempotencyOptions;
pub use state::AppState;

/// Fallback reload interval of the permission policy (changes normally arrive
/// through `NOTIFY` within milliseconds).
const POLICY_FALLBACK_POLL: Duration = Duration::from_secs(30);
/// How often expired refresh tokens are deleted.
const TOKEN_PURGE_INTERVAL: Duration = Duration::from_secs(3600);

fn auth_err(e: contentera_auth::AuthError) -> Error {
    match e {
        contentera_auth::AuthError::Database(e) => Error::Database(e),
        other => Error::Config(other.to_string()),
    }
}

/// How long the server keeps serving requests that are already in flight after
/// SIGTERM/SIGINT before it exits anyway (`CONTENTERA_SHUTDOWN_GRACE_SECS`).
pub const DEFAULT_SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

/// Run `serve` (a server whose graceful shutdown is wired to the same event as
/// `signalled`), but stop waiting for it `grace` after `signalled` fires: a
/// request that never finishes must not keep the process alive forever.
/// `None`: the grace period ran out.
pub async fn with_shutdown_deadline<T>(
    serve: impl std::future::Future<Output = T>,
    signalled: impl std::future::Future<Output = ()>,
    grace: Duration,
) -> Option<T> {
    tokio::pin!(serve);
    tokio::select! {
        r = &mut serve => Some(r),
        () = async { signalled.await; tokio::time::sleep(grace).await } => None,
    }
}

/// The pool settings of a node: the `mcp` and `agent` roles have their own
/// size and statement timeout (`CONTENTERA_MCP_DB_*`), every other role the
/// general ones (`CONTENTERA_DB_*`).
pub fn pool_settings(cfg: &Config, opts: &ServerOptions) -> PoolSettings {
    let mut s = PoolSettings {
        max_connections: cfg.db_max_connections,
        acquire_timeout: cfg.db_acquire_timeout,
        connect_wait: cfg.db_connect_wait,
        statement_timeout: Duration::ZERO,
    };
    if opts.role.agent_pool() {
        s.max_connections = opts.mcp_db.max_connections;
        s.statement_timeout = opts.mcp_db.statement_timeout;
    }
    s
}

/// Serve `router` on `listener` until `stop` turns true, then stop accepting
/// connections and finish the requests in flight (the caller bounds that
/// with [`with_shutdown_deadline`]). Used by the binary and by tests that run
/// nodes on real ports.
pub async fn serve(
    listener: tokio::net::TcpListener,
    router: Router,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> std::io::Result<()> {
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = stop.wait_for(|stop| *stop).await;
    })
    .await
}

/// See [`Node::drain_handle`].
#[derive(Clone)]
pub struct DrainHandle(AppState);

impl DrainHandle {
    pub fn drain(&self) {
        self.0.start_draining();
    }
}

/// What [`Node::shutdown`] managed before its deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShutdownReport {
    /// Every background task stopped in time (the omni worker finished its
    /// pass instead of being aborted).
    pub tasks_stopped: bool,
    /// Every connection came back and the pools are closed. `false`: some
    /// connection was still out at the deadline (a request abandoned after
    /// the grace period), and the process exits without waiting for it.
    pub pools_closed: bool,
}

/// A background task of the node (the refresh token purge, the scheduler);
/// aborted when dropped.
struct Task(Option<tokio::task::JoinHandle<()>>);

impl Task {
    /// Abort the task and wait until it is gone (and its connection, if it
    /// held one, is back in the pool).
    async fn stop(mut self) {
        if let Some(t) = self.0.take() {
            t.abort();
            let _ = t.await;
        }
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        if let Some(t) = &self.0 {
            t.abort();
        }
    }
}

/// A running node: schema service + auth + background tasks + HTTP router.
/// Dropping it stops the background tasks.
pub struct Node {
    pub service: SchemaService,
    pub auth: AuthService,
    /// The change set service of this node (tests use it directly to set an
    /// author's autonomy level, which the REST layer takes from the account).
    pub changesets: contentera_changeset::ChangeSetService,
    /// The omnichannel publishing engine, when configured.
    pub omni: Option<contentera_omni::Omni>,
    pub router: Router,
    /// This node's enforcement point (tests drive the scheduler through it).
    pub enforcer: enforce::Enforcer,
    state: AppState,
    /// Database Connect for the other nodes, on a `connect` node: whoever
    /// runs the node takes it and serves it.
    pub connect: Option<connect::Listening>,
    _scheduler: Task,
    _sync: SyncTasks,
    _policy: ListenerHandle,
    _purge: Task,
    _idempotency_purge: Task,
    _hybrid_repair: Task,
    _relay: Task,
    _jobs: Task,
    _monitor: Task,
    _backups: Task,
    _schema_events: Task,
    _policy_announcements: Option<cluster::PolicyListener>,
    _omni_worker: Option<contentera_omni::WorkerHandle>,
}

impl Node {
    /// Connect, run all migrations, load the snapshot and the policy, create
    /// the first administrator if configured, start the listeners and build
    /// the router.
    ///
    /// An `mcp` node gets its own pool size and `statement_timeout`
    /// ([`pool_settings`]); its migrations run first on a separate connection
    /// without that timeout, so a migration (or waiting for another node's)
    /// is never cancelled by it.
    pub async fn start(cfg: &Config, opts: ServerOptions) -> Result<Node> {
        let settings = pool_settings(cfg, &opts);
        let sync = SyncConfig {
            debounce: cfg.sync_debounce,
            poll_interval: cfg.sync_poll_interval,
            lease: cfg.schema_lease,
        };
        let agents = |s: PoolSettings| PoolSettings {
            max_connections: opts.mcp_db.max_connections,
            statement_timeout: opts.mcp_db.statement_timeout,
            ..s
        };
        let agents = opts
            .connect
            .serve
            .as_ref()
            .map(|_| PostgresConnector::lazy(&cfg.database_url, agents(settings)))
            .transpose()?;
        if let Some(service) = opts.connect.service.clone() {
            let db = Database::dial(service, cfg.db_connect_wait).await?;
            return Node::start_with(db, None, cfg.node_id.clone(), sync, opts).await;
        }
        if cfg.database_url.is_empty() {
            return Err(Error::Config("DATABASE_URL is required".into()));
        }
        if !settings.statement_timeout.is_zero() {
            let boot = Database::connect(
                &cfg.database_url,
                PoolSettings {
                    max_connections: 1,
                    statement_timeout: std::time::Duration::ZERO,
                    ..settings
                },
            )
            .await?;
            let migrated = boot.migrate().await;
            boot.close().await;
            migrated?;
        }
        let db = Database::connect(&cfg.database_url, settings).await?;
        Node::start_with(db, agents, cfg.node_id.clone(), sync, opts).await
    }

    /// Like [`Node::start`] on an open database (used by tests).
    pub async fn start_on(
        db: impl Into<Database>,
        node_id: String,
        sync_cfg: SyncConfig,
        opts: ServerOptions,
    ) -> Result<Node> {
        let db = db.into();
        #[cfg(feature = "through-service")]
        let db = db.through_service(opts.flex.clone());
        Node::start_with(db, None, node_id, sync_cfg, opts).await
    }

    /// `agents`: the main database for the agents of other nodes, when this
    /// node serves it to them.
    async fn start_with(
        db: Database,
        agents: Option<PostgresConnector>,
        node_id: String,
        sync_cfg: SyncConfig,
        opts: ServerOptions,
    ) -> Result<Node> {
        let role = opts.role;
        let maintenance = role.runs_maintenance();
        db.migrate().await?;
        let mut service = SchemaService::start(db.clone(), node_id)
            .await?
            .with_lease(sync_cfg.lease);
        // The flex database is opened only when configured, by the node that
        // has the main database. It starts even when that is down (flex
        // requests answer 503 until it is back).
        if let Some(cfg) = opts.flex.as_ref().filter(|_| !db.is_remote()) {
            let flex = FlexRuntime::connect(cfg, &service).await?;
            service = service.with_flex(flex);
        }
        let db = service.db();
        let connect = match &opts.connect.serve {
            Some(serve) => {
                let agents = match agents {
                    Some(agents) => agents,
                    None => PostgresConnector::new(db.pool().clone()),
                };
                let host = Host::new(service.clone(), agents, serve.token.clone())?;
                Some(connect::Listening::bind(host, serve).await?)
            }
            None => None,
        };
        let valkey = match &opts.valkey {
            Some(settings) => Some(std::sync::Arc::new(valkey::Valkey::connect(settings)?)),
            None => None,
        };
        let mut auth = AuthService::init(db.clone(), opts.auth.clone())
            .await
            .map_err(auth_err)?;
        // Valkey shares the login throttle, the revoked sessions and the
        // permission change announcements between the nodes (ADR-028).
        let policy_announcements = match &valkey {
            Some(v) => {
                if let Some(cfg) = opts.auth.ip_throttle() {
                    auth = auth.with_ip_limiter(std::sync::Arc::new(
                        cluster::ValkeyLoginThrottle::new(v.clone(), cfg).scoped("login-ip"),
                    ));
                }
                auth = auth
                    .with_limiter(std::sync::Arc::new(cluster::ValkeyLoginThrottle::new(
                        v.clone(),
                        opts.auth.throttle.clone(),
                    )))
                    .with_revocations(std::sync::Arc::new(cluster::ValkeyRevocations(v.clone())))
                    .with_policy_broadcast(std::sync::Arc::new(cluster::ValkeyPolicyBroadcast(
                        v.clone(),
                    )));
                Some(cluster::spawn_policy_listener(v.clone(), auth.clone())?)
            }
            None => None,
        };
        let policy = auth
            .policy()
            .start_listener(auth.db(), POLICY_FALLBACK_POLL)
            .await
            .map_err(auth_err)?;
        // The first administrator is created by a node that serves the
        // login and the admin API.
        if let Some(admin) = opts.admin.as_ref().filter(|_| role.serves_api()) {
            let outcome = auth
                .bootstrap_admin(&admin.email, &admin.password)
                .await
                .map_err(auth_err)?;
            match outcome.created_user {
                Some(u) => tracing::info!(email = %u.email, "created the first administrator"),
                None => tracing::debug!("users exist, administrator bootstrap skipped"),
            }
        }
        // Each background job runs on the roles that own it (ADR-028): an
        // `api`, `agent` or `mcp` node serves calls and nothing else.
        let outbox_retention = opts
            .nats
            .as_ref()
            .map_or(events::DEFAULT_OUTBOX_RETENTION, |n| n.outbox_retention);
        let purge = Task(maintenance.then(|| {
            let auth = auth.clone();
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(TOKEN_PURGE_INTERVAL);
                loop {
                    tick.tick().await;
                    if let Err(e) = auth.purge_expired_tokens().await {
                        tracing::warn!(error = %e, "purging expired tokens failed");
                    }
                    match auth.db().purge_events(outbox_retention).await {
                        Ok(0) => {}
                        Ok(n) => tracing::warn!(
                            dropped = n,
                            "change events older than the outbox retention were dropped unpublished"
                        ),
                        Err(e) => tracing::warn!(error = %e, "purging the event outbox failed"),
                    }
                }
            })
        }));

        let sync = sync::spawn(service.clone(), sync_cfg);
        // Change events (ADR-028): every node with NATS turns the outbox
        // trigger on and listens to schema events; the `all` and `worker`
        // nodes compete for the relay.
        let events = match &opts.nats {
            Some(settings) => {
                auth.db()
                    .collect_events()
                    .await
                    .map_err(|e| auth_err(e.into()))?;
                let e = events::Events::connect(settings, service.node_id()).await?;
                tracing::info!(settings = ?settings, "change events are published to NATS");
                Some(e)
            }
            None => None,
        };
        let schema_events = Task(
            events
                .as_ref()
                .map(|e| e.spawn_schema_listener(service.clone())),
        );
        let (omni, omni_worker) = match opts
            .omni
            .as_ref()
            .filter(|_| role.serves_omni() || role.runs_omni_worker())
        {
            Some(settings) => {
                let engine = contentera_omni::Omni::start(
                    db.clone(),
                    settings.vault.clone(),
                    settings.config.clone(),
                )
                .await
                .map_err(|e| Error::Config(format!("omnichannel publishing: {e}")))?;
                let worker = (settings.worker && role.runs_omni_worker())
                    .then(|| engine.spawn_worker(service.node_id().to_string()));
                (Some(engine), worker)
            }
            None => (None, None),
        };
        let state = AppState::new(service.clone(), auth.clone())
            .with_omni(omni.clone(), omni_worker.is_some())
            .with_graphql(opts.graphql.clone())
            .with_soap(opts.soap.clone())
            .with_mcp(opts.mcp.clone())
            .with_request_timeout(opts.request_timeout)
            .with_idempotency(
                opts.idempotency.settings(opts.request_timeout),
                opts.body_limit,
            )
            .with_role(role)
            .with_jobs(std::sync::Arc::new(jobs::Jobs::new(
                auth.db().clone(),
                opts.jobs.clone(),
                service.node_id().to_string(),
                events.as_deref(),
            )))
            .with_trusted_proxies(&opts.trusted_proxies)
            .with_monitoring(opts.monitoring.clone())
            .with_backups(opts.backups.clone())
            .with_ai(opts.ai.clone())
            .with_agent_service(opts.agent_service.clone())
            .with_events(events.clone())
            .with_budgets(match (&valkey, &opts.valkey) {
                (Some(v), Some(settings)) => {
                    tracing::info!(
                        settings = ?settings,
                        "agent budgets, the login throttle and revoked sessions are kept in Valkey"
                    );
                    budget::Budgets::valkey(v.clone())
                }
                _ => budget::Budgets::postgres(),
            });
        let changesets = state.changesets.clone();
        let enforcer = state.enforcer();
        // Scheduled publishing: one leader among the `all` and `scheduler`
        // nodes (a PostgreSQL advisory lock, [`leader`]).
        let scheduler = Task(
            opts.scheduler
                .interval
                .filter(|_| role.runs_scheduler())
                .map(|every| {
                    let (enforcer, batch) = (enforcer.clone(), opts.scheduler.batch);
                    let metrics = state.metrics.clone();
                    leader::spawn(
                        auth.db().clone(),
                        Duty::Scheduler,
                        "scheduler",
                        every,
                        opts.scheduler.leader_retry,
                        state.metrics.scheduler_leader.clone(),
                        move || {
                            let (enforcer, metrics) = (enforcer.clone(), metrics.clone());
                            async move {
                                metrics.scheduler_pass();
                                match enforcer.run_scheduled(chrono::Utc::now(), batch).await {
                                    Ok(run) if run.total() > 0 => {
                                        metrics.published(run.published);
                                        tracing::info!(
                                            published = run.published,
                                            unpublished = run.unpublished,
                                            "scheduled publishing"
                                        )
                                    }
                                    Ok(_) => {}
                                    Err(e) => {
                                        tracing::warn!(error = ?e, "scheduled publishing failed")
                                    }
                                }
                            }
                        },
                    )
                }),
        );
        // Expired idempotency records (ADR-021). Every `all` and `worker` node
        // purges; the statement skips rows another node is deleting.
        let idempotency_purge = Task(opts.idempotency.purge_interval.filter(|_| maintenance).map(
            |every| {
                let db = auth.db().clone();
                tokio::spawn(async move {
                    let mut tick = tokio::time::interval(every);
                    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    loop {
                        tick.tick().await;
                        match idempotency::purge(&db).await {
                            Ok(0) => {}
                            Ok(n) => {
                                tracing::debug!(deleted = n, "expired idempotency records purged")
                            }
                            Err(e) => {
                                tracing::warn!(error = %e, "purging idempotency records failed")
                            }
                        }
                    }
                })
            },
        ));
        // Replays the flex part of committed hybrid writes whose flex commit
        // was lost (ADR-023). Every `all` and `worker` node runs it; replays
        // are serialised by row locks.
        let repair_every = opts
            .hybrid_repair_interval
            .filter(|_| db.flex_available().is_some() && maintenance);
        let hybrid_repair = Task(repair_every.map(|every| {
            let enforcer = enforcer.clone();
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(every);
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tick.tick().await;
                    match enforcer.repair_hybrid().await {
                        Ok(0) => {}
                        Ok(n) => tracing::info!(replayed = n, "hybrid flex parts repaired"),
                        Err(e) => tracing::warn!(error = ?e, "repairing hybrid flex parts failed"),
                    }
                }
            })
        }));
        let relay = Task(events.clone().filter(|_| maintenance).map(|e| {
            let db = auth.db().clone();
            leader::spawn(
                db.clone(),
                Duty::EventRelay,
                "event relay",
                e.settings().relay_interval,
                opts.scheduler.leader_retry,
                state.metrics.relay_leader.clone(),
                move || {
                    let (e, db) = (e.clone(), db.clone());
                    async move {
                        match e.relay(&db).await {
                            Ok(0) => {}
                            Ok(n) => tracing::debug!(published = n, "change events relayed"),
                            Err(err) => {
                                tracing::warn!(error = %err, "relaying change events failed")
                            }
                        }
                    }
                },
            )
        }));
        // Long jobs (ADR-031) run on the `all` and `worker` nodes: from the
        // JetStream work queue when NATS is configured, and from the poll.
        let job_runner = Task(maintenance.then(|| {
            jobs::Runner {
                jobs: state.jobs.clone(),
                registry: mcp::registry(&state),
                changesets: changesets.clone(),
            }
            .spawn()
        }));
        let monitor = Task(monitor::spawn(state.clone()));
        let makes_backups =
            role.runs_backups() && (!db.is_remote() || cfg!(feature = "through-service"));
        let backups = Task(
            opts.backups
                .clone()
                .filter(|_| makes_backups)
                .map(|options| {
                    backups::spawn(
                        auth.db().clone(),
                        options,
                        opts.scheduler.leader_retry,
                        state.metrics.backup_leader.clone(),
                    )
                }),
        );
        let router = routes::router(state.clone(), &opts.cors, opts.body_limit);
        tracing::info!(role = role.as_str(), "node role");
        Ok(Node {
            state,
            service,
            auth,
            changesets,
            omni,
            router,
            enforcer,
            connect,
            _scheduler: scheduler,
            _sync: sync,
            _policy: policy,
            _purge: purge,
            _idempotency_purge: idempotency_purge,
            _hybrid_repair: hybrid_repair,
            _relay: relay,
            _jobs: job_runner,
            _monitor: monitor,
            _backups: backups,
            _schema_events: schema_events,
            _policy_announcements: policy_announcements,
            _omni_worker: omni_worker,
        })
    }
}

impl Node {
    /// What this node serves.
    pub fn role(&self) -> ServiceRole {
        self.state.role
    }

    /// This node's `/metrics` counters.
    pub fn metrics(&self) -> &std::sync::Arc<metrics::Metrics> {
        &self.state.metrics
    }

    /// This node's NATS connection for the change events, when configured.
    pub fn events(&self) -> Option<&std::sync::Arc<events::Events>> {
        self.state.events.as_ref()
    }

    /// Where this node counts agent budgets.
    pub fn budgets(&self) -> &budget::Budgets {
        &self.state.budgets
    }

    /// Start draining: `/ready` answers `503 draining` from now on, so load
    /// balancers stop sending new requests while the HTTP server finishes the
    /// ones in flight (call it when SIGTERM arrives, before the graceful
    /// shutdown of the server).
    pub fn drain(&self) {
        self.state.start_draining();
    }

    /// A handle that can start draining from another task.
    pub fn drain_handle(&self) -> DrainHandle {
        DrainHandle(self.state.clone())
    }

    /// Stop the node's background work and close its database pools, all
    /// within `within` (call it once the HTTP servers have drained).
    ///
    /// The omni worker may finish the pass it is in; every other task is
    /// aborted and awaited, so the connections it held (the `LISTEN`
    /// connections in particular) are back in the pool before it is closed.
    /// Closing waits for every connection, so it is bounded too: a
    /// request still running past the grace period must not keep the process
    /// alive.
    pub async fn shutdown(self, within: Duration) -> ShutdownReport {
        let deadline = tokio::time::Instant::now() + within;
        let left = || deadline.saturating_duration_since(tokio::time::Instant::now());
        let Node {
            service,
            auth,
            omni,
            _scheduler: scheduler,
            _sync: sync,
            _policy: policy,
            _purge: purge,
            _idempotency_purge: idempotency_purge,
            _hybrid_repair: hybrid_repair,
            _relay: relay,
            _jobs: job_runner,
            _monitor: monitor,
            _backups: backups,
            _schema_events: schema_events,
            _policy_announcements: policy_announcements,
            _omni_worker: mut omni_worker,
            state,
            ..
        } = self;
        state.start_draining();
        if let Some(v) = state.budgets.valkey_connection() {
            let _ = tokio::time::timeout(left() / 4, v.quit()).await;
        }
        monitor.stop().await;
        backups.stop().await;
        let _ = tokio::time::timeout(left() / 4, monitor::farewell(&state)).await;
        relay.stop().await;
        // Jobs in flight stop here; their leases run out and another worker
        // takes them over.
        job_runner.stop().await;
        schema_events.stop().await;
        if let Some(l) = policy_announcements {
            let _ = tokio::time::timeout(left() / 4, l.stop()).await;
        }
        if let Some(e) = &state.events {
            let _ = tokio::time::timeout(left() / 4, e.close()).await;
        }
        drop(state);
        let mut tasks_stopped = match omni_worker.as_mut() {
            // at most half the time for the pass in flight, the rest for the pools
            Some(w) => w.stop_within(left() / 2).await,
            None => true,
        };
        // Mark the pools closed before anything is aborted: a connection
        // dropped in the middle of a query is then closed, where it would
        // otherwise be pinged, and the ping waits for that query to end.
        let db = service.db();
        let close = db.close();
        drop((omni_worker, omni, auth));
        let stop_tasks = async {
            tokio::join!(
                scheduler.stop(),
                purge.stop(),
                idempotency_purge.stop(),
                hybrid_repair.stop(),
                sync.shutdown(),
                policy.shutdown()
            );
        };
        if tokio::time::timeout(left(), stop_tasks).await.is_err() {
            tasks_stopped = false;
        }
        let pools_closed = tokio::time::timeout(left(), close).await.is_ok();
        if !pools_closed {
            tracing::warn!(
                in_use = db.connections().used,
                "database connections still in use at the end of the shutdown grace; exiting anyway"
            );
        }
        ShutdownReport {
            tasks_stopped,
            pools_closed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_server_that_will_not_drain_is_abandoned_after_the_grace_period() {
        let started = std::time::Instant::now();
        let r = with_shutdown_deadline(
            std::future::pending::<()>(),
            std::future::ready(()),
            Duration::from_millis(100),
        )
        .await;
        assert!(r.is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
        // a server that finishes in time returns its result
        let r = with_shutdown_deadline(
            async { 7 },
            std::future::pending::<()>(),
            Duration::from_millis(100),
        )
        .await;
        assert_eq!(r, Some(7));
    }

    #[test]
    fn an_mcp_node_has_its_own_pool_settings() {
        let mut cfg = Config::new("postgres://localhost/x");
        cfg.db_max_connections = 40;
        let mut opts = ServerOptions::new(contentera_auth::AuthConfig::new("s".repeat(32)));
        let all = pool_settings(&cfg, &opts);
        assert_eq!(all.max_connections, 40);
        assert!(all.statement_timeout.is_zero());
        opts.role = ServiceRole::Mcp;
        opts.mcp_db = McpDatabase {
            max_connections: 6,
            statement_timeout: Duration::from_secs(3),
        };
        let mcp = pool_settings(&cfg, &opts);
        assert_eq!(mcp.max_connections, 6);
        assert_eq!(mcp.statement_timeout, Duration::from_secs(3));
        assert_eq!(mcp.acquire_timeout, all.acquire_timeout);
    }
}
