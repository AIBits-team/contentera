//! What a capability is: its name, effect, risk, requirements and schemas.

use std::fmt;

use contentera_auth::Action;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ToolError;

/// Longest capability name (MCP tool names allow 128 characters).
pub const MAX_NAME_LEN: usize = 128;

/// The verbs a capability name may end with (ADR-020).
pub const VERBS: &[&str] = &[
    "list",
    "get",
    "search",
    "count",
    "describe",
    "create",
    "update",
    "delete",
    "add",
    "set",
    "publish",
    "unpublish",
    "restore",
    "run",
    "preview",
    "drop",
    "explain",
    "versions",
];

/// A capability name: `domain.subject.verb`, lower case, dots between parts
/// (`items.article.create`, `schema.field.add`). A stable name is a public
/// contract, like a REST route.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CapabilityName(String);

impl CapabilityName {
    /// Parse and check a name: two or more parts of `[a-z][a-z0-9_]*`, at most
    /// [`MAX_NAME_LEN`] characters.
    pub fn parse(s: &str) -> Result<Self, ToolError> {
        let ok_part = |p: &str| {
            let mut c = p.chars();
            matches!(c.next(), Some('a'..='z'))
                && c.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
        };
        let parts: Vec<&str> = s.split('.').collect();
        if s.len() > MAX_NAME_LEN || parts.len() < 2 || !parts.iter().all(|p| ok_part(p)) {
            return Err(ToolError::invalid_arguments(format!(
                "'{s}' is not a capability name (domain.subject.verb, lower case)"
            )));
        }
        Ok(CapabilityName(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first part (`items` of `items.article.create`).
    pub fn domain(&self) -> &str {
        self.0.split('.').next().unwrap_or_default()
    }

    /// The last part (`create` of `items.article.create`).
    pub fn verb(&self) -> &str {
        self.0.rsplit('.').next().unwrap_or_default()
    }
}

impl TryFrom<String> for CapabilityName {
    type Error = String;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        CapabilityName::parse(&s).map_err(|e| e.message)
    }
}

impl From<CapabilityName> for String {
    fn from(n: CapabilityName) -> Self {
        n.0
    }
}

impl fmt::Display for CapabilityName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What calling a capability does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Reads through the enforcement point; changes nothing.
    Read,
    /// Proposes a change set; it applies only when the decision allows it.
    Propose,
    /// A long job (an import, a bulk update): the call returns a task handle
    /// at once and the work runs on a `worker` node (ADR-031). The job's
    /// writes are change sets, like [`Effect::Propose`].
    Job,
}

impl Effect {
    pub fn as_str(self) -> &'static str {
        match self {
            Effect::Read => "read",
            Effect::Propose => "propose",
            Effect::Job => "job",
        }
    }
}

/// The risk class a call is expected to have (the planner decides the real
/// one when a proposal is planned).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskHint {
    Instant,
    Rewrite,
    Publish,
    Destructive,
    /// Roles, users, tokens, agents, secrets, auth settings: always a person.
    Security,
    /// Anything that runs code: always a person.
    Code,
}

/// What the caller's role must allow for the capability to be visible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Requirement {
    /// Any caller with a credential.
    Authenticated,
    /// An administrator (for an agent: owner and cap role both).
    Admin,
    /// The permission `action` on `collection`.
    Collection { collection: String, action: Action },
}

/// Whether a name is a stable contract yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stability {
    Stable,
    Preview,
}

/// One capability as a provider declares it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CapabilitySpec {
    pub name: CapabilityName,
    /// A short human title ("Search items").
    pub title: String,
    /// What it does, what it returns, its limits; written for a model.
    pub description: String,
    /// JSON Schema of the arguments (an object schema).
    pub input_schema: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    pub effect: Effect,
    pub risk: RiskHint,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<Requirement>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub stability: Stability,
    /// The collection a derived capability is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The REST routes (`"GET /items/{collection}"`) this capability does
    /// the same as. Used by the route coverage test.
    #[serde(skip)]
    pub rest: Vec<&'static str>,
}

/// The output schema a capability has unless it declares its own: a read
/// returns a JSON object; a proposal returns the change set result (the same
/// for every capability, so an agent reads `applied` and `next_step` the same
/// way everywhere).
pub fn default_output(effect: Effect) -> Value {
    match effect {
        Effect::Read => serde_json::json!({
            "type": "object",
            "description": "The result as JSON. A result over the size limit is cut and says so (truncated, notes)."
        }),
        Effect::Propose => serde_json::json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "format": "uuid", "description": "The change set."},
                "status": {"type": "string", "description": "proposed, applied, rejected, failed, ..."},
                "risk": {"type": "string", "description": "The planner's risk class of the whole set."},
                "applied": {"type": "boolean", "description": "true only when the change is done."},
                "decision": {"type": "object", "description": "auto_apply, needs_approval or refused, and why."},
                "next_step": {"type": "string", "description": "What to do or tell the person next."},
                "plan": {"type": "object", "description": "The dry run: operations, classes, affected rows."},
                "change_set": {"type": "object", "description": "The stored change set."}
            },
            "required": ["id", "status", "applied", "decision", "next_step"],
            "description": "The change set this call proposed and what Contentera decided."
        }),
        Effect::Job => serde_json::json!({
            "type": "object",
            "properties": {
                "task": {
                    "type": "object",
                    "description": "The job handle.",
                    "properties": {
                        "taskId": {"type": "string", "description": "The job id; pass it to tasks/get or jobs.get."},
                        "status": {"type": "string", "enum": ["working", "completed", "failed", "cancelled"], "description": "Where the job is."},
                        "statusMessage": {"type": "string", "description": "What the job is doing or why it stopped."},
                        "createdAt": {"type": "string", "description": "When the job was started (RFC 3339)."},
                        "lastUpdatedAt": {"type": "string", "description": "When the job last changed (RFC 3339)."},
                        "ttlMs": {"type": "integer", "description": "How long the finished job is kept, in milliseconds."},
                        "pollIntervalMs": {"type": "integer", "description": "How often to poll, in milliseconds."}
                    },
                    "required": ["taskId", "status"]
                },
                "next_step": {"type": "string", "description": "How to follow the job."}
            },
            "required": ["task", "next_step"],
            "description": "A long job runs in the background. Clients with the MCP tasks extension get a task handle instead and poll tasks/get; others poll jobs.get with the taskId. The finished job's result lists the change sets it proposed."
        }),
    }
}

impl CapabilitySpec {
    /// A stable capability with no requirements, tags or routes.
    pub fn new(
        name: &str,
        title: &str,
        description: impl Into<String>,
        effect: Effect,
        input_schema: Value,
    ) -> Self {
        CapabilitySpec {
            name: CapabilityName::parse(name)
                .unwrap_or_else(|e| panic!("invalid capability name: {}", e.message)),
            title: title.to_string(),
            description: description.into(),
            input_schema,
            output_schema: Some(default_output(effect)),
            effect,
            risk: RiskHint::Instant,
            requires: Vec::new(),
            tags: Vec::new(),
            stability: Stability::Stable,
            collection: None,
            rest: Vec::new(),
        }
    }

    pub fn risk(mut self, risk: RiskHint) -> Self {
        self.risk = risk;
        self
    }

    pub fn requires(mut self, r: Requirement) -> Self {
        self.requires.push(r);
        self
    }

    pub fn tags(mut self, tags: &[&str]) -> Self {
        self.tags.extend(tags.iter().map(|t| t.to_string()));
        self
    }

    pub fn collection(mut self, c: &str) -> Self {
        self.collection = Some(c.to_string());
        self
    }

    pub fn rest(mut self, routes: &[&'static str]) -> Self {
        self.rest.extend_from_slice(routes);
        self
    }

    pub fn preview(mut self) -> Self {
        self.stability = Stability::Preview;
        self
    }

    /// One line for search results.
    pub fn summary(&self) -> &str {
        let d = self.description.as_str();
        match d.find(". ") {
            Some(i) => &d[..=i],
            None => d,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let n = CapabilityName::parse("items.article.create").unwrap();
        assert_eq!((n.domain(), n.verb()), ("items", "create"));
        assert!(CapabilityName::parse("schema.describe").is_ok());
        for bad in ["items", "Items.x", "items..x", "items.x-y", "items.1x", ""] {
            assert!(CapabilityName::parse(bad).is_err(), "{bad}");
        }
        assert!(CapabilityName::parse(&format!("a.{}", "b".repeat(127))).is_err());
        let n: CapabilityName = serde_json::from_str("\"a.b\"").unwrap();
        assert_eq!(n.as_str(), "a.b");
        assert!(serde_json::from_str::<CapabilityName>("\"a\"").is_err());
    }
}
