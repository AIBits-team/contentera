//! Configuration of the auth service.
//!
//! | variable                        | default | meaning                                  |
//! |---------------------------------|---------|------------------------------------------|
//! | `CONTENTERA_JWT_SECRET`              | (required) | HS256 key, at least 32 bytes          |
//! | `CONTENTERA_ACCESS_TOKEN_TTL_SECS`   | `900`   | access token lifetime                    |
//! | `CONTENTERA_REFRESH_TOKEN_TTL_SECS`  | `2592000` | refresh token lifetime (30 days)       |
//! | `CONTENTERA_LOGIN_MAX_FAILURES`      | `5`     | failed logins before throttling starts   |
//! | `CONTENTERA_LOGIN_BASE_DELAY_SECS`   | `5`     | first lockout; doubles per failure       |
//! | `CONTENTERA_LOGIN_MAX_DELAY_SECS`    | `900`   | cap of the lockout                       |
//! | `CONTENTERA_JWT_REVALIDATE`          | `false` | check the user in the DB on every JWT    |
//! | `CONTENTERA_AGENT_TOKEN_TTL_SECS`    | `86400` | default lifetime of an agent token (24 h) |

use std::time::Duration;

use crate::{
    error::{AuthError, Result},
    password::PasswordParams,
    secret::SecretString,
    throttle::ThrottleConfig,
    tokens::MIN_JWT_SECRET_BYTES,
};

#[derive(Debug, Clone)]
pub struct AuthConfig {
    /// HMAC key for access tokens (>= 32 bytes).
    pub jwt_secret: SecretString,
    /// `iss` claim, checked on verification.
    pub issuer: String,
    pub access_ttl: Duration,
    pub refresh_ttl: Duration,
    /// Clock skew tolerated when checking `exp`.
    pub jwt_leeway: Duration,
    /// When true, `verify_bearer` re-reads the user and role from the database
    /// for every JWT, so suspension and role changes take effect immediately
    /// instead of when the access token expires. Costs one query per request.
    /// Administrators' JWTs are always checked this way.
    pub revalidate_jwt: bool,
    /// Lifetime of an agent token created without an explicit expiry.
    pub agent_token_ttl: Duration,
    pub password: PasswordParams,
    pub throttle: ThrottleConfig,
    /// Failed logins allowed per client address, whatever the email, before
    /// the address is locked out like a (email, address) pair is. `None`: no
    /// such limit. Only useful when the server sees the real client address.
    pub ip_free_failures: Option<u32>,
}

impl AuthConfig {
    pub fn new(jwt_secret: impl Into<SecretString>) -> Self {
        AuthConfig {
            jwt_secret: jwt_secret.into(),
            issuer: "contentera".into(),
            access_ttl: Duration::from_secs(15 * 60),
            refresh_ttl: Duration::from_secs(30 * 24 * 3600),
            jwt_leeway: Duration::ZERO,
            revalidate_jwt: false,
            agent_token_ttl: Duration::from_secs(24 * 3600),
            password: PasswordParams::default(),
            throttle: ThrottleConfig::default(),
            ip_free_failures: None,
        }
    }

    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let secret = get("CONTENTERA_JWT_SECRET")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AuthError::Config("CONTENTERA_JWT_SECRET is required".into()))?;
        if secret.len() < MIN_JWT_SECRET_BYTES {
            return Err(AuthError::Config(format!(
                "CONTENTERA_JWT_SECRET must be at least {MIN_JWT_SECRET_BYTES} bytes"
            )));
        }
        let mut cfg = AuthConfig::new(secret);
        if let Some(v) = get("CONTENTERA_ACCESS_TOKEN_TTL_SECS") {
            cfg.access_ttl = Duration::from_secs(num("CONTENTERA_ACCESS_TOKEN_TTL_SECS", &v)?);
        }
        if let Some(v) = get("CONTENTERA_REFRESH_TOKEN_TTL_SECS") {
            cfg.refresh_ttl = Duration::from_secs(num("CONTENTERA_REFRESH_TOKEN_TTL_SECS", &v)?);
        }
        if let Some(v) = get("CONTENTERA_LOGIN_MAX_FAILURES") {
            cfg.throttle.free_failures = num("CONTENTERA_LOGIN_MAX_FAILURES", &v)?;
        }
        if let Some(v) = get("CONTENTERA_LOGIN_MAX_FAILURES_PER_IP") {
            let n: u32 = num("CONTENTERA_LOGIN_MAX_FAILURES_PER_IP", &v)?;
            cfg.ip_free_failures = (n > 0).then_some(n);
        }
        if let Some(v) = get("CONTENTERA_LOGIN_BASE_DELAY_SECS") {
            cfg.throttle.base_delay =
                Duration::from_secs(num("CONTENTERA_LOGIN_BASE_DELAY_SECS", &v)?);
        }
        if let Some(v) = get("CONTENTERA_LOGIN_MAX_DELAY_SECS") {
            cfg.throttle.max_delay =
                Duration::from_secs(num("CONTENTERA_LOGIN_MAX_DELAY_SECS", &v)?);
        }
        if let Some(v) = get("CONTENTERA_JWT_REVALIDATE") {
            cfg.revalidate_jwt = matches!(v.trim(), "1" | "true" | "TRUE" | "yes");
        }
        if let Some(v) = get("CONTENTERA_AGENT_TOKEN_TTL_SECS") {
            cfg.agent_token_ttl = Duration::from_secs(num("CONTENTERA_AGENT_TOKEN_TTL_SECS", &v)?);
        }
        cfg.validate()?;
        Ok(cfg)
    }

    /// The throttle per client address, when there is one.
    pub fn ip_throttle(&self) -> Option<ThrottleConfig> {
        self.ip_free_failures.map(|free_failures| ThrottleConfig {
            free_failures,
            ..self.throttle.clone()
        })
    }

    pub fn validate(&self) -> Result<()> {
        if self.jwt_secret.len() < MIN_JWT_SECRET_BYTES {
            return Err(AuthError::Config(format!(
                "JWT secret must be at least {MIN_JWT_SECRET_BYTES} bytes"
            )));
        }
        if self.access_ttl.is_zero() || self.refresh_ttl.is_zero() || self.agent_token_ttl.is_zero()
        {
            return Err(AuthError::Config("token lifetimes must be > 0".into()));
        }
        if self.issuer.is_empty() {
            return Err(AuthError::Config("issuer must not be empty".into()));
        }
        Ok(())
    }
}

fn num<T: std::str::FromStr>(name: &str, raw: &str) -> Result<T> {
    raw.trim()
        .parse()
        .map_err(|_| AuthError::Config(format!("{name} must be a number, got '{raw}'")))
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
    fn secret_required_and_min_length() {
        assert!(AuthConfig::from_lookup(lookup(&[])).is_err());
        assert!(AuthConfig::from_lookup(lookup(&[("CONTENTERA_JWT_SECRET", "short")])).is_err());
        assert!(AuthConfig::from_lookup(lookup(&[("CONTENTERA_JWT_SECRET", SECRET)])).is_ok());
    }

    #[test]
    fn defaults_and_overrides() {
        let c = AuthConfig::from_lookup(lookup(&[("CONTENTERA_JWT_SECRET", SECRET)])).unwrap();
        assert_eq!(c.access_ttl, Duration::from_secs(900));
        assert_eq!(c.throttle.free_failures, 5);
        assert_eq!(c.agent_token_ttl, Duration::from_secs(86400));
        let c = AuthConfig::from_lookup(lookup(&[
            ("CONTENTERA_JWT_SECRET", SECRET),
            ("CONTENTERA_ACCESS_TOKEN_TTL_SECS", "60"),
            ("CONTENTERA_LOGIN_MAX_FAILURES", "3"),
            ("CONTENTERA_JWT_REVALIDATE", "true"),
            ("CONTENTERA_AGENT_TOKEN_TTL_SECS", "3600"),
        ]))
        .unwrap();
        assert_eq!(c.agent_token_ttl, Duration::from_secs(3600));
        assert_eq!(c.access_ttl, Duration::from_secs(60));
        assert_eq!(c.throttle.free_failures, 3);
        assert!(c.revalidate_jwt);
        assert!(
            AuthConfig::from_lookup(lookup(&[
                ("CONTENTERA_JWT_SECRET", SECRET),
                ("CONTENTERA_ACCESS_TOKEN_TTL_SECS", "abc")
            ]))
            .is_err()
        );
    }

    #[test]
    fn agent_token_ttl_must_be_positive() {
        assert!(
            AuthConfig::from_lookup(lookup(&[
                ("CONTENTERA_JWT_SECRET", SECRET),
                ("CONTENTERA_AGENT_TOKEN_TTL_SECS", "0")
            ]))
            .is_err()
        );
    }

    #[test]
    fn debug_does_not_print_the_secret() {
        let c = AuthConfig::new(SECRET);
        assert!(!format!("{c:?}").contains(SECRET));
    }
}
