//! `contentera-server` binary. Configuration is entirely environment based, see
//! `contentera_core::config` and `contentera_server::config`.

mod vault;
use std::path::PathBuf;

use axum::Router;

use contentera_core::Config;
use contentera_server::{Node, ServerOptions, ServiceRole, monitor::logs::LogBuffer};
use tracing::info;
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

// The server allocates many short-lived JSON values per request on every
// worker thread; glibc malloc serialises those threads on its arena locks.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--version")) {
        let version =
            option_env!("CONTENTERA_RELEASE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
        println!("contentera-server {version}");
        return Ok(());
    }

    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("vault-rotate")) {
        return vault::rotation::run().await;
    }

    // Stdout, and a buffer the node stores for the admin's log screen.
    let logs = LogBuffer::default();
    tracing_subscriber::registry()
        .with(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn")),
        )
        .with(tracing_subscriber::fmt::layer())
        .with(logs.layer())
        .init();

    // `--role` wins over `CONTENTERA_ROLE`.
    let role = role_argument()?;
    let get = |k: &str| match role {
        Some(role) if k == "CONTENTERA_ROLE" => Some(role.as_str().to_string()),
        _ => std::env::var(k).ok(),
    };
    let cfg = Config::from_lookup(get)?;
    let mut opts = ServerOptions::from_lookup(get)?;
    let managed_omni = std::env::var_os("CONTENTERA_VAULT_OMNI").is_some();
    let manager = if std::env::var_os("CONTENTERA_VAULT_KEY_FILE").is_some()
        || std::env::var_os("CONTENTERA_VAULT_DATABASE_URL_FILE").is_some()
        || managed_omni
    {
        if opts.role != ServiceRole::All
            || std::env::var_os("CONTENTERA_ADMIN_DIR").is_none()
            || std::env::var("CONTENTERA_DEV_INSECURE").is_ok_and(|v| v != "0")
        {
            return Err("vault requires the full node, packaged admin and secure mode".into());
        }
        let vault = std::sync::Arc::new(vault::Vault::load().await?);
        if managed_omni {
            if std::env::var("CONTENTERA_VAULT_OMNI").as_deref() != Ok("1") {
                return Err("set CONTENTERA_VAULT_OMNI=1 or omit it".into());
            }
            let mut settings = vault.omni().await?;
            settings.vault = settings.vault.with_channels(vault.clone());
            opts.omni = Some(settings);
        }
        if opts.ai.keys.is_some() {
            return Err(
                "AI keys are in the Secret Manager on this node: remove CONTENTERA_AI_SECRET_KEY"
                    .into(),
            );
        }
        opts.ai.keys = Some(vault.clone());
        Some(vault)
    } else {
        None
    };
    opts.monitoring.logs = Some(logs);
    opts.monitoring.secret_manager = manager.is_some();
    let mut node = Node::start(&cfg, opts).await?;
    let connect = node.connect.take();

    let listener = tokio::net::TcpListener::bind(cfg.bind).await?;
    info!(
        bind = %cfg.bind,
        node_id = %cfg.node_id,
        version = node.service.handle().version(),
        role = node.role().as_str(),
        "contentera-server listening"
    );
    let grace = std::env::var("CONTENTERA_SHUTDOWN_GRACE_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(std::time::Duration::from_secs)
        .unwrap_or(contentera_server::DEFAULT_SHUTDOWN_GRACE);
    let (stop_tx, stop_for_server) = tokio::sync::watch::channel(false);
    let mut stop_for_deadline = stop_for_server.clone();
    // When the signal came: the whole shutdown (draining requests, stopping
    // background tasks, closing the pools) fits in `grace` from then.
    let signalled_at = std::sync::Arc::new(std::sync::OnceLock::new());
    let signalled = signalled_at.clone();
    let drain = node.drain_handle();
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = signalled.set(tokio::time::Instant::now());
        // `/ready` turns 503 at once; the servers stop accepting and drain
        drain.drain();
        let _ = stop_tx.send(true);
    });
    let admin = if let Some(dir) = std::env::var_os("CONTENTERA_ADMIN_DIR") {
        let dir = PathBuf::from(dir);
        let index = dir.join("index.html");
        std::fs::File::open(&index)?;
        let bind =
            std::env::var("CONTENTERA_ADMIN_BIND").unwrap_or_else(|_| "127.0.0.1:8081".into());
        let listener = tokio::net::TcpListener::bind(&bind).await?;
        let management = match manager {
            Some(vault) => vault::routes(vault, node.auth.clone()),
            None => Router::new(),
        };
        let app = management
            .nest("/api", node.router.clone())
            .merge(contentera_server::admin_site::routes(&dir));
        info!(%bind, "Contentera admin listening");
        Some((listener, app))
    } else {
        None
    };
    let serve = |listener, router: Router| {
        contentera_server::serve(listener, router, stop_for_server.clone())
    };
    let servers = async {
        let api = serve(listener, node.router.clone());
        let admin = async {
            match admin {
                Some((listener, router)) => serve(listener, router).await,
                None => Ok(()),
            }
        };
        let connect = async {
            match connect {
                Some(c) => c
                    .serve(stop_for_server.clone())
                    .await
                    .map_err(std::io::Error::other),
                None => Ok(()),
            }
        };
        tokio::try_join!(api, admin, connect)?;
        Ok::<(), std::io::Error>(())
    };
    let finished = contentera_server::with_shutdown_deadline(
        servers,
        async move {
            let _ = stop_for_deadline.wait_for(|stop| *stop).await;
        },
        grace,
    )
    .await;
    let served = match finished {
        Some(result) => result,
        None => {
            tracing::warn!(
                grace_secs = grace.as_secs(),
                "requests still in flight after the grace period; exiting anyway"
            );
            Ok(())
        }
    };
    let left = signalled_at
        .get()
        .map_or(grace, |at| grace.saturating_sub(at.elapsed()));
    let report = node.shutdown(left).await;
    info!(
        tasks_stopped = report.tasks_stopped,
        pools_closed = report.pools_closed,
        "shut down"
    );
    served?;
    Ok(())
}

/// `--role <role>` or `--role=<role>` (overrides `CONTENTERA_ROLE`).
fn role_argument() -> Result<Option<ServiceRole>, Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut role = None;
    while let Some(a) = args.next() {
        let raw = if a == "--role" {
            args.next()
                .ok_or_else(|| format!("--role needs a value: {}", ServiceRole::names()))?
        } else if let Some(v) = a.strip_prefix("--role=") {
            v.to_string()
        } else {
            return Err(format!(
                "unknown argument '{a}' (expected --role <{}> or --version)",
                ServiceRole::names().replace(", ", "|")
            )
            .into());
        };
        role = Some(ServiceRole::parse(&raw)?);
    }
    Ok(role)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}
