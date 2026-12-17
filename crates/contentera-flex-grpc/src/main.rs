use contentera_flex::{FlexConfig, FlexStore, connect};
use contentera_flex_grpc::router;
use std::{env, net::SocketAddr};

async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("register SIGTERM");
        tokio::select! { _=term.recv()=>{}, _=tokio::signal::ctrl_c()=>{} }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let token =
        env::var("CONTENTERA_FLEX_GRPC_TOKEN").map_err(|_| "missing CONTENTERA_FLEX_GRPC_TOKEN")?;
    let endpoint =
        env::var("CONTENTERA_FLEX_GRPC_LISTEN").unwrap_or_else(|_| "127.0.0.1:50051".into());
    let cfg = FlexConfig::from_env()?;
    let store = FlexStore::new(connect(&cfg).await?, cfg.registry_ttl);
    let server = router(store.clone(), &token)?;
    // LISTEN needs a dedicated connection. Single-connection pools rely on TTL.
    let _listener = if cfg.max_connections > 1 {
        Some(store.listen().await?)
    } else {
        None
    };
    #[cfg(unix)]
    if let Some(path) = endpoint.strip_prefix("unix:") {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        use tokio_stream::wrappers::UnixListenerStream;
        let socket = tokio::net::UnixListener::bind(path)?;
        let original = std::fs::symlink_metadata(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        let result = server
            .serve_with_incoming_shutdown(UnixListenerStream::new(socket), shutdown())
            .await;
        if let Ok(now) = std::fs::symlink_metadata(path)
            && now.ino() == original.ino()
            && now.dev() == original.dev()
        {
            std::fs::remove_file(path)?;
        }
        result?;
        return Ok(());
    }
    let addr: SocketAddr = endpoint.parse()?;
    if !addr.ip().is_loopback() {
        return Err("Flex gRPC TCP requires a loopback address".into());
    }
    server.serve_with_shutdown(addr, shutdown()).await?;
    Ok(())
}
