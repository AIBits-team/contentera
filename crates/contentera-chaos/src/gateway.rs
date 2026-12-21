//! `--gateway`: the load goes through a real `contentera-gateway` process in
//! front of the load nodes (ADR-029), so the faults are seen as a client of a
//! deployed cluster sees them.

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

use tokio::process::{Child, Command};

pub struct GatewayProc {
    pub addr: SocketAddr,
    pub log: PathBuf,
    child: Child,
}

impl GatewayProc {
    /// Start the gateway with `upstreams` as its `api` pool and wait until it
    /// has every one of them in rotation.
    pub async fn start(
        bin: &Path,
        logs: &Path,
        port: u16,
        upstreams: &[SocketAddr],
    ) -> Result<GatewayProc, String> {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let log = logs.join("gateway.log");
        let out = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
        let err = out.try_clone().map_err(|e| e.to_string())?;
        let pool = upstreams
            .iter()
            .enumerate()
            .map(|(i, a)| format!("chaos-{}={a}", i + 1))
            .collect::<Vec<_>>()
            .join(",");
        let child = Command::new(bin)
            // the gateway refuses unknown CONTENTERA_GATEWAY_* settings
            .env_remove("CONTENTERA_GATEWAY_BIN")
            .env("CONTENTERA_GATEWAY_LISTEN", addr.to_string())
            .env("CONTENTERA_GATEWAY_POOL_API", pool)
            // a frozen or dead node leaves the rotation within about a second
            .env("CONTENTERA_GATEWAY_HEALTH_INTERVAL_MS", "250")
            .env("CONTENTERA_GATEWAY_HEALTH_TIMEOUT_MS", "750")
            .env("CONTENTERA_GATEWAY_THREADS", "2")
            .env("RUST_LOG", "info")
            .stdin(Stdio::null())
            .stdout(Stdio::from(out))
            .stderr(Stdio::from(err))
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", bin.display()))?;
        let mut gw = GatewayProc { addr, log, child };
        let t = Instant::now();
        loop {
            if let Ok(Some(status)) = gw.child.try_wait() {
                return Err(format!("the gateway exited during startup: {status}"));
            }
            if let Some((200, body)) = crate::cluster::ready(addr, Duration::from_secs(1)).await
                && body["pools"]["api"]["ready"].as_u64() == Some(upstreams.len() as u64)
            {
                return Ok(gw);
            }
            if t.elapsed() > Duration::from_secs(30) {
                return Err("the gateway did not get every node into rotation in 30 s".into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The process exited by itself.
    pub fn exited(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.to_string()),
            _ => None,
        }
    }

    pub async fn stop(&mut self) {
        let _ = self.child.kill().await;
    }
}
