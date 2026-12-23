//! PostgreSQL's own programs `pg_dump` and `pg_restore`, and the address of
//! the database they work on.

use std::{process::Stdio, str::FromStr};

use percent_encoding::percent_decode_str;
use sqlx::postgres::{PgConnectOptions, PgSslMode};
use tokio::{
    io::AsyncReadExt,
    process::{Child, ChildStdin, ChildStdout, Command},
    task::JoinHandle,
};

use super::BackupError;

/// How much of what a program printed is kept for its error.
const MESSAGE: usize = 2000;
/// Where Debian and Alpine keep the certificates that the server itself trusts.
const SYSTEM_CERTIFICATES: &str = "/etc/ssl/certs/ca-certificates.crt";

/// A database and how to sign in to it.
#[derive(Clone)]
pub struct Address {
    options: PgConnectOptions,
    database: String,
    /// What the options do not give back.
    password: Option<String>,
    files: Vec<(&'static str, String)>,
}

impl std::fmt::Debug for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let host = self.options.get_host();
        write!(f, "Address({host}/{})", self.database)
    }
}

impl Address {
    /// Read a `postgres://` URL. The error does not repeat it.
    pub fn parse(url: &str) -> Result<Self, BackupError> {
        let invalid = || BackupError::Setup("a database address is not a valid URL".into());
        let url = contentera_db::normalize_database_url(url);
        let options = PgConnectOptions::from_str(&url).map_err(|_| invalid())?;
        let parsed = url::Url::parse(&url).map_err(|_| invalid())?;
        let mut password = parsed
            .password()
            .map(|p| percent_decode_str(p).decode_utf8_lossy().into_owned());
        let mut files = Vec::new();
        for (name, value) in parsed.query_pairs() {
            let variable = match &*name {
                "password" => {
                    password = Some(value.into_owned());
                    continue;
                }
                "sslrootcert" | "ssl-root-cert" | "ssl-ca" => "PGSSLROOTCERT",
                "sslcert" | "ssl-cert" => "PGSSLCERT",
                "sslkey" | "ssl-key" => "PGSSLKEY",
                _ => continue,
            };
            files.push((variable, value.into_owned()));
        }
        let database = options.get_database().unwrap_or(options.get_username());
        Ok(Address {
            database: database.to_string(),
            password,
            files,
            options,
        })
    }

    pub fn database(&self) -> &str {
        &self.database
    }

    /// Another database on the same server.
    pub(super) fn with_database(&self, name: &str) -> Self {
        Address {
            options: self.options.clone().database(name),
            database: name.to_string(),
            ..self.clone()
        }
    }

    pub(super) fn options(&self) -> PgConnectOptions {
        self.options.clone().application_name("contentera-backup")
    }

    /// For the programs. They get the password this way because everybody on
    /// the machine can read the arguments of a program.
    fn environment(&self) -> Vec<(&'static str, String)> {
        let o = &self.options;
        let mut env = vec![
            ("PGPORT", o.get_port().to_string()),
            ("PGUSER", o.get_username().to_string()),
            ("PGDATABASE", self.database.clone()),
            ("PGAPPNAME", "contentera-backup".to_string()),
        ];
        env.push((
            "PGHOST",
            match o.get_socket() {
                Some(directory) => directory.display().to_string(),
                None => o.get_host().to_string(),
            },
        ));
        if let Some(options) = o.get_options() {
            env.push(("PGOPTIONS", options.to_string()));
        }
        env.extend(self.password.clone().map(|p| ("PGPASSWORD", p)));
        let (mode, checks) = match o.get_ssl_mode() {
            PgSslMode::Disable => ("disable", false),
            PgSslMode::Allow => ("allow", false),
            PgSslMode::Prefer => ("prefer", false),
            PgSslMode::Require => ("require", false),
            PgSslMode::VerifyCa => ("verify-ca", true),
            PgSslMode::VerifyFull => ("verify-full", true),
        };
        env.push(("PGSSLMODE", mode.to_string()));
        if checks {
            // libpq does not look at the system's certificates by itself.
            let file = std::env::var("SSL_CERT_FILE");
            env.push((
                "PGSSLROOTCERT",
                file.unwrap_or_else(|_| SYSTEM_CERTIFICATES.into()),
            ));
        }
        // Last, because a later value replaces an earlier one.
        env.extend(self.files.iter().cloned());
        env
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Tool {
    Dump,
    Restore,
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Tool::Dump => "pg_dump",
            Tool::Restore => "pg_restore",
        }
    }

    /// The program without the server's settings, which hold secrets that are
    /// none of its business.
    fn command(self) -> Command {
        let mut command = Command::new(self.name());
        command.env_clear();
        for name in ["PATH", "HOME", "LANG", "PGPASSFILE", "PGPASSWORD"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.kill_on_drop(true);
        command
    }

    fn missing(self, e: std::io::Error) -> BackupError {
        BackupError::Setup(match e.kind() {
            std::io::ErrorKind::NotFound => format!(
                "{} is not installed; it comes with PostgreSQL's client programs",
                self.name()
            ),
            _ => format!("{} cannot be started: {e}", self.name()),
        })
    }

    /// Refuse a program that is older than the server: it would not know
    /// everything the server can store.
    pub async fn check(self, server: u32) -> Result<(), BackupError> {
        let out = self
            .command()
            .arg("--version")
            .output()
            .await
            .map_err(|e| self.missing(e))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let major = major(&text).ok_or_else(|| {
            BackupError::Setup(format!("{} does not tell its version", self.name()))
        })?;
        if major < server {
            return Err(BackupError::Setup(format!(
                "{} {major} is older than the database server ({server}); install version {server} or newer",
                self.name()
            )));
        }
        Ok(())
    }

    pub fn start(self, address: &Address, args: &[&str]) -> Result<Running, BackupError> {
        let mut command = self.command();
        command.envs(address.environment()).args(args);
        command.stderr(Stdio::piped());
        match self {
            Tool::Dump => command.stdin(Stdio::null()).stdout(Stdio::piped()),
            Tool::Restore => command.stdin(Stdio::piped()).stdout(Stdio::null()),
        };
        let mut child = command.spawn().map_err(|e| self.missing(e))?;
        let mut stderr = child.stderr.take().expect("stderr is piped");
        // Read all the time: a program whose messages nobody reads stops.
        let messages = tokio::spawn(async move {
            let (mut kept, mut buffer) = (Vec::new(), [0u8; 4096]);
            while let Ok(n @ 1..) = stderr.read(&mut buffer).await {
                kept.extend_from_slice(&buffer[..n]);
                let extra = kept.len().saturating_sub(MESSAGE);
                kept.drain(..extra);
            }
            String::from_utf8_lossy(&kept).trim().to_string()
        });
        Ok(Running {
            tool: self,
            child,
            messages,
        })
    }
}

/// `pg_dump (PostgreSQL) 16.4 (Debian 16.4-1)` is 16.
fn major(version: &str) -> Option<u32> {
    let number = version.split_once("(PostgreSQL) ")?.1;
    let digits = number.split(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse().ok()
}

/// A started program. It is stopped when this is dropped.
pub(super) struct Running {
    tool: Tool,
    child: Child,
    messages: JoinHandle<String>,
}

impl Running {
    pub fn output(&mut self) -> ChildStdout {
        self.child.stdout.take().expect("the output is piped")
    }

    pub fn input(&mut self) -> ChildStdin {
        self.child.stdin.take().expect("the input is piped")
    }

    /// Wait for the end. An error says what the program printed.
    pub async fn finish(mut self) -> Result<(), BackupError> {
        let status = self.child.wait().await;
        let messages = self.messages.await.unwrap_or_default();
        match status {
            Ok(status) if status.success() => Ok(()),
            Ok(status) => Err(BackupError::Tool(format!(
                "{} failed ({status}): {messages}",
                self.tool.name()
            ))),
            Err(e) => Err(BackupError::Tool(format!("{}: {e}", self.tool.name()))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(address: &Address, name: &str) -> Option<String> {
        let env = address.environment();
        // As the program sees it: the last one counts.
        env.into_iter().rev().find(|(n, _)| *n == name).map(|e| e.1)
    }

    #[test]
    fn the_programs_get_the_address_of_the_server() {
        let a = Address::parse("postgres://me:p%40ss@db.example:6000/site?sslmode=verify-full&sslrootcert=/etc/own.crt").unwrap();
        for (name, want) in [
            ("PGHOST", "db.example"),
            ("PGPORT", "6000"),
            ("PGUSER", "me"),
            ("PGPASSWORD", "p@ss"),
            ("PGDATABASE", "site"),
            ("PGSSLMODE", "verify-full"),
            ("PGSSLROOTCERT", "/etc/own.crt"),
        ] {
            assert_eq!(value(&a, name).as_deref(), Some(want), "{name}");
        }
        assert_eq!(
            value(&a.with_database("other"), "PGDATABASE").unwrap(),
            "other"
        );
        assert!(!format!("{a:?}").contains("p@ss"));
    }

    #[test]
    fn a_socket_directory_is_a_host() {
        let a = Address::parse("postgres:flex?host=/var/run/postgresql").unwrap();
        assert_eq!(value(&a, "PGHOST").unwrap(), "/var/run/postgresql");
        assert_eq!(a.database(), "flex");
        let err = Address::parse("postgres://u:secret@[bad/x").unwrap_err();
        assert!(!err.to_string().contains("secret"));
    }

    #[test]
    fn the_version_is_read_from_the_program() {
        assert_eq!(
            major("pg_dump (PostgreSQL) 16.4 (Debian 16.4-1.pgdg12+1)"),
            Some(16)
        );
        assert_eq!(major("pg_restore (PostgreSQL) 18beta1"), Some(18));
        assert_eq!(major("something else"), None);
    }
}
