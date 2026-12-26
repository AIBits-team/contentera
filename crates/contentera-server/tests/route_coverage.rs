//! Every REST route has a capability, or a written reason why not (ADR-020).
//!
//! The routes are read from the router sources (`.route("/path", get(..)
//! .post(..))`), so a new route is seen here without anyone listing it. A
//! route that no capability declares (`CapabilitySpec::rest`) and that is not
//! in [`EXCLUDED`] fails the test; so does an exclusion that is no longer
//! needed. Add the capability next to the code that owns the route, or, if an
//! agent must never do this, add the route to [`EXCLUDED`] with the reason.

use std::collections::BTreeSet;

use contentera_mcp::capability::providers;
use contentera_schema::{CollectionDef, FieldDef, FieldType, SchemaSnapshot, WorkflowMode};

/// Routes without a capability, and why.
const EXCLUDED: &[(&str, &str)] = &[
    // Infrastructure and other protocols.
    ("GET /health", "liveness probe, not an action"),
    ("GET /ready", "readiness probe, not an action"),
    (
        "GET /metrics",
        "Prometheus metrics for monitoring, not an action",
    ),
    (
        "GET /openapi.json",
        "describes REST; capabilities describe themselves (describe_capability)",
    ),
    (
        "GET /monitoring/health",
        "the operator's screens; what an agent may read of them is a later decision",
    ),
    (
        "GET /monitoring/metrics",
        "the operator's screens; what an agent may read of them is a later decision",
    ),
    (
        "GET /monitoring/logs",
        "the operator's screens; what an agent may read of them is a later decision",
    ),
    (
        "GET /monitoring/alerts",
        "the operator's screens; what an agent may read of them is a later decision",
    ),
    (
        "POST /monitoring/alerts",
        "people decide what they are alerted about",
    ),
    (
        "PATCH /monitoring/alerts/{id}",
        "people decide what they are alerted about",
    ),
    (
        "DELETE /monitoring/alerts/{id}",
        "people decide what they are alerted about",
    ),
    (
        "GET /backups",
        "people decide about backups; they hold every secret of the installation",
    ),
    (
        "POST /backups",
        "people decide about backups; they hold every secret of the installation",
    ),
    (
        "PUT /backups/plan",
        "people decide about backups; they hold every secret of the installation",
    ),
    (
        "POST /backups/{name}/check",
        "people decide about backups; they hold every secret of the installation",
    ),
    (
        "POST /backups/{name}/restore",
        "people decide about backups; they hold every secret of the installation",
    ),
    (
        "DELETE /backups/{name}",
        "people decide about backups; they hold every secret of the installation",
    ),
    ("GET /graphql", "the GraphQL playground, a page for people"),
    (
        "POST /graphql",
        "another protocol over the same enforcement point",
    ),
    ("GET /soap", "the WSDL of the SOAP adapter"),
    (
        "GET /change-sets/events",
        "a server-sent event stream that refreshes the review screens, not an action",
    ),
    (
        "POST /agent/studio/live",
        "temporary paired editor proposals only, no content mutation",
    ),
    (
        "GET /agent/model",
        "the model that answers in the admin assistant, not an action on content",
    ),
    (
        "POST /agent/model",
        "the model that answers in the admin assistant, not an action on content",
    ),
    (
        "GET /agent/service",
        "whether the admin assistant can use the agent service, not an action on content",
    ),
    (
        "POST /agent/service/threads/{thread}/{action}",
        "a message to the agent service, which uses the capabilities itself",
    ),
    (
        "GET /ai/models",
        "what a person can choose in the assistant; an agent brings its own model",
    ),
    (
        "GET /ai/connections",
        "connecting AI providers, their keys, prices and limits is for people",
    ),
    (
        "POST /ai/connections",
        "connecting AI providers, their keys, prices and limits is for people",
    ),
    (
        "POST /ai/connections/try",
        "connecting AI providers, their keys, prices and limits is for people",
    ),
    (
        "POST /ai/sign-in",
        "connecting AI providers, their keys, prices and limits is for people",
    ),
    (
        "POST /ai/sign-in/finish",
        "connecting AI providers, their keys, prices and limits is for people",
    ),
    (
        "PATCH /ai/connections/{id}",
        "connecting AI providers, their keys, prices and limits is for people",
    ),
    (
        "DELETE /ai/connections/{id}",
        "connecting AI providers, their keys, prices and limits is for people",
    ),
    (
        "POST /ai/connections/{id}/check",
        "connecting AI providers, their keys, prices and limits is for people",
    ),
    (
        "PUT /ai/connections/{id}/models",
        "connecting AI providers, their keys, prices and limits is for people",
    ),
    (
        "GET /ai/local",
        "connecting AI providers, their keys, prices and limits is for people",
    ),
    (
        "POST /agent/model/count",
        "the size of a message to the admin assistant, not an action on content",
    ),
    (
        "POST /soap",
        "another protocol over the same enforcement point",
    ),
    // Sessions: agents connect with a token, they never log in.
    (
        "POST /auth/login",
        "credentials: agents connect with a token",
    ),
    (
        "POST /auth/refresh",
        "credentials: agents connect with a token",
    ),
    (
        "POST /auth/logout",
        "credentials: agents connect with a token",
    ),
    // A person's decision on a change set (ADR-012, ADR-015).
    (
        "POST /change-sets/{id}/approve",
        "approving is a person's decision; agents never approve",
    ),
    (
        "POST /change-sets/{id}/reject",
        "rejecting is a person's decision",
    ),
    ("POST /change-sets/{id}/undo", "undo is a person's decision"),
    (
        "POST /change-sets/{id}/plan",
        "re-planning is part of a person's review",
    ),
    // Bulk writes: one change set with several operations does them.
    (
        "PATCH /items/{collection}",
        "bulk direct write; one change set with several item operations does it",
    ),
    (
        "DELETE /items/{collection}",
        "bulk direct write; one change set with several item operations does it",
    ),
    (
        "POST /items/{collection}/publish",
        "bulk direct write; one change set with several publish operations does it",
    ),
    (
        "POST /items/{collection}/unpublish",
        "bulk direct write; one change set with several publish operations does it",
    ),
    // Identities and credentials: Security class, people only (ADR-010).
    ("POST /users", "Security: people manage people"),
    ("PATCH /users/{id}", "Security: people manage people"),
    ("DELETE /users/{id}", "Security: people manage people"),
    ("POST /tokens", "Security: an agent never mints credentials"),
    (
        "DELETE /tokens/{id}",
        "Security: credentials are revoked by people",
    ),
    ("POST /agents", "Security: an agent never creates agents"),
    (
        "PATCH /agents/{id}",
        "Security: an agent never changes an agent (its own scope or level included)",
    ),
    (
        "DELETE /agents/{id}",
        "Security: an agent never removes agents",
    ),
    (
        "POST /agents/{id}/tokens",
        "Security: an agent never mints credentials",
    ),
    (
        "DELETE /agents/{id}/tokens/{tid}",
        "Security: credentials are revoked by people",
    ),
    (
        "POST /agents/{id}/pause",
        "Security: a person pauses an agent",
    ),
    (
        "POST /agents/{id}/resume",
        "Security: a person resumes an agent",
    ),
    (
        "POST /agents/me/usage",
        "the agent runtime reports model tokens; not an action on content",
    ),
    // Plugins: invoking a sandboxed plugin is for human administrators only;
    // plugin-provided capabilities come with the component work (M4/M5).
    (
        "POST /plugins/{name}/invoke",
        "Code: a person invokes an installed plugin; plugin capabilities come with M4/M5",
    ),
    // Omnichannel: its provider comes after the core engine (ADR-020).
    ("GET /omni/clicks", "omnichannel provider: after core"),
    ("GET /omni/c/{id}", "public delivery link redirect"),
    // Omni analytics (ADR-034): the read capability comes with AN6; refresh
    // stays a person's action (platform reads can cost money).
    (
        "GET /omni/analytics/export",
        "omni analytics: CSV download for people",
    ),
    (
        "POST /omni/deliveries/{id}/metrics/refresh",
        "omni analytics: a person's action, refused to agents",
    ),
    ("GET /omni/status", "omnichannel provider: after core"),
    ("GET /omni/integrations", "omnichannel provider: after core"),
    (
        "POST /omni/integrations/test",
        "omnichannel provider: after core",
    ),
    ("GET /omni/channels", "omnichannel provider: after core"),
    ("POST /omni/channels", "omnichannel provider: after core"),
    (
        "GET /omni/channels/{id}",
        "omnichannel provider: after core",
    ),
    (
        "PATCH /omni/channels/{id}",
        "omnichannel provider: after core",
    ),
    (
        "DELETE /omni/channels/{id}",
        "omnichannel provider: after core",
    ),
    (
        "POST /omni/channels/{id}/validate",
        "omnichannel provider: after core",
    ),
    ("GET /omni/posts", "omnichannel provider: after core"),
    ("POST /omni/posts", "omnichannel provider: after core"),
    ("GET /omni/posts/{id}", "omnichannel provider: after core"),
    ("PATCH /omni/posts/{id}", "omnichannel provider: after core"),
    (
        "POST /omni/posts/{id}/approve",
        "omnichannel provider: after core",
    ),
    (
        "POST /omni/posts/{id}/reject",
        "omnichannel provider: after core",
    ),
    (
        "POST /omni/posts/{id}/cancel",
        "omnichannel provider: after core",
    ),
    (
        "POST /omni/posts/{id}/schedule",
        "omnichannel provider: after core",
    ),
    ("GET /omni/deliveries", "omnichannel provider: after core"),
    (
        "GET /omni/deliveries/{id}",
        "omnichannel provider: after core",
    ),
    (
        "POST /omni/deliveries/{id}/retry",
        "omnichannel provider: after core",
    ),
    (
        "POST /omni/deliveries/{id}/cancel",
        "omnichannel provider: after core",
    ),
    (
        "POST /omni/deliveries/{id}/unpublish",
        "omnichannel provider: after core",
    ),
];

const METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

/// `METHOD /path` for every `.route(...)` in one source file.
fn routes_in(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(i) = rest.find(".route(") {
        rest = &rest[i + ".route(".len()..];
        // The arguments up to the matching parenthesis.
        let mut depth = 1;
        let end = rest
            .char_indices()
            .find(|&(_, c)| {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                depth == 0
            })
            .map(|(i, _)| i)
            .expect("balanced .route(");
        let args = &rest[..end];
        rest = &rest[end..];
        let Some(path) = args.split('"').nth(1) else {
            continue;
        };
        let handlers = &args[args.find(',').expect("route handlers")..];
        for (j, _) in handlers.match_indices('(') {
            let before = &handlers[..j];
            let word = before
                .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .next()
                .unwrap_or("");
            if METHODS.contains(&word) {
                out.push(format!("{} {path}", word.to_uppercase()));
            }
        }
    }
    out
}

fn all_routes() -> BTreeSet<String> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut files = vec![format!("{dir}/graphql.rs")];
    for e in std::fs::read_dir(format!("{dir}/routes")).unwrap() {
        files.push(e.unwrap().path().display().to_string());
    }
    files
        .iter()
        .flat_map(|f| routes_in(&std::fs::read_to_string(f).unwrap()))
        .collect()
}

/// Routes some capability declares, over a schema with a collection of each
/// kind (typed with a content workflow, flex).
fn covered() -> BTreeSet<String> {
    let mut article =
        CollectionDef::new("article", vec![FieldDef::new("title", FieldType::String)]);
    article.workflow = WorkflowMode::DraftPublish;
    let snap = SchemaSnapshot::new(1, [article]);
    providers::core()
        .iter()
        .flat_map(|p| p.capabilities(&snap))
        .flat_map(|s| s.rest.into_iter().map(str::to_string))
        .collect()
}

#[test]
fn the_route_parser_sees_every_method() {
    let src = r#"Router::new()
        .route("/a/{id}", get(get_a).patch(update_a).delete(delete_a))
        .route(
            "/b",
            axum::routing::post(make_b),
        )"#;
    assert_eq!(
        routes_in(src),
        ["GET /a/{id}", "PATCH /a/{id}", "DELETE /a/{id}", "POST /b"]
    );
}

#[test]
fn every_rest_route_has_a_capability_or_a_reason() {
    let routes = all_routes();
    assert!(
        routes.len() > 60,
        "the parser found too few routes: {routes:?}"
    );
    let covered = covered();
    let excluded: BTreeSet<String> = EXCLUDED.iter().map(|(r, _)| r.to_string()).collect();
    assert_eq!(excluded.len(), EXCLUDED.len(), "duplicate exclusion");

    let missing: Vec<&String> = routes
        .iter()
        .filter(|r| !covered.contains(*r) && !excluded.contains(*r))
        .collect();
    assert!(
        missing.is_empty(),
        "REST routes without a capability: {missing:?}. Declare a capability for each (CapabilitySpec::rest) \
         in the provider of the element that owns it, or list it in EXCLUDED with the reason."
    );
    let stale: Vec<&String> = excluded
        .iter()
        .filter(|r| !routes.contains(*r) || covered.contains(*r))
        .collect();
    assert!(
        stale.is_empty(),
        "exclusions that are no longer needed (route gone or now covered): {stale:?}"
    );
    let unknown: Vec<&String> = covered.iter().filter(|r| !routes.contains(*r)).collect();
    assert!(
        unknown.is_empty(),
        "capabilities name routes that do not exist: {unknown:?}"
    );
}
