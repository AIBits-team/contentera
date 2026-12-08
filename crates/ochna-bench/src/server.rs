//! Fresh databases and a real `ochna-server` child process.

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

use sqlx::{Connection, PgConnection};
use tokio::process::{Child, Command};

use crate::http::Conn;

pub const ADMIN_EMAIL: &str = "bench@example.com";
pub const ADMIN_PASSWORD: &str = "bench-harness-password-0123";
const JWT_SECRET: &str = "bench-harness-jwt-secret-0123456789abcdef0123456789";

/// Two fresh databases (main and flex) on the server behind `admin_url`.
pub struct Databases {
    admin_url: String,
    pub main_url: String,
    pub flex_url: String,
    main_name: String,
    flex_name: String,
}

/// `postgres://u@h:p/db?x` with another database name.
fn with_db(url: &str, db: &str) -> String {
    let (base, query) = match url.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (url, None),
    };
    let scheme_end = base.find("://").map_or(0, |i| i + 3);
    let root = match base[scheme_end..].find('/') {
        Some(i) => &base[..scheme_end + i],
        None => base,
    };
    match query {
        Some(q) => format!("{root}/{db}?{q}"),
        None => format!("{root}/{db}"),
    }
}

impl Databases {
    pub async fn create(admin_url: &str, tag: &str) -> Result<Databases, String> {
        let main_name = format!("ochna_bench_{tag}");
        let flex_name = format!("ochna_bench_{tag}_flex");
        let mut c = PgConnection::connect(admin_url)
            .await
            .map_err(|e| format!("cannot connect to {admin_url}: {e}"))?;
        for n in [&main_name, &flex_name] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {n} WITH (FORCE)"
            )))
            .execute(&mut c)
            .await
            .map_err(|e| e.to_string())?;
            sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {n}")))
                .execute(&mut c)
                .await
                .map_err(|e| e.to_string())?;
        }
        Ok(Databases {
            admin_url: admin_url.to_string(),
            main_url: with_db(admin_url, &main_name),
            flex_url: with_db(admin_url, &flex_name),
            main_name,
            flex_name,
        })
    }

    pub async fn drop_all(&self) {
        if let Ok(mut c) = PgConnection::connect(&self.admin_url).await {
            for n in [&self.main_name, &self.flex_name] {
                let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "DROP DATABASE IF EXISTS {n} WITH (FORCE)"
                )))
                .execute(&mut c)
                .await;
            }
        }
    }
}

pub struct ServerProc {
    pub addr: SocketAddr,
    child: Option<Child>,
    pub log: PathBuf,
}

pub struct ServerOpts<'a> {
    pub bin: &'a Path,
    pub db: &'a Databases,
    pub port: u16,
    pub log: PathBuf,
    pub db_conns: u32,
    pub extra_env: &'a [(String, String)],
}

impl ServerProc {
    pub async fn start(o: &ServerOpts<'_>) -> Result<ServerProc, String> {
        let addr = SocketAddr::from(([127, 0, 0, 1], o.port));
        let log = std::fs::File::create(&o.log).map_err(|e| e.to_string())?;
        let err = log.try_clone().map_err(|e| e.to_string())?;
        let child = Command::new(o.bin)
            .env("DATABASE_URL", &o.db.main_url)
            .env("OCHNA_FLEX_DATABASE_URL", &o.db.flex_url)
            .env("OCHNA_JWT_SECRET", JWT_SECRET)
            .env("OCHNA_ACCESS_TOKEN_TTL_SECS", "86400")
            .env("OCHNA_ADMIN_EMAIL", ADMIN_EMAIL)
            .env("OCHNA_ADMIN_PASSWORD", ADMIN_PASSWORD)
            .env("OCHNA_DB_MAX_CONNECTIONS", o.db_conns.to_string())
            .env("OCHNA_FLEX_DB_MAX_CONNECTIONS", o.db_conns.to_string())
            .env("OCHNA_BIND", addr.to_string())
            .env("OCHNA_NODE_ID", "bench")
            .env("RUST_LOG", "warn,sqlx=warn")
            .envs(o.extra_env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(err))
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", o.bin.display()))?;
        let mut s = ServerProc {
            addr,
            child: Some(child),
            log: o.log.clone(),
        };
        s.wait_ready(Duration::from_secs(60)).await?;
        Ok(s)
    }

    async fn wait_ready(&mut self, max: Duration) -> Result<(), String> {
        let t = Instant::now();
        loop {
            if let Some(c) = self.child.as_mut()
                && let Ok(Some(st)) = c.try_wait()
            {
                return Err(format!(
                    "server exited during startup: {st} (see {})",
                    self.log.display()
                ));
            }
            let mut c = Conn::new(self.addr);
            if let Ok(r) = c.send("GET", "/ready", "", "", &[]).await
                && r.status == 200
            {
                return Ok(());
            }
            if t.elapsed() > max {
                return Err("server not ready in time".into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Resident set size of the server process in MiB (Linux `/proc`).
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().and_then(|c| c.id())
    }

    pub fn rss_mib(&self) -> Option<f64> {
        let pid = self.child.as_ref()?.id()?;
        let s = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let kb: f64 = s
            .lines()
            .find(|l| l.starts_with("VmRSS:"))?
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()?;
        Some(kb / 1024.0)
    }

    pub async fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill().await;
        }
    }
}
