//! The Contentera HTTP server as a library, so integration tests can run several
//! in-process nodes against one database.
//!
//! Layout: [`routes`] are thin REST handlers, [`enforce`] is the single point
//! where permissions meet `contentera-query` (ADR-003), [`extract`] authenticates
//! requests, [`openapi`] renders the live API description.

pub mod audit;
pub mod budget;
pub mod changesets;
pub mod config;
pub mod enforce;
pub mod error;
pub mod extract;
pub mod flex;
pub mod graphql;
pub mod idempotency;
pub mod mcp;
pub mod openapi;
pub mod routes;
pub mod state;

use std::time::Duration;

use axum::Router;
use contentera_auth::{AuthService, ListenerHandle};
use contentera_core::{Config, Error, Result};
use contentera_schema::{
    SchemaService,
    sync::{self, SyncConfig, SyncTasks},
};
use sqlx::PgPool;

pub use config::{AdminBootstrap, CorsPolicy, SchedulerOptions, ServerOptions};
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

/// How often a node replays pending hybrid redo rows.
const HYBRID_REPAIR_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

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
    flex: Option<std::sync::Arc<flex::FlexRuntime>>,
    _scheduler: Task,
    _sync: SyncTasks,
    _policy: ListenerHandle,
    _purge: Task,
    _idempotency_purge: Task,
    _hybrid_repair: Task,
    _omni_worker: Option<contentera_omni::WorkerHandle>,
}

impl Node {
    /// Connect, run all migrations, load the snapshot and the policy, create
    /// the first administrator if configured, start the listeners and build
    /// the router.
    pub async fn start(cfg: &Config, opts: ServerOptions) -> Result<Node> {
        let pool = contentera_db::connect_with(
            &cfg.database_url,
            contentera_db::PoolSettings {
                max_connections: cfg.db_max_connections,
                acquire_timeout: cfg.db_acquire_timeout,
                connect_wait: cfg.db_connect_wait,
            },
        )
        .await?;
        Node::start_with_pool(
            pool,
            cfg.node_id.clone(),
            SyncConfig {
                debounce: cfg.sync_debounce,
                poll_interval: cfg.sync_poll_interval,
                lease: cfg.schema_lease,
            },
            opts,
        )
        .await
    }

    /// Like [`Node::start`] with an existing pool (used by tests).
    pub async fn start_with_pool(
        pool: PgPool,
        node_id: String,
        sync_cfg: SyncConfig,
        opts: ServerOptions,
    ) -> Result<Node> {
        contentera_db::run_migrations(&pool).await?;
        contentera_audit::migrate(&pool)
            .await
            .map_err(|e| match e {
                contentera_audit::AuditError::Database(e) => Error::Database(e),
                other => Error::Config(other.to_string()),
            })?;
        let auth = AuthService::init(pool.clone(), opts.auth.clone())
            .await
            .map_err(auth_err)?;
        contentera_changeset::migrate(&pool)
            .await
            .map_err(|e| Error::Config(format!("change set migrations: {e}")))?;
        let policy = auth
            .policy()
            .start_listener(&pool, POLICY_FALLBACK_POLL)
            .await
            .map_err(auth_err)?;
        if let Some(admin) = &opts.admin {
            let outcome = auth
                .bootstrap_admin(&admin.email, &admin.password)
                .await
                .map_err(auth_err)?;
            match outcome.created_user {
                Some(u) => tracing::info!(email = %u.email, "created the first administrator"),
                None => tracing::debug!("users exist, administrator bootstrap skipped"),
            }
        }
        let purge = {
            let auth = auth.clone();
            Task(Some(tokio::spawn(async move {
                let mut tick = tokio::time::interval(TOKEN_PURGE_INTERVAL);
                loop {
                    tick.tick().await;
                    if let Err(e) = auth.purge_expired_tokens().await {
                        tracing::warn!(error = %e, "purging expired tokens failed");
                    }
                }
            })))
        };

        let mut service = SchemaService::start(pool, node_id)
            .await?
            .with_lease(sync_cfg.lease);
        // The flex database is opened only when configured. A node starts
        // even when it is down (flex requests answer 503 until it is back).
        let flex = match &opts.flex {
            Some(cfg) => Some(flex::FlexRuntime::connect(cfg, &service).await?),
            None => None,
        };
        if let Some(flex) = &flex {
            service = service.with_flex_hook(flex.clone());
        }
        let sync = sync::spawn(service.clone(), sync_cfg);
        let (omni, omni_worker) = match &opts.omni {
            Some(settings) => {
                let engine = contentera_omni::Omni::start(
                    service.pool().clone(),
                    settings.vault.clone(),
                    settings.config.clone(),
                )
                .await
                .map_err(|e| Error::Config(format!("omnichannel publishing: {e}")))?;
                let worker = settings
                    .worker
                    .then(|| engine.spawn_worker(service.node_id().to_string()));
                (Some(engine), worker)
            }
            None => (None, None),
        };
        let state = AppState::new(service.clone(), auth.clone())
            .with_omni(omni.clone(), omni_worker.is_some())
            .with_flex(flex.clone())
            .with_graphql(opts.graphql.clone())
            .with_soap(opts.soap.clone())
            .with_mcp(opts.mcp.clone())
            .with_request_timeout(opts.request_timeout)
            .with_idempotency(
                opts.idempotency.settings(opts.request_timeout),
                opts.body_limit,
            );
        let changesets = state.changesets.clone();
        let enforcer = state.enforcer();
        let scheduler = Task(opts.scheduler.interval.map(|every| {
            let (enforcer, batch) = (enforcer.clone(), opts.scheduler.batch);
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(every);
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tick.tick().await;
                    match enforcer.run_scheduled(chrono::Utc::now(), batch).await {
                        Ok(run) if run.total() > 0 => tracing::info!(
                            published = run.published,
                            unpublished = run.unpublished,
                            "scheduled publishing"
                        ),
                        Ok(_) => {}
                        Err(e) => tracing::warn!(error = ?e, "scheduled publishing failed"),
                    }
                }
            })
        }));
        // Expired idempotency records (ADR-021). Every node purges; the
        // statement skips rows another node is deleting.
        let idempotency_purge = Task(opts.idempotency.purge_interval.map(|every| {
            let pool = service.pool().clone();
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(every);
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tick.tick().await;
                    match idempotency::purge(&pool).await {
                        Ok(0) => {}
                        Ok(n) => tracing::debug!(deleted = n, "expired idempotency records purged"),
                        Err(e) => tracing::warn!(error = %e, "purging idempotency records failed"),
                    }
                }
            })
        }));
        // Replays the flex part of committed hybrid writes whose flex commit
        // was lost (ADR-023). Every node runs it; replays are serialised by
        // row locks.
        let hybrid_repair = Task(flex.is_some().then(|| {
            let enforcer = enforcer.clone();
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(HYBRID_REPAIR_INTERVAL);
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
        let router = routes::router(state, &opts.cors, opts.body_limit);
        Ok(Node {
            service,
            auth,
            changesets,
            omni,
            router,
            enforcer,
            flex,
            _scheduler: scheduler,
            _sync: sync,
            _policy: policy,
            _purge: purge,
            _idempotency_purge: idempotency_purge,
            _hybrid_repair: hybrid_repair,
            _omni_worker: omni_worker,
        })
    }
}

impl Node {
    /// Stop the node's background work and close its database pools, all
    /// within `within` (call it once the HTTP servers have drained).
    ///
    /// The omni worker may finish the pass it is in; every other task is
    /// aborted and awaited, so the connections it held (the `LISTEN`
    /// connections in particular) are back in the pool before it is closed.
    /// `PgPool::close` waits for every connection, so it is bounded too: a
    /// request still running past the grace period must not keep the process
    /// alive.
    pub async fn shutdown(self, within: Duration) -> ShutdownReport {
        let deadline = tokio::time::Instant::now() + within;
        let left = || deadline.saturating_duration_since(tokio::time::Instant::now());
        let Node {
            service,
            auth,
            flex,
            omni,
            _scheduler: scheduler,
            _sync: sync,
            _policy: policy,
            _purge: purge,
            _idempotency_purge: idempotency_purge,
            _hybrid_repair: hybrid_repair,
            _omni_worker: mut omni_worker,
            ..
        } = self;
        let mut tasks_stopped = match omni_worker.as_mut() {
            // at most half the time for the pass in flight, the rest for the pools
            Some(w) => w.stop_within(left() / 2).await,
            None => true,
        };
        // Mark the pools closed before anything is aborted: a connection
        // dropped in the middle of a query is then closed, where it would
        // otherwise be pinged, and the ping waits for that query to end.
        let pool = service.pool().clone();
        let flex_pool = flex.as_ref().map(|f| f.store().pool().clone());
        let close_main = pool.close();
        let close_flex = flex_pool.as_ref().map(|p| p.close());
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
        let close = async {
            match close_flex {
                Some(f) => {
                    tokio::join!(close_main, f);
                }
                None => close_main.await,
            }
        };
        let pools_closed = tokio::time::timeout(left(), close).await.is_ok();
        if !pools_closed {
            tracing::warn!(
                in_use = (pool.size() as usize).saturating_sub(pool.num_idle()),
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
}
