//! Configuration: a YAML file (`CONTENTERA_GATEWAY_CONFIG`) and environment
//! overrides (`CONTENTERA_GATEWAY_*`).
//!
//! ```yaml
//! listen: 0.0.0.0:8080
//! pools:
//!   api: ["api-1:8080", "api-2:8080"]
//!   mcp:
//!     - { name: mcp-a, address: "10.0.0.7:8080" }
//! # routes: optional, replaces the default table
//! health: { interval_ms: 1000, timeout_ms: 1000 }
//! upstream: { connect_timeout_ms: 1000, max_attempts: 3 }
//! shutdown_grace_secs: 10
//! ```

use std::{collections::BTreeMap, path::Path, time::Duration};

use serde::Deserialize;

/// Environment variable naming the YAML file.
pub const CONFIG_ENV: &str = "CONTENTERA_GATEWAY_CONFIG";

#[derive(Debug, Clone, PartialEq)]
pub struct GatewayConfig {
    /// Where the gateway listens.
    pub listen: String,
    /// Pool name to upstreams, in configuration order.
    pub pools: BTreeMap<String, Vec<UpstreamConfig>>,
    /// Path prefixes to pools; the first matching prefix wins.
    pub routes: Vec<RouteConfig>,
    /// Pools of a path no route matches.
    pub default_pools: Vec<String>,
    pub health: HealthConfig,
    pub connect_timeout: Duration,
    /// Attempts per request, the first one included.
    pub max_attempts: u32,
    /// Prefer the nodes at the newest schema version seen in a pool.
    pub pin_newest: bool,
    /// Add `X-Contentera-Upstream: <name>` to responses (debugging, tests).
    pub expose_upstream: bool,
    /// Worker threads of the proxy engine.
    pub threads: usize,
    /// On SIGTERM, how long requests in flight (streams included) may take
    /// to finish.
    pub shutdown_grace: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpstreamConfig {
    pub name: String,
    /// `host:port`; resolved by the health poller.
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteConfig {
    /// A path prefix that matches whole segments: `/mcp` matches `/mcp` and
    /// `/mcp/t/x`, not `/mcpx`.
    pub prefix: String,
    /// Pools in order of preference: the first one with a ready node serves.
    pub pools: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HealthConfig {
    pub interval: Duration,
    pub timeout: Duration,
}

/// The routes of the service roles (ADR-028): `/mcp` to `mcp` nodes (or
/// `agent` nodes, which serve it too), an agent's own routes to `agent` nodes
/// (or `api`, which serves them too), `/omni` to `omni` nodes, the rest to `api`.
pub fn default_routes() -> Vec<RouteConfig> {
    let r = |prefix: &str, pools: &[&str]| RouteConfig {
        prefix: prefix.to_string(),
        pools: pools.iter().map(|p| p.to_string()).collect(),
    };
    vec![
        r("/mcp", &["mcp", "agent"]),
        r("/agents/me", &["agent", "api"]),
        r("/omni", &["omni"]),
    ]
}

impl Default for GatewayConfig {
    fn default() -> Self {
        GatewayConfig {
            listen: "127.0.0.1:8090".to_string(),
            pools: BTreeMap::new(),
            routes: default_routes(),
            default_pools: vec!["api".to_string()],
            health: HealthConfig {
                interval: Duration::from_millis(1000),
                timeout: Duration::from_millis(1000),
            },
            connect_timeout: Duration::from_millis(1000),
            max_attempts: 3,
            pin_newest: true,
            expose_upstream: false,
            threads: 2,
            shutdown_grace: Duration::from_secs(10),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

// --- the file format ---------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    listen: Option<String>,
    #[serde(default)]
    pools: BTreeMap<String, Vec<FileUpstream>>,
    routes: Option<Vec<RouteConfig>>,
    default_pools: Option<Vec<String>>,
    health: Option<FileHealth>,
    upstream: Option<FileUpstreamOpts>,
    pin_newest: Option<bool>,
    expose_upstream: Option<bool>,
    threads: Option<usize>,
    shutdown_grace_secs: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum FileUpstream {
    Address(String),
    Named { name: String, address: String },
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileHealth {
    interval_ms: Option<u64>,
    timeout_ms: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileUpstreamOpts {
    connect_timeout_ms: Option<u64>,
    max_attempts: Option<u32>,
}

fn upstreams_of(pool: &str, list: Vec<FileUpstream>) -> Vec<UpstreamConfig> {
    list.into_iter()
        .enumerate()
        .map(|(i, u)| match u {
            FileUpstream::Address(address) => UpstreamConfig {
                name: format!("{pool}-{}", i + 1),
                address,
            },
            FileUpstream::Named { name, address } => UpstreamConfig { name, address },
        })
        .collect()
}

/// `a:1,b:2` or `name=a:1,b:2` (the env form of a pool).
fn parse_upstream_list(pool: &str, text: &str) -> Vec<UpstreamConfig> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
        .map(|(i, s)| match s.split_once('=') {
            Some((name, address)) => UpstreamConfig {
                name: name.trim().to_string(),
                address: address.trim().to_string(),
            },
            None => UpstreamConfig {
                name: format!("{pool}-{}", i + 1),
                address: s.to_string(),
            },
        })
        .collect()
}

impl GatewayConfig {
    /// Parse a YAML document over the defaults.
    pub fn from_yaml(text: &str) -> Result<GatewayConfig, ConfigError> {
        let file: FileConfig = if text.trim().is_empty() {
            FileConfig::default()
        } else {
            serde_saphyr::from_str(text).map_err(|e| ConfigError(format!("gateway config: {e}")))?
        };
        let mut cfg = GatewayConfig::default();
        if let Some(l) = file.listen {
            cfg.listen = l;
        }
        cfg.pools = file
            .pools
            .into_iter()
            .map(|(name, list)| {
                let ups = upstreams_of(&name, list);
                (name, ups)
            })
            .collect();
        if let Some(r) = file.routes {
            cfg.routes = r;
        }
        if let Some(d) = file.default_pools {
            cfg.default_pools = d;
        }
        if let Some(h) = file.health {
            if let Some(ms) = h.interval_ms {
                cfg.health.interval = Duration::from_millis(ms);
            }
            if let Some(ms) = h.timeout_ms {
                cfg.health.timeout = Duration::from_millis(ms);
            }
        }
        if let Some(u) = file.upstream {
            if let Some(ms) = u.connect_timeout_ms {
                cfg.connect_timeout = Duration::from_millis(ms);
            }
            if let Some(n) = u.max_attempts {
                cfg.max_attempts = n;
            }
        }
        if let Some(b) = file.pin_newest {
            cfg.pin_newest = b;
        }
        if let Some(b) = file.expose_upstream {
            cfg.expose_upstream = b;
        }
        if let Some(t) = file.threads {
            cfg.threads = t;
        }
        if let Some(g) = file.shutdown_grace_secs {
            cfg.shutdown_grace = Duration::from_secs(g);
        }
        Ok(cfg)
    }

    /// Apply `CONTENTERA_GATEWAY_*` overrides read through `var`:
    /// `LISTEN`, `POOL_<NAME>` (a comma separated list of `host:port` or
    /// `name=host:port`, replacing the pool; `<NAME>` is lower-cased),
    /// `HEALTH_INTERVAL_MS`, `HEALTH_TIMEOUT_MS`, `CONNECT_TIMEOUT_MS`,
    /// `MAX_ATTEMPTS`, `PIN_NEWEST`, `EXPOSE_UPSTREAM`, `THREADS`,
    /// `SHUTDOWN_GRACE_SECS`.
    pub fn apply_env(
        &mut self,
        vars: impl IntoIterator<Item = (String, String)>,
    ) -> Result<(), ConfigError> {
        const P: &str = "CONTENTERA_GATEWAY_";
        for (k, v) in vars {
            let Some(key) = k.strip_prefix(P) else {
                continue;
            };
            let bad = |what: &str| ConfigError(format!("{k}={v}: {what}"));
            let ms = || {
                v.trim()
                    .parse::<u64>()
                    .map_err(|_| bad("not a number of ms"))
            };
            let flag = || match v.trim() {
                "1" | "true" | "yes" | "on" => Ok(true),
                "0" | "false" | "no" | "off" => Ok(false),
                _ => Err(bad("not a boolean")),
            };
            match key {
                "CONFIG" => {}
                "LISTEN" => self.listen = v.trim().to_string(),
                "HEALTH_INTERVAL_MS" => self.health.interval = Duration::from_millis(ms()?),
                "HEALTH_TIMEOUT_MS" => self.health.timeout = Duration::from_millis(ms()?),
                "CONNECT_TIMEOUT_MS" => self.connect_timeout = Duration::from_millis(ms()?),
                "MAX_ATTEMPTS" => {
                    self.max_attempts = v.trim().parse().map_err(|_| bad("not a number"))?
                }
                "PIN_NEWEST" => self.pin_newest = flag()?,
                "EXPOSE_UPSTREAM" => self.expose_upstream = flag()?,
                "THREADS" => self.threads = v.trim().parse().map_err(|_| bad("not a number"))?,
                "SHUTDOWN_GRACE_SECS" => {
                    self.shutdown_grace = Duration::from_secs(
                        v.trim()
                            .parse()
                            .map_err(|_| bad("not a number of seconds"))?,
                    )
                }
                _ => match key.strip_prefix("POOL_") {
                    Some(name) if !name.is_empty() => {
                        let name = name.to_ascii_lowercase();
                        let list = parse_upstream_list(&name, &v);
                        self.pools.insert(name, list);
                    }
                    _ => return Err(bad("unknown setting")),
                },
            }
        }
        Ok(())
    }

    /// The file named by `CONTENTERA_GATEWAY_CONFIG` (if any), then the
    /// environment, then validation.
    pub fn load() -> Result<GatewayConfig, ConfigError> {
        let mut cfg = match std::env::var(CONFIG_ENV) {
            Ok(path) if !path.trim().is_empty() => Self::from_file(Path::new(path.trim()))?,
            _ => GatewayConfig::default(),
        };
        cfg.apply_env(std::env::vars())?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn from_file(path: &Path) -> Result<GatewayConfig, ConfigError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| ConfigError(format!("{}: {e}", path.display())))?;
        Self::from_yaml(&text)
    }

    /// Reject what cannot work: no upstream at all, a route to a pool that
    /// is not configured and has no fallback, duplicate upstream names, odd
    /// timeouts.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let err = |m: String| Err(ConfigError(m));
        if self.pools.values().all(Vec::is_empty) {
            return err("no upstream configured (pools, or CONTENTERA_GATEWAY_POOL_<ROLE>)".into());
        }
        let mut names = std::collections::BTreeSet::new();
        for (pool, ups) in &self.pools {
            for u in ups {
                if u.address.trim().is_empty() || !u.address.contains(':') {
                    return err(format!(
                        "pool {pool}: upstream {} has no host:port address",
                        u.name
                    ));
                }
                if !names.insert(u.name.as_str()) {
                    return err(format!("upstream name {} is used twice", u.name));
                }
            }
        }
        for r in &self.routes {
            if !r.prefix.starts_with('/') {
                return err(format!("route prefix {:?} must start with /", r.prefix));
            }
            if r.pools.is_empty() {
                return err(format!("route {} names no pool", r.prefix));
            }
        }
        if self.default_pools.is_empty() {
            return err("default_pools is empty".into());
        }
        if self.max_attempts == 0 {
            return err("max_attempts must be at least 1".into());
        }
        if self.health.interval.is_zero() || self.health.timeout.is_zero() {
            return err("health interval and timeout must be above 0".into());
        }
        if self.threads == 0 {
            return err("threads must be at least 1".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn yaml_with_both_upstream_forms_and_defaults_for_the_rest() {
        let cfg = GatewayConfig::from_yaml(
            r#"
listen: 0.0.0.0:9000
pools:
  api: ["10.0.0.1:8080", "10.0.0.2:8080"]
  mcp:
    - { name: mcp-a, address: "10.0.0.7:8080" }
health:
  interval_ms: 250
upstream:
  max_attempts: 2
expose_upstream: true
"#,
        )
        .unwrap();
        assert_eq!(cfg.listen, "0.0.0.0:9000");
        assert_eq!(
            cfg.pools["api"],
            vec![
                UpstreamConfig {
                    name: "api-1".into(),
                    address: "10.0.0.1:8080".into()
                },
                UpstreamConfig {
                    name: "api-2".into(),
                    address: "10.0.0.2:8080".into()
                },
            ]
        );
        assert_eq!(cfg.pools["mcp"][0].name, "mcp-a");
        assert_eq!(cfg.health.interval, Duration::from_millis(250));
        assert_eq!(cfg.health.timeout, Duration::from_millis(1000));
        assert_eq!(cfg.max_attempts, 2);
        assert!(cfg.expose_upstream && cfg.pin_newest);
        assert_eq!(cfg.routes, default_routes());
        assert_eq!(cfg.default_pools, vec!["api".to_string()]);
        cfg.validate().unwrap();
    }

    #[test]
    fn custom_routes_replace_the_defaults_and_unknown_keys_are_refused() {
        let cfg = GatewayConfig::from_yaml(
            "pools: {all: ['n:1']}\nroutes:\n  - {prefix: /x, pools: [all]}\ndefault_pools: [all]\n",
        )
        .unwrap();
        assert_eq!(cfg.routes.len(), 1);
        assert_eq!(cfg.default_pools, vec!["all".to_string()]);
        assert!(GatewayConfig::from_yaml("listn: x").is_err());
        assert!(GatewayConfig::from_yaml("health: {interval: 3}").is_err());
    }

    #[test]
    fn environment_overrides_the_file() {
        let mut cfg = GatewayConfig::from_yaml("pools: {api: ['a:1']}").unwrap();
        cfg.apply_env(env(&[
            ("CONTENTERA_GATEWAY_LISTEN", "127.0.0.1:1"),
            ("CONTENTERA_GATEWAY_POOL_API", "x=b:2, c:3"),
            ("CONTENTERA_GATEWAY_POOL_MCP", "m:4"),
            ("CONTENTERA_GATEWAY_HEALTH_INTERVAL_MS", "100"),
            ("CONTENTERA_GATEWAY_MAX_ATTEMPTS", "5"),
            ("CONTENTERA_GATEWAY_EXPOSE_UPSTREAM", "true"),
            ("CONTENTERA_GATEWAY_PIN_NEWEST", "off"),
            ("CONTENTERA_GATEWAY_SHUTDOWN_GRACE_SECS", "3"),
            ("CONTENTERA_GATEWAY_CONFIG", "/ignored/here"),
            ("UNRELATED", "x"),
        ]))
        .unwrap();
        assert_eq!(cfg.listen, "127.0.0.1:1");
        let api: Vec<_> = cfg.pools["api"]
            .iter()
            .map(|u| (u.name.as_str(), u.address.as_str()))
            .collect();
        assert_eq!(api, vec![("x", "b:2"), ("api-2", "c:3")]);
        assert_eq!(cfg.pools["mcp"][0].name, "mcp-1");
        assert_eq!(cfg.health.interval, Duration::from_millis(100));
        assert_eq!(cfg.max_attempts, 5);
        assert!(cfg.expose_upstream);
        assert!(!cfg.pin_newest);
        assert_eq!(cfg.shutdown_grace, Duration::from_secs(3));
        cfg.validate().unwrap();

        let mut cfg = GatewayConfig::default();
        assert!(
            cfg.apply_env(env(&[("CONTENTERA_GATEWAY_MAX_ATTEMPTS", "many")]))
                .is_err()
        );
        assert!(
            cfg.apply_env(env(&[("CONTENTERA_GATEWAY_TYPO", "1")]))
                .is_err()
        );
    }

    #[test]
    fn validation_catches_what_cannot_work() {
        assert!(GatewayConfig::default().validate().is_err(), "no upstream");
        let ok = GatewayConfig::from_yaml("pools: {api: ['a:1']}").unwrap();
        ok.validate().unwrap();
        let mut c = ok.clone();
        c.pools
            .insert("mcp".into(), parse_upstream_list("mcp", "api-1=b:2"));
        assert!(c.validate().is_err(), "duplicate name");
        let mut c = ok.clone();
        c.pools
            .insert("mcp".into(), parse_upstream_list("mcp", "nohost"));
        assert!(c.validate().is_err(), "no port");
        let mut c = ok.clone();
        c.max_attempts = 0;
        assert!(c.validate().is_err());
        let mut c = ok.clone();
        c.routes.push(RouteConfig {
            prefix: "x".into(),
            pools: vec!["api".into()],
        });
        assert!(c.validate().is_err(), "relative prefix");
    }
}
