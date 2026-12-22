//! The settings registry (ADR-030): the API-layer and auth settings that
//! administrators (and, through change sets, agents) change at runtime.
//!
//! Every setting is declared here once: its key (`<group>.<name>`), type,
//! compiled default, class and description. A node's effective value is the
//! stored one (`ochna_settings`) or else its default, which the server may
//! take from its environment (`CONTENTERA_SOAP_ENABLED`, ...). Settings are
//! configuration, never secrets: no secret is ever a setting.

use serde::Serialize;
use serde_json::{Value, json};

/// What kind of value a setting holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SettingType {
    Boolean,
    Integer { min: i64, max: i64 },
}

/// How risky changing a setting is. `Security` settings (how callers
/// authenticate, what credentials last) always need a person who is an
/// administrator, at every autonomy level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingClass {
    Instant,
    Security,
}

/// One declared setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SettingDef {
    /// `<group>.<name>`, lower case.
    pub key: &'static str,
    /// What it controls, for people and agents.
    pub description: &'static str,
    #[serde(flatten)]
    pub ty: SettingType,
    pub class: SettingClass,
}

impl SettingDef {
    /// `rest` of `rest.max_limit`.
    pub fn group(&self) -> &'static str {
        self.key.split('.').next().unwrap_or_default()
    }

    /// Check a value for this setting.
    pub fn validate(&self, v: &Value) -> Result<(), String> {
        match self.ty {
            SettingType::Boolean if v.is_boolean() => Ok(()),
            SettingType::Boolean => Err(format!("'{}' must be true or false", self.key)),
            SettingType::Integer { min, max } => match v.as_i64() {
                Some(n) if (min..=max).contains(&n) => Ok(()),
                _ => Err(format!(
                    "'{}' must be a whole number from {min} to {max}",
                    self.key
                )),
            },
        }
    }

    /// The JSON Schema of a value.
    pub fn value_schema(&self) -> Value {
        match self.ty {
            SettingType::Boolean => json!({"type": "boolean"}),
            SettingType::Integer { min, max } => {
                json!({"type": "integer", "minimum": min, "maximum": max})
            }
        }
    }
}

const fn int(key: &'static str, min: i64, max: i64, description: &'static str) -> SettingDef {
    SettingDef {
        key,
        description,
        ty: SettingType::Integer { min, max },
        class: SettingClass::Instant,
    }
}

const fn flag(key: &'static str, description: &'static str) -> SettingDef {
    SettingDef {
        key,
        description,
        ty: SettingType::Boolean,
        class: SettingClass::Instant,
    }
}

const fn security(def: SettingDef) -> SettingDef {
    SettingDef {
        class: SettingClass::Security,
        ..def
    }
}

/// `rest.max_limit`.
pub const REST_MAX_LIMIT: &str = "rest.max_limit";
/// `rest.default_limit`.
pub const REST_DEFAULT_LIMIT: &str = "rest.default_limit";
/// `graphql.max_depth`.
pub const GRAPHQL_MAX_DEPTH: &str = "graphql.max_depth";
/// `graphql.max_complexity`.
pub const GRAPHQL_MAX_COMPLEXITY: &str = "graphql.max_complexity";
/// `graphql.persisted_queries_only`.
pub const GRAPHQL_PERSISTED_ONLY: &str = "graphql.persisted_queries_only";
/// `soap.enabled`.
pub const SOAP_ENABLED: &str = "soap.enabled";
/// `auth.agent_token_ttl_secs`.
pub const AUTH_AGENT_TOKEN_TTL: &str = "auth.agent_token_ttl_secs";
/// `auth.mcp_anonymous`.
pub const AUTH_MCP_ANONYMOUS: &str = "auth.mcp_anonymous";

/// Every setting, by group then key.
pub const ALL: &[SettingDef] = &[
    security(int(
        AUTH_AGENT_TOKEN_TTL,
        60,
        30 * 24 * 3600,
        "Lifetime in seconds of an agent token created without an expiry (POST /agents/{id}/tokens). \
         Default CONTENTERA_AGENT_TOKEN_TTL_SECS, 86400.",
    )),
    security(flag(
        AUTH_MCP_ANONYMOUS,
        "Whether /mcp accepts calls without a credential (as the Public role). Default \
         CONTENTERA_MCP_ALLOW_ANONYMOUS, false.",
    )),
    int(
        GRAPHQL_MAX_COMPLEXITY,
        1,
        10_000_000,
        "Largest complexity of a GraphQL query (one point per field, times the limit of every list \
         it is nested in). Default CONTENTERA_GRAPHQL_MAX_COMPLEXITY, 100000.",
    ),
    int(
        GRAPHQL_MAX_DEPTH,
        1,
        100,
        "Deepest selection set of a GraphQL query (introspection not counted). Default \
         CONTENTERA_GRAPHQL_MAX_DEPTH, 10.",
    ),
    flag(
        GRAPHQL_PERSISTED_ONLY,
        "When true, POST /graphql runs only persisted queries (by sha256 hash or name) for callers \
         who are not administrators; other queries are refused with persisted_query_required. \
         Default false.",
    ),
    int(
        REST_DEFAULT_LIMIT,
        1,
        1000,
        "Items a REST list returns when the request has no limit (never more than rest.max_limit). \
         Default 100.",
    ),
    int(
        REST_MAX_LIMIT,
        1,
        1000,
        "Largest limit a REST list request may ask for; a larger one is refused with \
         limit_exceeded. Default 1000.",
    ),
    flag(
        SOAP_ENABLED,
        "Whether /soap serves the SOAP adapter; when false it answers 404. Default \
         CONTENTERA_SOAP_ENABLED, true.",
    ),
];

/// The setting with this key.
pub fn find(key: &str) -> Option<&'static SettingDef> {
    ALL.iter().find(|d| d.key == key)
}

/// The groups, in order.
pub fn groups() -> Vec<&'static str> {
    let mut g: Vec<&str> = ALL.iter().map(SettingDef::group).collect();
    g.dedup();
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_sorted_and_grouped() {
        let keys: Vec<&str> = ALL.iter().map(|d| d.key).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(keys, sorted);
        for d in ALL {
            let (g, name) = d.key.split_once('.').unwrap();
            assert!(
                ["auth", "graphql", "rest", "soap"].contains(&g),
                "{}",
                d.key
            );
            assert!(name.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
            assert!(d.description.len() >= 40, "{}", d.key);
            // Every auth setting is security class.
            assert_eq!(g == "auth", d.class == SettingClass::Security, "{}", d.key);
        }
        assert_eq!(groups(), ["auth", "graphql", "rest", "soap"]);
    }

    #[test]
    fn values_are_checked() {
        let max = find(REST_MAX_LIMIT).unwrap();
        assert!(max.validate(&json!(200)).is_ok());
        assert!(max.validate(&json!(0)).is_err());
        assert!(max.validate(&json!(1001)).is_err());
        assert!(max.validate(&json!("200")).is_err());
        assert!(max.validate(&json!(2.5)).is_err());
        let soap = find(SOAP_ENABLED).unwrap();
        assert!(soap.validate(&json!(false)).is_ok());
        assert!(soap.validate(&json!(0)).is_err());
        assert_eq!(max.value_schema()["maximum"], 1000);
        assert!(find("rest.nope").is_none());
    }
}
