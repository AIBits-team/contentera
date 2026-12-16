//! `contentera-server` binary. Configuration is entirely environment based, see
//! `contentera_core::config` and `contentera_server::config`.

use std::{net::SocketAddr, path::PathBuf};

use axum::Router;
use tower_http::services::{ServeDir, ServeFile};

use contentera_core::Config;
use contentera_server::{Node, ServerOptions};
use tracing::info;
use tracing_subscriber::EnvFilter;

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

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn")),
        )
        .init();

    let cfg = Config::from_env()?;
    let opts = ServerOptions::from_env()?;
    let node = Node::start(&cfg, opts).await?;

    let listener = tokio::net::TcpListener::bind(cfg.bind).await?;
    info!(
        bind = %cfg.bind,
        node_id = %cfg.node_id,
        version = node.service.handle().version(),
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
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = signalled.set(tokio::time::Instant::now());
        let _ = stop_tx.send(true);
    });
    let admin = if let Some(dir) = std::env::var_os("CONTENTERA_ADMIN_DIR") {
        let dir = PathBuf::from(dir);
        let index = dir.join("index.html");
        std::fs::File::open(&index)?;
        let bind =
            std::env::var("CONTENTERA_ADMIN_BIND").unwrap_or_else(|_| "127.0.0.1:8081".into());
        let listener = tokio::net::TcpListener::bind(&bind).await?;
        let app = Router::new()
            .nest("/api", node.router.clone())
            .nest_service("/_app", ServeDir::new(dir.join("_app")))
            .fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)));
        info!(%bind, "Contentera admin listening");
        Some((listener, app))
    } else {
        None
    };
    let serve = |listener, router: Router| {
        let mut stop = stop_for_server.clone();
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = stop.wait_for(|stop| *stop).await;
        })
        .into_future()
    };
    let servers = async {
        let api = serve(listener, node.router.clone());
        if let Some((listener, router)) = admin {
            tokio::try_join!(api, serve(listener, router))?;
        } else {
            api.await?;
        }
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
