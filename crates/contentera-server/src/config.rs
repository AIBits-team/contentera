//! Server configuration beyond `contentera_core::Config` (database, bind address,
//! node id): authentication, CORS, body limit and the first-administrator
//! bootstrap. Everything comes from the environment, see `docs/api-phase1.md`.

use axum::http::HeaderValue;
use contentera_auth::AuthConfig;
use contentera_core::{Error, Result};
use uuid::Uuid;

/// Default maximum request body (2 MiB).
pub const DEFAULT_BODY_LIMIT_BYTES: usize = 2 * 1024 * 1024;

/// Default seconds between scheduler passes.
pub const DEFAULT_SCHEDULER_INTERVAL_SECS: u64 = 10;
/// Default most items one scheduler transaction claims.
pub const DEFAULT_SCHEDULER_BATCH: u32 = 100;

/// The background task that publishes and unpublishes items on schedule
/// (`publish_at` / `unpublish_at`, ADR-013). It runs on `all` and `scheduler`
/// nodes, and only on the one that holds the scheduler's PostgreSQL advisory
/// lock (the leader); the others wait to take over ([`crate::leader`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerOptions {
    /// Time between passes; `None` turns the task off on this node (scheduled
    /// items then wait for a node that has it on).
    pub interval: Option<std::time::Duration>,
    /// Most items one pass claims per collection and direction in one
    /// transaction (1 to 1000); a pass repeats until nothing is left due.
    pub batch: u32,
    /// How often a node that is not the leader tries to become it
    /// (`CONTENTERA_LEADER_RETRY_MS`, default 5000): the longest a cluster
    /// goes without a leader after the leader died.
    pub leader_retry: std::time::Duration,
}

/// Default of [`SchedulerOptions::leader_retry`].
pub const DEFAULT_LEADER_RETRY: std::time::Duration = std::time::Duration::from_secs(5);

impl Default for SchedulerOptions {
    fn default() -> Self {
        SchedulerOptions {
            interval: Some(std::time::Duration::from_secs(
                DEFAULT_SCHEDULER_INTERVAL_SECS,
            )),
            batch: DEFAULT_SCHEDULER_BATCH,
            leader_retry: DEFAULT_LEADER_RETRY,
        }
    }
}

impl SchedulerOptions {
    /// `CONTENTERA_SCHEDULER_INTERVAL_SECS` (0 = off), `CONTENTERA_SCHEDULER_BATCH`
    /// and `CONTENTERA_LEADER_RETRY_MS`.
    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>) -> Result<Self> {
        let number = |key: &str| -> Result<Option<u64>> {
            match get(key).filter(|s| !s.trim().is_empty()) {
                None => Ok(None),
                Some(raw) => raw.trim().parse::<u64>().map(Some).map_err(|_| {
                    Error::Config(format!("{key} must be a non-negative number, got '{raw}'"))
                }),
            }
        };
        let secs = number("CONTENTERA_SCHEDULER_INTERVAL_SECS")?
            .unwrap_or(DEFAULT_SCHEDULER_INTERVAL_SECS);
        let batch = match number("CONTENTERA_SCHEDULER_BATCH")? {
            None => DEFAULT_SCHEDULER_BATCH,
            Some(n) if (1..=1000).contains(&n) => n as u32,
            Some(n) => {
                return Err(Error::Config(format!(
                    "CONTENTERA_SCHEDULER_BATCH must be between 1 and 1000, got {n}"
                )));
            }
        };
        let leader_retry = match number("CONTENTERA_LEADER_RETRY_MS")? {
            None => DEFAULT_LEADER_RETRY,
            Some(ms) if ms >= 10 => std::time::Duration::from_millis(ms),
            Some(ms) => {
                return Err(Error::Config(format!(
                    "CONTENTERA_LEADER_RETRY_MS must be at least 10, got {ms}"
                )));
            }
        };
        Ok(SchedulerOptions {
            interval: (secs > 0).then(|| std::time::Duration::from_secs(secs)),
            batch,
            leader_retry,
        })
    }
}

/// What a node serves and runs (ADR-004, ADR-025, ADR-028): `CONTENTERA_ROLE`
/// or `--role`. Every role embeds the whole engine; a role only decides which
/// routes are reachable and which background jobs run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ServiceRole {
    /// Everything: REST, GraphQL, SOAP, MCP, omni, the admin bootstrap and
    /// every background job. The default, and the only way to run one process.
    #[default]
    All,
    /// The public and admin API: REST (login and admin included), GraphQL,
    /// SOAP and `/openapi.json`. No `/mcp`, no `/omni`, no background job.
    Api,
    /// Background jobs only: omni deliveries, the hybrid repair, the token and
    /// idempotency purges and the change event relay. Serves the operational
    /// routes only.
    Worker,
    /// Scheduled publishing, with one active leader in the cluster (a
    /// PostgreSQL advisory lock). Serves the operational routes only.
    Scheduler,
    /// The agent runtime: `/mcp` (toolsets and micro servers included) and the
    /// routes an agent calls about itself (`/agents/me`, `/agents/me/usage`).
    Agent,
    /// Omnichannel publishing: the `/omni` API and the delivery worker.
    Omni,
    /// Only `/mcp` (toolsets and micro servers included) with `/health`,
    /// `/ready` and `/metrics`; the engine is embedded but no other protocol
    /// is served and no scheduled job runs. Stateless: several such nodes
    /// share PostgreSQL and, for agent budgets, Valkey.
    Mcp,
    /// Database Connect as a service of its own (ADR-036): the only nodes
    /// with a database connection, which the others reach at
    /// `CONTENTERA_CONNECT_URL`. They also make the backups. Serves the
    /// operational routes only, besides that service.
    Connect,
}

/// Every role, in the order of the help text.
pub const ROLES: [ServiceRole; 8] = [
    ServiceRole::All,
    ServiceRole::Api,
    ServiceRole::Worker,
    ServiceRole::Scheduler,
    ServiceRole::Agent,
    ServiceRole::Omni,
    ServiceRole::Mcp,
    ServiceRole::Connect,
];

impl ServiceRole {
    pub fn parse(raw: &str) -> std::result::Result<Self, String> {
        let raw = raw.trim().to_ascii_lowercase();
        if raw.is_empty() {
            return Ok(ServiceRole::All);
        }
        ROLES
            .into_iter()
            .find(|r| r.as_str() == raw)
            .ok_or_else(|| format!("unknown role '{raw}' (expected one of {})", Self::names()))
    }

    /// `all, api, worker, ...` for messages.
    pub fn names() -> String {
        ROLES.map(|r| r.as_str()).join(", ")
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ServiceRole::All => "all",
            ServiceRole::Api => "api",
            ServiceRole::Worker => "worker",
            ServiceRole::Scheduler => "scheduler",
            ServiceRole::Agent => "agent",
            ServiceRole::Omni => "omni",
            ServiceRole::Mcp => "mcp",
            ServiceRole::Connect => "connect",
        }
    }

    /// REST, GraphQL, SOAP, login and the admin API; creates the first
    /// administrator.
    pub fn serves_api(self) -> bool {
        matches!(self, ServiceRole::All | ServiceRole::Api)
    }

    /// `/mcp` with its toolsets and micro servers.
    pub fn serves_mcp(self) -> bool {
        matches!(
            self,
            ServiceRole::All | ServiceRole::Agent | ServiceRole::Mcp
        )
    }

    /// The `/omni` API (and the omni engine).
    pub fn serves_omni(self) -> bool {
        matches!(self, ServiceRole::All | ServiceRole::Omni)
    }

    /// The omni delivery worker (deliveries are claimed with `SKIP LOCKED`,
    /// so any number of such nodes may run it).
    pub fn runs_omni_worker(self) -> bool {
        matches!(
            self,
            ServiceRole::All | ServiceRole::Worker | ServiceRole::Omni
        )
    }

    /// The maintenance jobs: token and idempotency purges, the hybrid
    /// repair, the change event relay and its retention purge.
    pub fn runs_maintenance(self) -> bool {
        matches!(self, ServiceRole::All | ServiceRole::Worker)
    }

    /// The backups, on a node with a database connection (one leader among
    /// them).
    pub fn runs_backups(self) -> bool {
        self.runs_maintenance() || self == ServiceRole::Connect
    }

    /// Scheduled publishing (one leader among the nodes that run it).
    pub fn runs_scheduler(self) -> bool {
        matches!(self, ServiceRole::All | ServiceRole::Scheduler)
    }

    /// Agent traffic: the node opens its pool with the `mcp` pool settings
    /// (`CONTENTERA_MCP_DB_*`), so agent load cannot take the connections or
    /// the time of the public API.
    pub fn agent_pool(self) -> bool {
        matches!(self, ServiceRole::Agent | ServiceRole::Mcp)
    }
}

/// Default pool size of an `mcp` node (`CONTENTERA_MCP_DB_MAX_CONNECTIONS`).
pub const DEFAULT_MCP_DB_MAX_CONNECTIONS: u32 = 10;
/// Default `statement_timeout` of an `mcp` node's connections
/// (`CONTENTERA_MCP_DB_STATEMENT_TIMEOUT_MS`).
pub const DEFAULT_MCP_STATEMENT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// The database pool of an `mcp` node: its own size and statement timeout, so
/// agent load cannot take the connections or the time of the public API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpDatabase {
    pub max_connections: u32,
    /// Zero: no timeout.
    pub statement_timeout: std::time::Duration,
}

impl Default for McpDatabase {
    fn default() -> Self {
        McpDatabase {
            max_connections: DEFAULT_MCP_DB_MAX_CONNECTIONS,
            statement_timeout: DEFAULT_MCP_STATEMENT_TIMEOUT,
        }
    }
}

impl McpDatabase {
    /// `CONTENTERA_MCP_DB_MAX_CONNECTIONS` (at least 1) and
    /// `CONTENTERA_MCP_DB_STATEMENT_TIMEOUT_MS` (`0`: none).
    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>) -> Result<Self> {
        let mut out = McpDatabase::default();
        let number = |key: &str| -> Result<Option<u64>> {
            match get(key).filter(|s| !s.trim().is_empty()) {
                None => Ok(None),
                Some(raw) => raw.trim().parse::<u64>().map(Some).map_err(|_| {
                    Error::Config(format!("{key} must be a non-negative number, got '{raw}'"))
                }),
            }
        };
        if let Some(n) = number("CONTENTERA_MCP_DB_MAX_CONNECTIONS")? {
            if n == 0 || n > 10_000 {
                return Err(Error::Config(format!(
                    "CONTENTERA_MCP_DB_MAX_CONNECTIONS must be between 1 and 10000, got {n}"
                )));
            }
            out.max_connections = n as u32;
        }
        if let Some(ms) = number("CONTENTERA_MCP_DB_STATEMENT_TIMEOUT_MS")? {
            out.statement_timeout = std::time::Duration::from_millis(ms);
        }
        Ok(out)
    }
}

/// Which browser origins may call the API.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum CorsPolicy {
    /// No CORS headers at all (same-origin deployments).
    #[default]
    None,
    /// Any origin (development only).
    Permissive,
    /// Exactly these origins.
    Origins(Vec<String>),
}

impl CorsPolicy {
    /// Parse `CONTENTERA_CORS_ORIGINS`: a comma separated list of origins, or `*`.
    /// An empty value means no CORS.
    pub fn parse(raw: &str) -> std::result::Result<Self, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(CorsPolicy::None);
        }
        if raw == "*" {
            return Ok(CorsPolicy::Permissive);
        }
        let origins: Vec<String> = raw
            .split(',')
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if origins.is_empty() {
            return Ok(CorsPolicy::None);
        }
        for o in &origins {
            if o == "*" {
                return Err("'*' cannot be combined with other origins".into());
            }
            HeaderValue::from_str(o).map_err(|_| format!("invalid CORS origin '{o}'"))?;
        }
        Ok(CorsPolicy::Origins(origins))
    }
}

/// Credentials of the administrator to create on first start.
#[derive(Clone)]
pub struct AdminBootstrap {
    pub email: String,
    pub password: String,
}

impl std::fmt::Debug for AdminBootstrap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdminBootstrap")
            .field("email", &self.email)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

/// Everything the HTTP layer needs besides the database and node settings.
#[derive(Debug, Clone)]
pub struct ServerOptions {
    pub auth: AuthConfig,
    pub cors: CorsPolicy,
    pub body_limit: usize,
    /// Longest a request may take (`CONTENTERA_REQUEST_TIMEOUT_SECS`, default 30; `0`: no limit).
    pub request_timeout: std::time::Duration,
    /// Created when the database has no users yet.
    pub admin: Option<AdminBootstrap>,
    /// The GraphQL adapter (`CONTENTERA_GRAPHQL_*`).
    pub graphql: contentera_graphql::GraphqlOptions,
    /// The SOAP adapter (`CONTENTERA_SOAP_*`).
    pub soap: contentera_soap::SoapConfig,
    /// The MCP server (`CONTENTERA_MCP_*`).
    pub mcp: contentera_mcp::McpOptions,
    /// The flex database (`CONTENTERA_FLEX_*`). `None`: flex collections are not
    /// available and creating one is refused.
    pub flex: Option<contentera_flex::FlexConfig>,
    /// Omnichannel publishing (`CONTENTERA_OMNI_*`). `None` (no
    /// `CONTENTERA_OMNI_SECRET_KEY`): `/omni` answers `503 omni_disabled`.
    pub omni: Option<contentera_omni::OmniSettings>,
    /// Scheduled publishing (`CONTENTERA_SCHEDULER_*`).
    pub scheduler: SchedulerOptions,
    /// `Idempotency-Key` records (`CONTENTERA_IDEMPOTENCY_*`, ADR-021).
    pub idempotency: crate::idempotency::IdempotencyOptions,
    /// How often the node replays the flex part of committed hybrid writes
    /// whose flex commit was lost (ADR-023); `None` turns the periodic
    /// repair off (writes still repair their collection first). Default 5 s.
    pub hybrid_repair_interval: Option<std::time::Duration>,
    /// What this node serves (`CONTENTERA_ROLE`, `--role`).
    pub role: ServiceRole,
    /// The pool of an `mcp` or `agent` node (`CONTENTERA_MCP_DB_*`); unused
    /// by the other roles.
    pub mcp_db: McpDatabase,
    /// Valkey (or Redis) for state shared by several nodes: agent budgets
    /// (`CONTENTERA_VALKEY_URL`). `None`: budgets are counted in PostgreSQL.
    pub valkey: Option<crate::valkey::ValkeySettings>,
    /// NATS JetStream for the change events (`CONTENTERA_NATS_URL`, ADR-028).
    /// `None`: no events are written or published.
    pub nats: Option<crate::events::NatsSettings>,
    /// Long jobs (`CONTENTERA_JOBS_*`, `CONTENTERA_NATS_JOBS_*`, ADR-031).
    pub jobs: crate::jobs::JobSettings,
    /// The proxies in front of the server (`CONTENTERA_TRUSTED_PROXIES`):
    /// their `X-Forwarded-For` names the client. Empty: the header is ignored.
    pub trusted_proxies: Vec<ipnet::IpNet>,
    /// Built-in monitoring (`CONTENTERA_MONITORING*`, ADR-033).
    pub monitoring: crate::monitor::MonitoringOptions,
    /// Backups of our own databases (`CONTENTERA_BACKUP_*`). `None`: not set up.
    pub backups: Option<crate::backups::BackupOptions>,
    /// AI providers (`CONTENTERA_AI_*`).
    pub ai: crate::ai::AiOptions,
    /// The assistant's agent service (`CONTENTERA_AGENT_SERVICE_URL`).
    pub agent_service: Option<crate::routes::agent_service::AgentService>,
    /// Database Connect as a service (`CONTENTERA_CONNECT_*`).
    pub connect: crate::connect::ConnectOptions,
}

/// Default of [`ServerOptions::hybrid_repair_interval`].
pub const DEFAULT_HYBRID_REPAIR_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

impl ServerOptions {
    /// Options with sane defaults around an explicit auth configuration.
    pub fn new(auth: AuthConfig) -> Self {
        ServerOptions {
            auth,
            cors: CorsPolicy::None,
            body_limit: DEFAULT_BODY_LIMIT_BYTES,
            request_timeout: crate::state::DEFAULT_REQUEST_TIMEOUT,
            admin: None,
            graphql: contentera_graphql::GraphqlOptions::default(),
            soap: contentera_soap::SoapConfig::default(),
            mcp: contentera_mcp::McpOptions::default(),
            flex: None,
            omni: None,
            scheduler: SchedulerOptions::default(),
            idempotency: crate::idempotency::IdempotencyOptions::default(),
            hybrid_repair_interval: Some(DEFAULT_HYBRID_REPAIR_INTERVAL),
            role: ServiceRole::All,
            mcp_db: McpDatabase::default(),
            valkey: None,
            nats: None,
            jobs: crate::jobs::JobSettings::default(),
            trusted_proxies: Vec::new(),
            monitoring: crate::monitor::MonitoringOptions::default(),
            backups: None,
            ai: crate::ai::AiOptions::default(),
            agent_service: None,
            connect: crate::connect::ConnectOptions::default(),
        }
    }

    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Read the options from an arbitrary key lookup (testable without
    /// touching the process environment).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let dev = matches!(
            get("CONTENTERA_DEV_INSECURE").as_deref().map(str::trim),
            Some("1" | "true" | "TRUE" | "yes")
        );
        let secret_given = get("CONTENTERA_JWT_SECRET").is_some_and(|s| !s.is_empty());
        let role = match get("CONTENTERA_ROLE") {
            Some(raw) => ServiceRole::parse(&raw)
                .map_err(|e| Error::Config(format!("CONTENTERA_ROLE: {e}")))?,
            None => ServiceRole::All,
        };

        // A database service signs nobody in and needs no key for it.
        let auth = if !secret_given && (dev || role == ServiceRole::Connect) {
            if role != ServiceRole::Connect {
                tracing::warn!(
                    "CONTENTERA_DEV_INSECURE=1 and no CONTENTERA_JWT_SECRET: using a random signing key, \
                     all sessions end when the server restarts. Never use this in production"
                );
            }
            // Two v4 UUIDs: 64 hex characters from the OS CSPRNG.
            let random = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
            AuthConfig::from_lookup(|k| {
                if k == "CONTENTERA_JWT_SECRET" {
                    Some(random.clone())
                } else {
                    get(k)
                }
            })
        } else {
            AuthConfig::from_lookup(&get)
        }
        .map_err(|e| Error::Config(e.to_string()))?;

        let cors = match get("CONTENTERA_CORS_ORIGINS").filter(|s| !s.trim().is_empty()) {
            Some(raw) => CorsPolicy::parse(&raw)
                .map_err(|e| Error::Config(format!("CONTENTERA_CORS_ORIGINS: {e}")))?,
            None if dev => CorsPolicy::Permissive,
            None => CorsPolicy::None,
        };

        let body_limit = match get("CONTENTERA_BODY_LIMIT_BYTES").filter(|s| !s.trim().is_empty()) {
            Some(raw) => raw
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| {
                    Error::Config(format!(
                        "CONTENTERA_BODY_LIMIT_BYTES must be a positive number, got '{raw}'"
                    ))
                })?,
            None => DEFAULT_BODY_LIMIT_BYTES,
        };

        let request_timeout = match get("CONTENTERA_REQUEST_TIMEOUT_SECS")
            .filter(|s| !s.trim().is_empty())
        {
            Some(raw) => {
                std::time::Duration::from_secs(raw.trim().parse::<u64>().map_err(|_| {
                    Error::Config(format!(
                        "CONTENTERA_REQUEST_TIMEOUT_SECS must be a number of seconds, got '{raw}'"
                    ))
                })?)
            }
            None => crate::state::DEFAULT_REQUEST_TIMEOUT,
        };

        let admin = match (
            get("CONTENTERA_ADMIN_EMAIL").filter(|s| !s.trim().is_empty()),
            get("CONTENTERA_ADMIN_PASSWORD").filter(|s| !s.is_empty()),
        ) {
            (Some(email), Some(password)) => Some(AdminBootstrap { email, password }),
            (None, None) => None,
            _ => {
                tracing::warn!(
                    "only one of CONTENTERA_ADMIN_EMAIL / CONTENTERA_ADMIN_PASSWORD is set: no administrator will be created"
                );
                None
            }
        };

        let graphql =
            contentera_graphql::GraphqlOptions::from_lookup(&get).map_err(Error::Config)?;
        let soap = contentera_soap::SoapConfig::from_lookup(&get).map_err(Error::Config)?;
        let mut mcp = contentera_mcp::McpOptions::from_lookup(&get).map_err(Error::Config)?;
        // A JSON-RPC body is never larger than any other request body.
        mcp.max_request_bytes = body_limit;
        // Flex is opt-in: only a configured database URL turns it on.
        let flex = match get("CONTENTERA_FLEX_DATABASE_URL").filter(|s| !s.trim().is_empty()) {
            Some(_) => Some(contentera_flex::FlexConfig::from_lookup(&get)?),
            None => None,
        };

        let omni = contentera_omni::OmniSettings::from_lookup(&get).map_err(Error::Config)?;

        Ok(ServerOptions {
            auth,
            cors,
            body_limit,
            request_timeout,
            admin,
            graphql,
            soap,
            mcp,
            flex,
            omni,
            scheduler: SchedulerOptions::from_lookup(&get)?,
            idempotency: crate::idempotency::IdempotencyOptions::from_lookup(&get)?,
            hybrid_repair_interval: Some(DEFAULT_HYBRID_REPAIR_INTERVAL),
            role,
            mcp_db: McpDatabase::from_lookup(&get)?,
            valkey: crate::valkey::ValkeySettings::from_lookup(&get)?,
            nats: crate::events::NatsSettings::from_lookup(&get)?,
            jobs: crate::jobs::JobSettings::from_lookup(&get)?,
            trusted_proxies: crate::client_ip::parse_trusted_proxies(
                &get("CONTENTERA_TRUSTED_PROXIES").unwrap_or_default(),
            )
            .map_err(|e| Error::Config(format!("CONTENTERA_TRUSTED_PROXIES: {e}")))?,
            monitoring: crate::monitor::MonitoringOptions::from_lookup(&get)?,
            backups: crate::backups::BackupOptions::from_lookup(&get)?,
            ai: crate::ai::AiOptions::from_lookup(&get)?,
            agent_service: crate::routes::agent_service::AgentService::from_lookup(&get)?,
            connect: crate::connect::ConnectOptions::from_lookup(&get, role)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn secret_is_required_unless_dev_insecure() {
        assert!(ServerOptions::from_lookup(lookup(&[])).is_err());
        assert!(ServerOptions::from_lookup(lookup(&[("CONTENTERA_DEV_INSECURE", "0")])).is_err());
        let dev = ServerOptions::from_lookup(lookup(&[("CONTENTERA_DEV_INSECURE", "1")])).unwrap();
        // dev mode: permissive CORS unless configured otherwise
        assert_eq!(dev.cors, CorsPolicy::Permissive);
        // a too short secret is refused even in dev mode
        assert!(
            ServerOptions::from_lookup(lookup(&[
                ("CONTENTERA_DEV_INSECURE", "1"),
                ("CONTENTERA_JWT_SECRET", "short")
            ]))
            .is_err()
        );
    }

    #[test]
    fn production_defaults() {
        let o = ServerOptions::from_lookup(lookup(&[("CONTENTERA_JWT_SECRET", SECRET)])).unwrap();
        assert_eq!(o.cors, CorsPolicy::None);
        assert_eq!(o.body_limit, 2 * 1024 * 1024);
        assert!(o.admin.is_none());
    }

    #[test]
    fn overrides_and_admin_bootstrap() {
        let o = ServerOptions::from_lookup(lookup(&[
            ("CONTENTERA_JWT_SECRET", SECRET),
            (
                "CONTENTERA_CORS_ORIGINS",
                "https://a.example, https://b.example/",
            ),
            ("CONTENTERA_BODY_LIMIT_BYTES", "1024"),
            ("CONTENTERA_ADMIN_EMAIL", "root@example.com"),
            ("CONTENTERA_ADMIN_PASSWORD", "a long enough password"),
        ]))
        .unwrap();
        assert_eq!(
            o.cors,
            CorsPolicy::Origins(vec!["https://a.example".into(), "https://b.example".into()])
        );
        assert_eq!(o.body_limit, 1024);
        let admin = o.admin.unwrap();
        assert_eq!(admin.email, "root@example.com");
        assert!(!format!("{admin:?}").contains("long enough"));
        assert!(
            ServerOptions::from_lookup(lookup(&[
                ("CONTENTERA_JWT_SECRET", SECRET),
                ("CONTENTERA_BODY_LIMIT_BYTES", "0")
            ]))
            .is_err()
        );
    }

    #[test]
    fn request_timeout_setting() {
        let o = ServerOptions::from_lookup(lookup(&[("CONTENTERA_JWT_SECRET", SECRET)])).unwrap();
        assert_eq!(o.request_timeout, std::time::Duration::from_secs(30));
        let o = ServerOptions::from_lookup(lookup(&[
            ("CONTENTERA_JWT_SECRET", SECRET),
            ("CONTENTERA_REQUEST_TIMEOUT_SECS", "0"),
        ]))
        .unwrap();
        assert!(o.request_timeout.is_zero());
        assert!(
            ServerOptions::from_lookup(lookup(&[
                ("CONTENTERA_JWT_SECRET", SECRET),
                ("CONTENTERA_REQUEST_TIMEOUT_SECS", "soon"),
            ]))
            .is_err()
        );
    }

    #[test]
    fn half_configured_admin_is_ignored() {
        let o = ServerOptions::from_lookup(lookup(&[
            ("CONTENTERA_JWT_SECRET", SECRET),
            ("CONTENTERA_ADMIN_EMAIL", "root@example.com"),
        ]))
        .unwrap();
        assert!(o.admin.is_none());
    }

    #[test]
    fn flex_is_only_on_when_a_database_is_configured() {
        let o = ServerOptions::from_lookup(lookup(&[("CONTENTERA_JWT_SECRET", SECRET)])).unwrap();
        assert!(o.flex.is_none());
        let o = ServerOptions::from_lookup(lookup(&[
            ("CONTENTERA_JWT_SECRET", SECRET),
            ("CONTENTERA_FLEX_DATABASE_URL", "postgres://u@h/flex"),
            ("CONTENTERA_FLEX_DB_MAX_CONNECTIONS", "3"),
        ]))
        .unwrap();
        let f = o.flex.unwrap();
        assert_eq!(f.database_url, "postgres://u@h/flex");
        assert_eq!(f.max_connections, 3);
        // an empty value counts as not configured; other flex settings alone do not enable it
        let o = ServerOptions::from_lookup(lookup(&[
            ("CONTENTERA_JWT_SECRET", SECRET),
            ("CONTENTERA_FLEX_DATABASE_URL", "  "),
            ("CONTENTERA_FLEX_DB_MAX_CONNECTIONS", "3"),
        ]))
        .unwrap();
        assert!(o.flex.is_none());
        // a bad flex setting is a startup error once flex is configured
        assert!(
            ServerOptions::from_lookup(lookup(&[
                ("CONTENTERA_JWT_SECRET", SECRET),
                ("CONTENTERA_FLEX_DATABASE_URL", "postgres://u@h/flex"),
                ("CONTENTERA_FLEX_DB_MAX_CONNECTIONS", "0"),
            ]))
            .is_err()
        );
    }

    #[test]
    fn scheduler_options() {
        let o = ServerOptions::from_lookup(lookup(&[("CONTENTERA_JWT_SECRET", SECRET)])).unwrap();
        assert_eq!(o.scheduler, SchedulerOptions::default());
        let o = ServerOptions::from_lookup(lookup(&[
            ("CONTENTERA_JWT_SECRET", SECRET),
            ("CONTENTERA_SCHEDULER_INTERVAL_SECS", "0"),
            ("CONTENTERA_SCHEDULER_BATCH", "5"),
        ]))
        .unwrap();
        assert_eq!(o.scheduler.interval, None);
        assert_eq!(o.scheduler.batch, 5);
        assert_eq!(o.scheduler.leader_retry, DEFAULT_LEADER_RETRY);
        for (k, v) in [
            ("CONTENTERA_SCHEDULER_INTERVAL_SECS", "soon"),
            ("CONTENTERA_SCHEDULER_BATCH", "0"),
            ("CONTENTERA_SCHEDULER_BATCH", "1001"),
            ("CONTENTERA_LEADER_RETRY_MS", "5"),
        ] {
            assert!(
                ServerOptions::from_lookup(lookup(&[("CONTENTERA_JWT_SECRET", SECRET), (k, v)]))
                    .is_err(),
                "{k}={v}"
            );
        }
    }

    #[test]
    fn role_and_mcp_database() {
        let o = ServerOptions::from_lookup(lookup(&[("CONTENTERA_JWT_SECRET", SECRET)])).unwrap();
        assert_eq!(o.role, ServiceRole::All);
        assert_eq!(o.mcp_db, McpDatabase::default());
        assert!(o.valkey.is_none());
        let o = ServerOptions::from_lookup(lookup(&[
            ("CONTENTERA_JWT_SECRET", SECRET),
            ("CONTENTERA_ROLE", " MCP "),
            ("CONTENTERA_MCP_DB_MAX_CONNECTIONS", "4"),
            ("CONTENTERA_MCP_DB_STATEMENT_TIMEOUT_MS", "0"),
            ("CONTENTERA_VALKEY_URL", "redis://127.0.0.1:6379/2"),
        ]))
        .unwrap();
        assert_eq!(o.role, ServiceRole::Mcp);
        for r in ROLES {
            assert_eq!(ServiceRole::parse(r.as_str()), Ok(r));
        }
        assert_eq!(ServiceRole::parse(" Worker "), Ok(ServiceRole::Worker));
        assert_eq!(o.mcp_db.max_connections, 4);
        assert!(o.mcp_db.statement_timeout.is_zero());
        assert_eq!(o.valkey.unwrap().url, "redis://127.0.0.1:6379/2");
        for (k, v) in [
            ("CONTENTERA_ROLE", "apis"),
            ("CONTENTERA_MCP_DB_MAX_CONNECTIONS", "0"),
            ("CONTENTERA_MCP_DB_STATEMENT_TIMEOUT_MS", "soon"),
            ("CONTENTERA_VALKEY_URL", "http://example.com"),
        ] {
            assert!(
                ServerOptions::from_lookup(lookup(&[("CONTENTERA_JWT_SECRET", SECRET), (k, v)]))
                    .is_err(),
                "{k}={v}"
            );
        }
    }

    #[test]
    fn cors_parse() {
        assert_eq!(CorsPolicy::parse("").unwrap(), CorsPolicy::None);
        assert_eq!(CorsPolicy::parse("*").unwrap(), CorsPolicy::Permissive);
        assert!(CorsPolicy::parse("https://a.example,*").is_err());
        assert!(CorsPolicy::parse("bad\nvalue").is_err());
    }
}
