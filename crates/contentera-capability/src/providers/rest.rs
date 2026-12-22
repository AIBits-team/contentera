//! Reads of administrative resources (roles, users, tokens, agents,
//! activity): each capability is answered by the REST handler of its route,
//! called by the server for the same caller (`Reads::rest_get`), so the
//! answer and every check are the REST API's own.

use contentera_schema::SchemaSnapshot;
use serde_json::{Map, Value, json};

use crate::{
    CallerView, CapabilityName, CapabilityProvider, CapabilitySpec, Effect, InvokeCx, Outcome,
    Requirement, ToolError,
};

/// Who a read is shown to (the REST handler checks again).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Any caller with a credential.
    Authenticated,
    /// Administrators, agents with administrator rights included.
    Admin,
    /// Administrators who are people (the identity and permission routes).
    HumanAdmin,
    /// Agents only.
    Agent,
    /// People only.
    Person,
}

/// One read capability over a REST route.
#[derive(Debug, Clone, Copy)]
pub struct RestRead {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// `GET /roles/{id}`: path parameters become required string arguments.
    pub route: &'static str,
    /// Query parameters: (name, JSON Schema type, description).
    pub query: &'static [(&'static str, &'static str, &'static str)],
    pub audience: Audience,
}

/// A provider of REST reads for one domain.
#[derive(Debug, Clone, Copy)]
pub struct RestReads {
    pub domain: &'static str,
    pub reads: &'static [RestRead],
}

fn path_params(route: &str) -> impl Iterator<Item = &str> {
    route
        .split('/')
        .filter_map(|s| s.strip_prefix('{').and_then(|s| s.strip_suffix('}')))
}

pub(crate) fn spec_of(r: &RestRead, domain: &str) -> CapabilitySpec {
    let mut props = Map::new();
    let mut required = Vec::new();
    for p in path_params(r.route) {
        props.insert(p.into(), json!({"type": "string", "maxLength": 128}));
        required.push(p);
    }
    for (q, t, d) in r.query {
        props.insert((*q).into(), json!({"type": t, "description": d}));
    }
    let mut s = CapabilitySpec::new(
        r.name,
        r.title,
        format!(
            "{} Same answer as {} with your credential.",
            r.description, r.route
        ),
        Effect::Read,
        json!({"type": "object", "properties": props, "required": required, "additionalProperties": false}),
    )
    .tags(&[domain, "read"])
    .rest(std::slice::from_ref(&r.route));
    if matches!(r.audience, Audience::Admin | Audience::HumanAdmin) {
        s = s.requires(Requirement::Admin);
    }
    s
}

/// Percent-encode one path segment or query value.
fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The request path of a read with its arguments.
pub fn path_of(route: &str, args: &Map<String, Value>, query: &[(&str, &str, &str)]) -> String {
    let path = route.split_once(' ').map_or(route, |(_, p)| p);
    let mut out = String::new();
    for seg in path.split('/').filter(|s| !s.is_empty()) {
        out.push('/');
        match seg.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            Some(p) => out.push_str(&enc(args.get(p).and_then(Value::as_str).unwrap_or(""))),
            None => out.push_str(seg),
        }
    }
    let q: Vec<String> = query
        .iter()
        .filter_map(|(name, _, _)| {
            let v = args.get(*name)?;
            let text = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            Some(format!("{name}={}", enc(&text)))
        })
        .collect();
    if !q.is_empty() {
        out.push('?');
        out.push_str(&q.join("&"));
    }
    out
}

#[async_trait::async_trait]
impl CapabilityProvider for RestReads {
    fn domain(&self) -> &'static str {
        self.domain
    }

    fn capabilities(&self, _snap: &SchemaSnapshot) -> Vec<CapabilitySpec> {
        self.reads.iter().map(|r| spec_of(r, self.domain)).collect()
    }

    fn tailor(&self, spec: &CapabilitySpec, view: &CallerView<'_>) -> Option<CapabilitySpec> {
        let r = self.reads.iter().find(|r| r.name == spec.name.as_str())?;
        let who = view.who;
        let shown = !who.is_anonymous()
            && match r.audience {
                Audience::Authenticated => true,
                Audience::Admin => who.is_effective_admin(),
                Audience::HumanAdmin => who.is_effective_admin() && !who.is_agent(),
                Audience::Agent => who.is_agent(),
                Audience::Person => !who.is_agent(),
            };
        shown.then(|| spec.clone())
    }

    async fn invoke(
        &self,
        cx: &InvokeCx<'_>,
        name: &CapabilityName,
        args: Value,
    ) -> Result<Outcome, ToolError> {
        let r = self
            .reads
            .iter()
            .find(|r| r.name == name.as_str())
            .ok_or_else(|| ToolError::not_found(format!("unknown capability '{name}'")))?;
        let args = args.as_object().cloned().unwrap_or_default();
        let path = path_of(r.route, &args, r.query);
        Ok(Outcome::Data(cx.reads.rest_get(cx.who, &path).await?))
    }
}

const PAGE: [(&str, &str, &str); 2] = [
    ("limit", "integer", "At most this many."),
    ("offset", "integer", "Skip this many."),
];

/// `roles.*`: roles and their permissions (administrators who are people).
pub const ROLES: RestReads = RestReads {
    domain: "roles",
    reads: &[
        RestRead {
            name: "roles.list",
            title: "List roles",
            description: "Every role with its flags (admin_access, app_access).",
            route: "GET /roles",
            query: &[],
            audience: Audience::HumanAdmin,
        },
        RestRead {
            name: "roles.get",
            title: "Get a role",
            description: "One role by id.",
            route: "GET /roles/{id}",
            query: &[],
            audience: Audience::HumanAdmin,
        },
        RestRead {
            name: "roles.permissions.get",
            title: "Get a role's permissions",
            description: "The stored permissions of a role (id \"public\" for the Public role): collection, action, \
                          fields, row filter, validation and presets.",
            route: "GET /roles/{id}/permissions",
            query: &[],
            audience: Audience::HumanAdmin,
        },
    ],
};

/// `users.*`.
pub const USERS: RestReads = RestReads {
    domain: "users",
    reads: &[
        RestRead {
            name: "users.list",
            title: "List users",
            description: "Users with their role and status (never password hashes).",
            route: "GET /users",
            query: &PAGE,
            audience: Audience::HumanAdmin,
        },
        RestRead {
            name: "users.get",
            title: "Get a user",
            description: "One user by id.",
            route: "GET /users/{id}",
            query: &[],
            audience: Audience::HumanAdmin,
        },
        RestRead {
            name: "users.me.get",
            title: "Who am I",
            description: "The caller: user, role and, for an agent, the agent acting.",
            route: "GET /users/me",
            query: &[],
            audience: Audience::Authenticated,
        },
    ],
};

/// `tokens.*`.
pub const TOKENS: RestReads = RestReads {
    domain: "tokens",
    reads: &[RestRead {
        name: "tokens.list",
        title: "List API tokens",
        description: "API tokens with their owner, prefix and expiry (never the secret).",
        route: "GET /tokens",
        query: &[],
        audience: Audience::HumanAdmin,
    }],
};

/// `agents.*`.
pub const AGENTS: RestReads = RestReads {
    domain: "agents",
    reads: &[
        RestRead {
            name: "agents.list",
            title: "List agents",
            description: "Every agent with its owner, autonomy level, cap role, budgets, capability scope and today's usage.",
            route: "GET /agents",
            query: &[],
            audience: Audience::HumanAdmin,
        },
        RestRead {
            name: "agents.get",
            title: "Get an agent",
            description: "One agent by id.",
            route: "GET /agents/{id}",
            query: &[],
            audience: Audience::HumanAdmin,
        },
        RestRead {
            name: "agents.mine.list",
            title: "List my agents",
            description: "The agents you own.",
            route: "GET /agents/mine",
            query: &[],
            audience: Audience::Person,
        },
        RestRead {
            name: "agents.me.get",
            title: "This agent",
            description: "The agent making the call: its autonomy level, budgets and today's usage.",
            route: "GET /agents/me",
            query: &[],
            audience: Audience::Agent,
        },
        RestRead {
            name: "agents.tokens.list",
            title: "List an agent's tokens",
            description: "The tokens of one agent (never the secret).",
            route: "GET /agents/{id}/tokens",
            query: &[],
            audience: Audience::HumanAdmin,
        },
    ],
};

/// `activity.*`: the append-only activity log and revisions (ADR-009).
pub const ACTIVITY: RestReads = RestReads {
    domain: "activity",
    reads: &[
        RestRead {
            name: "activity.search",
            title: "Search the activity log",
            description: "Who did what, newest first: filter by collection, item, actor, actor_kind (user, agent, \
                          token, system), action (item.create, change_set.apply, capability.invoke, ...), \
                          change_set, since and until (RFC 3339).",
            route: "GET /activity",
            query: &[
                ("collection", "string", "Only this collection."),
                ("item", "string", "Only this item key."),
                ("actor", "string", "Only this actor id."),
                ("actor_kind", "string", "user, agent, token or system."),
                ("action", "string", "Only this action."),
                ("change_set", "string", "Only this change set id."),
                ("since", "string", "From this time (RFC 3339)."),
                ("until", "string", "Until this time (RFC 3339)."),
                ("limit", "integer", "At most this many."),
                ("offset", "integer", "Skip this many."),
            ],
            audience: Audience::Admin,
        },
        RestRead {
            name: "activity.revision.get",
            title: "Get a revision",
            description: "One stored revision (the data of an item after a change, and the delta).",
            route: "GET /revisions/{id}",
            query: &[],
            audience: Audience::Admin,
        },
    ],
};

/// `change_sets.activity.list`.
pub const CHANGE_SETS: RestReads = RestReads {
    domain: "change_sets",
    reads: &[RestRead {
        name: "change_sets.activity.list",
        title: "Activity of a change set",
        description: "Everything recorded under one change set you may see: proposal, decisions, approvals, \
                      the writes it applied and the capability calls that made it.",
        route: "GET /change-sets/{id}/activity",
        query: &[],
        audience: Audience::Authenticated,
    }],
};

/// The REST read providers.
pub const ALL: [&RestReads; 6] = [&ROLES, &USERS, &TOKENS, &AGENTS, &ACTIVITY, &CHANGE_SETS];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        let mut a = Map::new();
        a.insert("id".into(), json!("a b/c"));
        a.insert("limit".into(), json!(5));
        assert_eq!(
            path_of("GET /roles/{id}/permissions", &a, &PAGE),
            "/roles/a%20b%2Fc/permissions?limit=5"
        );
        let s = spec_of(&ROLES.reads[2], "roles");
        assert_eq!(s.input_schema["required"], json!(["id"]));
        assert_eq!(s.rest, ["GET /roles/{id}/permissions"]);
    }
}
