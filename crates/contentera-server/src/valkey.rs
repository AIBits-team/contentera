//! Valkey (or any server speaking the Redis protocol) for state that several
//! nodes share and that does not belong in PostgreSQL: the daily agent
//! budgets of ADR-015, counted with one atomic script per call
//! (`CONTENTERA_VALKEY_URL`, ADR-025), and the login throttle, the revoked
//! sessions and the permission change broadcast of ADR-027
//! ([`crate::cluster`]).
//!
//! Without a URL nothing here runs and budgets stay in PostgreSQL
//! (`ochna_agent_usage`), which is exact across nodes too, at the price of one
//! row-locking upsert per counted call.

use std::{collections::HashMap, time::Duration};

use chrono::{DateTime, NaiveDate, Utc};
use contentera_auth::{AgentUsage, Budget, BudgetOutcome, BudgetUse, next_reset};
use contentera_core::{Error, Result};
use fred::prelude::*;
use uuid::Uuid;

/// Default most time one Valkey command may take (`CONTENTERA_VALKEY_TIMEOUT_MS`).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(1000);
/// Default prefix of every key (`CONTENTERA_VALKEY_KEY_PREFIX`), so one Valkey
/// can serve several installations.
pub const DEFAULT_KEY_PREFIX: &str = "contentera:";
/// How long a day's counters are kept after their last change. Only today's
/// are read; the margin covers clock skew between nodes around midnight.
const COUNTER_TTL_SECS: i64 = 3 * 24 * 3600;

/// Connection settings.
#[derive(Clone, PartialEq, Eq)]
pub struct ValkeySettings {
    /// `redis://[user:password@]host[:port][/db]`, `rediss://` for TLS;
    /// `valkey://` and `valkeys://` are accepted as the same.
    pub url: String,
    pub key_prefix: String,
    /// Bound of one command, connection waits included.
    pub timeout: Duration,
}

impl std::fmt::Debug for ValkeySettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // the URL may carry a password
        let redacted = match self.url.split_once('@') {
            Some((head, tail)) => match head.split_once("://") {
                Some((scheme, _)) => format!("{scheme}://[REDACTED]@{tail}"),
                None => "[REDACTED]".into(),
            },
            None => self.url.clone(),
        };
        f.debug_struct("ValkeySettings")
            .field("url", &redacted)
            .field("key_prefix", &self.key_prefix)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl ValkeySettings {
    pub fn new(url: impl Into<String>) -> Self {
        ValkeySettings {
            url: url.into(),
            key_prefix: DEFAULT_KEY_PREFIX.into(),
            timeout: DEFAULT_TIMEOUT,
        }
    }

    /// `CONTENTERA_VALKEY_URL` (unset or empty: no Valkey),
    /// `CONTENTERA_VALKEY_KEY_PREFIX`, `CONTENTERA_VALKEY_TIMEOUT_MS`.
    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>) -> Result<Option<Self>> {
        let Some(url) = get("CONTENTERA_VALKEY_URL").filter(|s| !s.trim().is_empty()) else {
            return Ok(None);
        };
        let mut s = ValkeySettings::new(url.trim());
        client_config(&s.url)?;
        if let Some(p) = get("CONTENTERA_VALKEY_KEY_PREFIX") {
            s.key_prefix = p.trim().to_string();
        }
        if let Some(raw) = get("CONTENTERA_VALKEY_TIMEOUT_MS").filter(|s| !s.trim().is_empty()) {
            let ms = raw
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|ms| *ms > 0)
                .ok_or_else(|| {
                    Error::Config(format!(
                        "CONTENTERA_VALKEY_TIMEOUT_MS must be a positive number, got '{raw}'"
                    ))
                })?;
            s.timeout = Duration::from_millis(ms);
        }
        Ok(Some(s))
    }
}

fn client_config(url: &str) -> Result<Config> {
    let url = if let Some(rest) = url.strip_prefix("valkey://") {
        format!("redis://{rest}")
    } else if let Some(rest) = url.strip_prefix("valkeys://") {
        format!("rediss://{rest}")
    } else {
        url.to_string()
    };
    if !(url.starts_with("redis://") || url.starts_with("rediss://")) {
        return Err(Error::Config(
            "CONTENTERA_VALKEY_URL must start with redis://, rediss://, valkey:// or valkeys://"
                .into(),
        ));
    }
    Config::from_url(&url).map_err(|e| Error::Config(format!("CONTENTERA_VALKEY_URL: {e}")))
}

/// The Valkey connection of a node. Commands are bounded by the configured
/// timeout; while the server is unreachable the client reconnects in the
/// background and calls fail fast with [`Unavailable`].
pub struct Valkey {
    client: Client,
    prefix: String,
    /// To open the separate connection a pub/sub subscriber needs.
    config: Config,
    timeout: Duration,
}

/// Valkey could not be asked (down, unreachable, too slow).
#[derive(Debug)]
pub struct Unavailable(pub String);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "valkey unavailable: {}", self.0)
    }
}

/// Count one call: `KEYS[1]` the agent's hash for the day; `ARGV` = the
/// counter, its refusal counter, the limit (`-1`: none), the token limit
/// (`-1`: none), the TTL. The token budget is checked first, as in
/// PostgreSQL. Answers `{outcome, used, denied}`: `0` granted, `1` refused by
/// the budget itself, `2` refused by the token budget (`used`/`denied` are
/// then the tokens and the token refusals).
const CONSUME: &str = r"
local key = KEYS[1]
local function num(f) return tonumber(redis.call('HGET', key, f) or '0') end
local limit, tok_limit = tonumber(ARGV[3]), tonumber(ARGV[4])
local tokens = num('tokens')
local outcome, a, b
if tok_limit >= 0 and tokens >= tok_limit then
  b = redis.call('HINCRBY', key, 'tokens_denied', 1)
  outcome, a = 2, tokens
else
  local used = num(ARGV[1])
  if limit >= 0 and used >= limit then
    b = redis.call('HINCRBY', key, ARGV[2], 1)
    outcome, a = 1, used
  else
    a = redis.call('HINCRBY', key, ARGV[1], 1)
    b = num(ARGV[2])
    outcome = 0
  end
end
redis.call('EXPIRE', key, tonumber(ARGV[5]))
return {outcome, a, b}
";

/// Add reported tokens: `ARGV` = the tokens, the TTL. Answers `{tokens,
/// tokens_denied}`.
const ADD_TOKENS: &str = r"
local t = redis.call('HINCRBY', KEYS[1], 'tokens', tonumber(ARGV[1]))
redis.call('EXPIRE', KEYS[1], tonumber(ARGV[2]))
return {t, tonumber(redis.call('HGET', KEYS[1], 'tokens_denied') or '0')}
";

fn used_field(b: Budget) -> &'static str {
    match b {
        Budget::Proposals => "proposals",
        Budget::ToolCalls => "tool_calls",
        Budget::Tokens => "tokens",
    }
}

fn denied_field(b: Budget) -> &'static str {
    match b {
        Budget::Proposals => "proposals_denied",
        Budget::ToolCalls => "tool_calls_denied",
        Budget::Tokens => "tokens_denied",
    }
}

/// The agent's limits, as stored on the agent (`None`: unlimited).
#[derive(Debug, Clone, Copy, Default)]
pub struct Limits {
    pub proposals: Option<i64>,
    pub tool_calls: Option<i64>,
    pub tokens: Option<i64>,
}

impl Limits {
    fn of(self, b: Budget) -> Option<i64> {
        match b {
            Budget::Proposals => self.proposals,
            Budget::ToolCalls => self.tool_calls,
            Budget::Tokens => self.tokens,
        }
    }
}

impl Valkey {
    /// Create the client and start connecting in the background: a node
    /// starts while Valkey is down (agent calls that need it answer 503 until
    /// it is back).
    pub fn connect(settings: &ValkeySettings) -> Result<Valkey> {
        let config = client_config(&settings.url)?;
        let timeout = settings.timeout;
        let client = Self::builder(config.clone(), timeout)
            .build()
            .map_err(|e| Error::Config(format!("valkey client: {e}")))?;
        let _connection = client.connect();
        Ok(Valkey {
            client,
            prefix: settings.key_prefix.clone(),
            config,
            timeout,
        })
    }

    fn builder(config: Config, timeout: Duration) -> Builder {
        let mut b = Builder::from_config(config);
        b.with_config(|c| {
            // keep reconnecting instead of failing the first connection
            c.fail_fast = false;
        })
        .with_connection_config(|c| {
            c.connection_timeout = timeout.max(Duration::from_millis(500));
            c.internal_command_timeout = timeout;
            // a counted call is never sent twice
            c.max_command_attempts = 1;
        })
        .with_performance_config(|p| {
            p.default_command_timeout = timeout;
        })
        .set_policy(ReconnectPolicy::new_exponential(0, 100, 2000, 2));
        b
    }

    /// The client (commands of [`crate::cluster`]).
    pub(crate) fn client(&self) -> &Client {
        &self.client
    }

    /// `prefix` + `rest`.
    pub(crate) fn prefixed(&self, rest: &str) -> String {
        format!("{}{rest}", self.prefix)
    }

    /// A new subscriber connection (pub/sub needs its own), connecting in
    /// the background.
    pub(crate) fn subscriber(&self) -> Result<fred::clients::SubscriberClient> {
        Self::builder(self.config.clone(), self.timeout)
            .build_subscriber_client()
            .map_err(|e| Error::Config(format!("valkey subscriber: {e}")))
    }

    /// Whether the connection is up right now.
    pub fn is_connected(&self) -> bool {
        self.client.is_connected()
    }

    /// Close the connection (shutdown).
    pub async fn quit(&self) {
        let _ = self.client.quit().await;
    }

    fn key(&self, agent: Uuid, day: NaiveDate) -> String {
        format!("{}budget:{agent}:{day}", self.prefix)
    }

    /// Count one use of `budget` (not [`Budget::Tokens`]) against `limits`,
    /// atomically: exact whatever the number of nodes.
    pub async fn consume(
        &self,
        agent: Uuid,
        budget: Budget,
        limits: Limits,
    ) -> std::result::Result<BudgetOutcome, Unavailable> {
        let now = Utc::now();
        let limit = limits.of(budget);
        let r: Vec<i64> = self
            .client
            .eval(
                CONSUME,
                vec![self.key(agent, now.date_naive())],
                vec![
                    used_field(budget).to_string(),
                    denied_field(budget).to_string(),
                    limit.unwrap_or(-1).to_string(),
                    limits.tokens.unwrap_or(-1).to_string(),
                    COUNTER_TTL_SECS.to_string(),
                ],
            )
            .await
            .map_err(|e| Unavailable(e.to_string()))?;
        let [outcome, used, denied] = r[..] else {
            return Err(Unavailable(format!("unexpected answer {r:?}")));
        };
        let resets_at = next_reset(now);
        Ok(match outcome {
            0 => BudgetOutcome::Granted(BudgetUse {
                budget,
                limit,
                used,
                denied_today: denied,
                resets_at,
            }),
            2 => BudgetOutcome::Exceeded(BudgetUse {
                budget: Budget::Tokens,
                limit: limits.tokens,
                used,
                denied_today: denied,
                resets_at,
            }),
            _ => BudgetOutcome::Exceeded(BudgetUse {
                budget,
                limit,
                used,
                denied_today: denied,
                resets_at,
            }),
        })
    }

    /// Add `tokens` reported by the agent's runtime (always recorded).
    pub async fn record_tokens(
        &self,
        agent: Uuid,
        tokens: i64,
        limit: Option<i64>,
    ) -> std::result::Result<BudgetUse, Unavailable> {
        let now = Utc::now();
        let r: Vec<i64> = self
            .client
            .eval(
                ADD_TOKENS,
                vec![self.key(agent, now.date_naive())],
                vec![tokens.to_string(), COUNTER_TTL_SECS.to_string()],
            )
            .await
            .map_err(|e| Unavailable(e.to_string()))?;
        let [used, denied] = r[..] else {
            return Err(Unavailable(format!("unexpected answer {r:?}")));
        };
        Ok(BudgetUse {
            budget: Budget::Tokens,
            limit,
            used,
            denied_today: denied,
            resets_at: next_reset(now),
        })
    }

    /// Today's counters of each agent (zeros for one that used nothing).
    pub async fn usage(
        &self,
        ids: &[Uuid],
    ) -> std::result::Result<HashMap<Uuid, AgentUsage>, Unavailable> {
        let now = Utc::now();
        let mut out = HashMap::with_capacity(ids.len());
        for id in ids {
            let h: HashMap<String, i64> = self
                .client
                .hgetall(self.key(*id, now.date_naive()))
                .await
                .map_err(|e| Unavailable(e.to_string()))?;
            out.insert(*id, usage_of(&h, now));
        }
        Ok(out)
    }
}

fn usage_of(h: &HashMap<String, i64>, now: DateTime<Utc>) -> AgentUsage {
    let n = |k: &str| h.get(k).copied().unwrap_or(0);
    AgentUsage {
        day: now.date_naive(),
        resets_at: next_reset(now),
        proposals: n("proposals"),
        tool_calls: n("tool_calls"),
        proposals_denied: n("proposals_denied"),
        tool_calls_denied: n("tool_calls_denied"),
        tokens: n("tokens"),
        tokens_denied: n("tokens_denied"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn settings() {
        assert!(ValkeySettings::from_lookup(&lookup(&[])).unwrap().is_none());
        assert!(
            ValkeySettings::from_lookup(&lookup(&[("CONTENTERA_VALKEY_URL", " ")]))
                .unwrap()
                .is_none()
        );
        let s = ValkeySettings::from_lookup(&lookup(&[
            ("CONTENTERA_VALKEY_URL", "valkey://:hunter2@cache:6380/3"),
            ("CONTENTERA_VALKEY_KEY_PREFIX", "site-a:"),
            ("CONTENTERA_VALKEY_TIMEOUT_MS", "250"),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(s.key_prefix, "site-a:");
        assert_eq!(s.timeout, Duration::from_millis(250));
        let shown = format!("{s:?}");
        assert!(!shown.contains("hunter2"), "{shown}");
        assert!(shown.contains("cache:6380"), "{shown}");
        for (k, v) in [
            ("CONTENTERA_VALKEY_URL", "http://cache"),
            ("CONTENTERA_VALKEY_TIMEOUT_MS", "0"),
        ] {
            let mut pairs = vec![("CONTENTERA_VALKEY_URL", "redis://cache")];
            pairs.retain(|(key, _)| *key != k);
            pairs.push((k, v));
            assert!(
                ValkeySettings::from_lookup(&lookup(&pairs)).is_err(),
                "{k}={v}"
            );
        }
    }

    #[test]
    fn missing_counters_are_zero() {
        let now = Utc::now();
        let u = usage_of(&HashMap::from([("tool_calls".to_string(), 4)]), now);
        assert_eq!((u.tool_calls, u.proposals, u.tokens), (4, 0, 0));
        assert_eq!(u.day, now.date_naive());
    }
}
