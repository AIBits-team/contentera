//! `contentera-gateway`: one entry point in front of the service roles
//! (ADR-029). Configured by a YAML file (`CONTENTERA_GATEWAY_CONFIG`) and
//! `CONTENTERA_GATEWAY_*` variables; see docs/configuration.md.

use std::sync::Arc;

use contentera_gateway::{Gateway, GatewayConfig, engine_pingora};

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let cfg = match GatewayConfig::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("contentera-gateway: {e}");
            std::process::exit(2);
        }
    };
    for (pool, ups) in &cfg.pools {
        for u in ups {
            tracing::info!(%pool, upstream = %u.name, address = %u.address, "upstream");
        }
    }
    let grace = cfg.shutdown_grace;
    engine_pingora::run(Arc::new(Gateway::new(cfg)), grace)
}
