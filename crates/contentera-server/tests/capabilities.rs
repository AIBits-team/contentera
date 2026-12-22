//! The capability framework over `/mcp` (ADR-020), against a real
//! PostgreSQL. The M1 gate: an agent that knows only the three discovery
//! tools (`find_capabilities`, `describe_capability`, `invoke`) creates a
//! collection, adds a field, fills it with items and reads them back, on
//! typed and flex collections, with the permissions REST would give it.
//! Plus: the catalogue is tailored to the role, capability scopes narrow
//! it, toolsets expose capabilities as direct tools, and every call leaves
//! a `capability.invoke` activity.

mod common;

use axum::{
    body::Body,
    http::{Method, StatusCode},
};
use common::*;
use serde_json::{Value, json};

async fn rpc_at(c: &Client, path: &str, method: &str, params: Value) -> Value {
    let headers = [
        ("content-type", "application/json"),
        ("accept", "application/json, text/event-stream"),
        ("mcp-protocol-version", "2025-11-25"),
        ("host", "localhost:8080"),
    ];
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let r = c
        .request(Method::POST, path, &headers, Body::from(msg.to_string()))
        .await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "{method}: {}",
        String::from_utf8_lossy(&r.body)
    );
    let body = r.json();
    assert!(body.get("error").is_none(), "{method}: {body}");
    body["result"].clone()
}

async fn tool_at(c: &Client, path: &str, name: &str, args: Value) -> (Value, bool) {
    let res = rpc_at(
        c,
        path,
        "tools/call",
        json!({"name": name, "arguments": args}),
    )
    .await;
    (res["structuredContent"].clone(), res["isError"] == true)
}

async fn ok(c: &Client, name: &str, args: Value) -> Value {
    let (v, err) = tool_at(c, "/mcp", name, args.clone()).await;
    assert!(!err, "{name}({args}) failed: {v}");
    v
}

async fn invoke(c: &Client, capability: &str, args: Value) -> Value {
    ok(c, "invoke", json!({"name": capability, "arguments": args})).await
}

async fn invoke_fails(c: &Client, capability: &str, args: Value) -> Value {
    let (v, err) = tool_at(
        c,
        "/mcp",
        "invoke",
        json!({"name": capability, "arguments": args}),
    )
    .await;
    assert!(err, "{capability} should fail: {v}");
    v["error"].clone()
}

async fn find(c: &Client, args: Value) -> Vec<String> {
    let v = ok(c, "find_capabilities", args).await;
    v["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["name"].as_str().unwrap().to_string())
        .collect()
}

async fn admin_role(env: &Env) -> String {
    let (_, roles) = env.admin.get("/roles").await;
    roles["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["admin_access"] == true)
        .expect("an administrator role")["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// An agent with a token: (agent id, client).
async fn agent(env: &Env, body: Value) -> (String, Client) {
    let (s, b) = env.admin.post("/agents", body).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let id = b["data"]["id"].as_str().unwrap().to_string();
    let (s, t) = env
        .admin
        .post(&format!("/agents/{id}/tokens"), json!({"name": "run"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{t}");
    let secret = t["data"]["token"].as_str().unwrap().to_string();
    (id, Client::bearer(&env.node, secret))
}

// ----------------------------------------------------------------- M1 gate

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_with_only_the_discovery_tools_models_fills_and_reads_content() {
    let env = Env::with_flex().await;
    let cap = admin_role(&env).await;
    let (agent_id, claude) = agent(
        &env,
        json!({"name": "Modeller", "cap_role_id": cap, "autonomy_level": "edit"}),
    )
    .await;

    // The default tool list has the three discovery tools.
    let tools = rpc_at(&claude, "/mcp", "tools/list", json!({})).await;
    let names: Vec<&str> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for t in ["find_capabilities", "describe_capability", "invoke"] {
        assert!(names.contains(&t), "{names:?}");
    }

    // 1. Find and describe how to create a collection.
    let hits = find(&claude, json!({"query": "create collection"})).await;
    assert_eq!(hits[0], "schema.collection.create", "{hits:?}");
    let d = ok(
        &claude,
        "describe_capability",
        json!({"names": ["schema.collection.create", "nope.nope"]}),
    )
    .await;
    assert_eq!(d["capabilities"][0]["effect"], "propose", "{d}");
    assert_eq!(d["unknown"], json!(["nope.nope"]), "{d}");

    // 2. Create a collection and add a field: instant steps, applied at
    // level `edit`, each as a change set.
    let p = invoke(
        &claude,
        "schema.collection.create",
        json!({"name": "product", "description": "Things we sell",
               "fields": [{"name": "name", "type": "string", "nullable": false}]}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    let p = invoke(
        &claude,
        "schema.field.add",
        json!({"collection": "product", "field": {"name": "price", "type": "decimal",
               "agent_hint": "in EUR"}}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");

    // 3. The new collection has capabilities at once, typed from its fields.
    let hits = find(&claude, json!({"collection": "product"})).await;
    for c in [
        "items.product.search",
        "items.product.get",
        "items.product.count",
        "items.product.create",
        "items.product.update",
        "items.product.delete",
    ] {
        assert!(hits.iter().any(|h| h == c), "{c} in {hits:?}");
    }
    let d = ok(
        &claude,
        "describe_capability",
        json!({"names": ["items.product.create"]}),
    )
    .await;
    let data = &d["capabilities"][0]["input_schema"]["properties"]["data"];
    assert_eq!(data["required"], json!(["name"]), "{d}");
    assert_eq!(
        data["properties"]["price"]["type"],
        json!(["string", "null"])
    );
    assert!(
        data["properties"]["price"]["description"]
            .as_str()
            .unwrap()
            .contains("in EUR"),
        "{d}"
    );

    // 4. Fill it: every write is a change set.
    let mut ids = Vec::new();
    for (name, price) in [("Mug", "9.50"), ("Plate", "12.00")] {
        let p = invoke(
            &claude,
            "items.product.create",
            json!({"data": {"name": name, "price": price}}),
        )
        .await;
        assert_eq!(p["applied"], true, "{p}");
        assert_eq!(p["change_set"]["ops"][0]["kind"], "item_create", "{p}");
        assert_eq!(p["change_set"]["author"]["id"], agent_id.as_str(), "{p}");
        ids.push(p["id"].as_str().unwrap().to_string());
    }
    // A field the collection does not have is refused before anything runs.
    let e = invoke_fails(
        &claude,
        "items.product.create",
        json!({"data": {"name": "x", "colour": "red"}}),
    )
    .await;
    assert_eq!(e["code"], "invalid_arguments", "{e}");

    // 5. Read it back.
    let s = invoke(&claude, "items.product.search", json!({"sort": ["name"]})).await;
    assert_eq!(s["total_count"], 2, "{s}");
    assert_eq!(s["items"][0]["name"], "Mug", "{s}");
    assert_eq!(s["items"][0]["price"], "9.50", "{s}");
    let item = s["items"][1]["id"].as_str().unwrap().to_string();
    let g = invoke(&claude, "items.product.get", json!({"id": item})).await;
    assert_eq!(g["item"]["name"], "Plate", "{g}");
    let p = invoke(
        &claude,
        "items.product.update",
        json!({"id": item, "data": {"price": "11.00"}}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    let c = invoke(
        &claude,
        "items.product.count",
        json!({"filter": {"price": {"_gt": "10"}}}),
    )
    .await;
    assert_eq!(c["count"], 1, "{c}");
    // Deleting is destructive: it waits for a person.
    let p = invoke(&claude, "items.product.delete", json!({"id": item})).await;
    assert_eq!(p["applied"], false, "{p}");
    assert_eq!(p["decision"]["outcome"], "needs_approval", "{p}");

    // 6. A flex collection gets the same reads and writes (change sets
    // write its items on the flex database, ADR-023).
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "note", "mode": "flex", "fields": [
                {"name": "title", "type": "string", "nullable": false},
                {"name": "stars", "type": "integer"}
            ]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let (s, b) = env
        .admin
        .post("/items/note", json!({"title": "Hello flex", "stars": 4}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let note = b["data"]["id"].as_str().unwrap().to_string();
    let hits = find(&claude, json!({"collection": "note"})).await;
    assert_eq!(
        hits,
        [
            "items.note.count",
            "items.note.create",
            "items.note.create_many",
            "items.note.delete",
            "items.note.get",
            "items.note.restore_version",
            "items.note.search",
            "items.note.update",
            "items.note.update_many",
            "items.note.versions"
        ],
        "{hits:?}"
    );
    let p = invoke(
        &claude,
        "items.note.update",
        json!({"id": note, "data": {"stars": 5}}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    let s = invoke(
        &claude,
        "items.note.search",
        json!({"filter": {"stars": {"_gte": 3}}}),
    )
    .await;
    assert_eq!(s["items"][0]["title"], "Hello flex", "{s}");
    let c = invoke(&claude, "items.note.count", json!({})).await;
    assert_eq!(c["count"], 1, "{c}");

    // Every call left one capability.invoke activity; proposals name their
    // change set.
    let (st, b) = env
        .admin
        .get("/activity?action=capability.invoke&limit=100")
        .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let entries = b["data"].as_array().unwrap();
    assert_eq!(entries.len(), 12, "{b}");
    let create = entries
        .iter()
        .find(|e| {
            e["summary"]["capability"] == "items.product.create"
                && e["summary"]["outcome"] == "change_set"
        })
        .unwrap_or_else(|| panic!("no create entry: {b}"));
    assert!(
        ids.iter().any(|i| create["change_set_id"] == i.as_str()),
        "{create}"
    );
    assert_eq!(create["actor"]["kind"], "agent", "{create}");

    env.cleanup().await;
}

// ------------------------------------------------- tailoring, scope, toolsets

#[tokio::test(flavor = "multi_thread")]
async fn the_catalogue_follows_the_role_and_the_capability_scope() {
    let env = Env::new().await;
    env.article_collection().await;
    let a = env
        .article(json!({"title": "alpha", "secret": "s3cret"}))
        .await;

    // A role that may read the title and the views of articles, nothing else.
    let role = env.role("reader").await;
    env.permissions(
        &role,
        json!([{"collection": "article", "action": "read", "fields": ["title", "views"]}]),
    )
    .await;
    let (_, reader) = env.user("reader", Some(&role)).await;

    let hits = find(&reader, json!({"collection": "article"})).await;
    assert_eq!(
        hits,
        [
            "items.article.count",
            "items.article.get",
            "items.article.search",
            "items.article.versions"
        ],
        "reads only"
    );
    let d = ok(
        &reader,
        "describe_capability",
        json!({"names": ["items.article.search"]}),
    )
    .await;
    let fields =
        d["capabilities"][0]["input_schema"]["properties"]["fields"]["items"]["enum"].clone();
    assert!(fields.as_array().unwrap().contains(&json!("title")), "{d}");
    assert!(
        !fields.as_array().unwrap().contains(&json!("secret")),
        "{d}"
    );
    // A write the role cannot do looks like an unknown capability; REST
    // refuses it too.
    let e = invoke_fails(
        &reader,
        "items.article.create",
        json!({"data": {"title": "x"}}),
    )
    .await;
    assert_eq!(e["code"], "not_found", "{e}");
    let (s, _) = reader.post("/items/article", json!({"title": "x"})).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // Reads see what REST sees.
    let g = invoke(&reader, "items.article.get", json!({"id": a})).await;
    assert_eq!(g["item"]["title"], "alpha", "{g}");
    assert!(g["item"].get("secret").is_none(), "{g}");
    let (s, b) = reader.get(&format!("/items/article/{a}")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(b["data"].get("secret").is_none(), "{b}");

    // An agent with a capability scope sees less than its role allows.
    let cap = admin_role(&env).await;
    let (id, claude) = agent(&env, json!({"name": "Scoped", "cap_role_id": cap})).await;
    assert!(find(&claude, json!({})).await.len() > 3);
    let (s, b) = env
        .admin
        .patch(
            &format!("/agents/{id}"),
            json!({"capability_scope": {"allow": ["items.article.*"], "deny": ["items.*.delete"]}}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(
        b["data"]["capability_scope"]["deny"],
        json!(["items.*.delete"])
    );
    let hits = find(&claude, json!({"limit": 100})).await;
    assert!(
        hits.iter().all(|h| h.starts_with("items.article.")),
        "{hits:?}"
    );
    assert!(
        !hits.iter().any(|h| h == "items.article.delete"),
        "{hits:?}"
    );
    let e = invoke_fails(&claude, "items.article.delete", json!({"id": a})).await;
    assert_eq!(e["code"], "not_found", "{e}");
    // The shortcuts are capabilities too: out of scope, out of reach.
    let (v, err) = tool_at(&claude, "/mcp", "describe_schema", json!({})).await;
    assert!(err, "{v}");
    // A bad pattern is refused.
    let (s, _) = env
        .admin
        .patch(
            &format!("/agents/{id}"),
            json!({"capability_scope": {"allow": ["Items.*"]}}),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Clearing the scope gives back the role's catalogue.
    let (s, _) = env
        .admin
        .patch(&format!("/agents/{id}"), json!({"capability_scope": null}))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        find(&claude, json!({"limit": 100}))
            .await
            .iter()
            .any(|h| h == "schema.describe")
    );

    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn toolsets_expose_capabilities_as_direct_tools() {
    let env = Env::new().await;
    env.article_collection().await;
    env.article(json!({"title": "alpha"})).await;
    let tools = rpc_at(&env.admin, "/mcp/t/content-editor", "tools/list", json!({})).await;
    let names: Vec<&str> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"invoke"), "{names:?}");
    assert!(names.contains(&"items.article.create"), "{names:?}");
    assert!(!names.contains(&"items.article.delete"), "{names:?}");
    let (v, err) = tool_at(
        &env.admin,
        "/mcp/t/content-editor",
        "items.article.search",
        json!({}),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["items"][0]["title"], "alpha", "{v}");
    // Not in the toolset: not a tool.
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                     "params": {"name": "items.article.delete", "arguments": {}}});
    let r = env
        .admin
        .request(
            Method::POST,
            "/mcp/t/content-editor",
            &[
                ("content-type", "application/json"),
                ("accept", "application/json, text/event-stream"),
                ("mcp-protocol-version", "2025-11-25"),
                ("host", "localhost:8080"),
            ],
            Body::from(msg.to_string()),
        )
        .await;
    assert!(r.json().get("error").is_some(), "{}", r.json());
    // The default endpoint lists no capability tools.
    let tools = rpc_at(&env.admin, "/mcp", "tools/list", json!({})).await;
    assert_eq!(tools["tools"].as_array().unwrap().len(), 11);
    env.cleanup().await;
}

// ------------------------------------------------------------------ M2 reads

#[tokio::test(flavor = "multi_thread")]
async fn administrative_reads_answer_like_rest() {
    let env = Env::new().await;
    // A person who is an administrator reads roles, users and activity.
    let roles = invoke(&env.admin, "roles.list", json!({})).await;
    let (_, rest) = env.admin.get("/roles").await;
    assert_eq!(roles, rest, "same answer as REST");
    let id = roles["data"][0]["id"].as_str().unwrap();
    let perms = invoke(&env.admin, "roles.permissions.get", json!({"id": id})).await;
    assert!(perms["data"].is_array(), "{perms}");
    let me = invoke(&env.admin, "users.me.get", json!({})).await;
    assert!(me["data"]["email"].is_string(), "{me}");
    let a = invoke(
        &env.admin,
        "activity.search",
        json!({"action": "capability.invoke", "limit": 5}),
    )
    .await;
    assert!(a["data"].as_array().unwrap().len() >= 3, "{a}");
    // REST errors come back as they are.
    let e = invoke_fails(&env.admin, "roles.get", json!({"id": "not-a-uuid"})).await;
    assert_eq!(e["status"], 400, "{e}");

    // An agent, even with administrator rights, does not see the identity
    // routes (people only, as REST), but sees itself.
    let cap = admin_role(&env).await;
    let (agent_id, claude) = agent(&env, json!({"name": "Reader", "cap_role_id": cap})).await;
    let hits = find(&claude, json!({"limit": 100})).await;
    assert!(
        !hits
            .iter()
            .any(|h| h == "roles.list" || h == "roles.permissions.get" || h == "users.list"),
        "{hits:?}"
    );
    assert!(hits.iter().any(|h| h == "activity.search"), "{hits:?}");
    let e = invoke_fails(&claude, "roles.list", json!({})).await;
    assert_eq!(e["code"], "not_found", "{e}");
    let me = invoke(&claude, "agents.me.get", json!({})).await;
    assert_eq!(me["data"]["id"], agent_id.as_str(), "{me}");

    env.cleanup().await;
}

// ------------------------------------------------- M2 versions and workflow

#[tokio::test(flavor = "multi_thread")]
async fn versions_restore_and_publish_are_change_sets() {
    let env = Env::new().await;
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "page", "workflow": "draft_publish",
                   "fields": [{"name": "title", "type": "string", "nullable": false}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let (s, b) = env
        .admin
        .post("/items/page", json!({"title": "First"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let id = b["data"]["id"].as_str().unwrap().to_string();
    let (s, b) = env
        .admin
        .patch(&format!("/items/page/{id}"), json!({"title": "Second"}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");

    let cap = admin_role(&env).await;
    let (_, editor) = agent(
        &env,
        json!({"name": "Editor", "cap_role_id": cap, "autonomy_level": "edit"}),
    )
    .await;
    let v = invoke(&editor, "items.page.versions", json!({"id": id})).await;
    let versions: Vec<i64> = v["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["version"].as_i64().unwrap())
        .collect();
    assert_eq!(versions, [2, 1], "{v}");

    // Going back to version 1 is an update, proposed as a change set.
    let p = invoke(
        &editor,
        "items.page.restore_version",
        json!({"id": id, "version": 1}),
    )
    .await;
    assert_eq!(p["change_set"]["ops"][0]["kind"], "item_update", "{p}");
    assert_eq!(p["applied"], true, "{p}");
    let (_, b) = env.admin.get(&format!("/items/page/{id}")).await;
    assert_eq!(b["data"]["title"], "First", "{b}");
    let e = invoke_fails(
        &editor,
        "items.page.restore_version",
        json!({"id": id, "version": 99}),
    )
    .await;
    assert_eq!(e["code"], "not_found", "{e}");

    // Publishing: level `edit` proposes, a person approves; level
    // `publish` applies it.
    let p = invoke(&editor, "items.page.publish", json!({"id": id})).await;
    assert_eq!(p["change_set"]["ops"][0]["kind"], "publish", "{p}");
    assert_eq!(p["applied"], false, "{p}");
    let (_, publisher) = agent(
        &env,
        json!({"name": "Publisher", "cap_role_id": cap, "autonomy_level": "publish"}),
    )
    .await;
    let p = invoke(&publisher, "items.page.publish", json!({"id": id})).await;
    assert_eq!(p["applied"], true, "{p}");
    let (_, b) = env.admin.get(&format!("/items/page/{id}")).await;
    assert_eq!(b["data"]["status"], "published", "{b}");
    // Only collections with a workflow have publish capabilities.
    let hits = find(&publisher, json!({"query": "publish", "domain": "items"})).await;
    assert!(
        hits.iter().all(|h| h.starts_with("items.page.")),
        "{hits:?}"
    );

    env.cleanup().await;
}

// ------------------------------------------------------------------ M2 gate

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_sets_up_field_limited_permissions_and_nothing_applies_until_a_person_approves() {
    let env = Env::new().await;
    env.article_collection().await;
    env.article(json!({"title": "alpha", "secret": "s3cret"}))
        .await;
    let role = env.role("contributor").await;
    let (_, person) = env.user("contributor", Some(&role)).await;
    let (s, _) = person.get("/items/article").await;
    assert_eq!(s, StatusCode::FORBIDDEN, "no permissions yet");

    // Even at the highest autonomy level, a permission change waits.
    let cap = admin_role(&env).await;
    let (_, claude) = agent(
        &env,
        json!({"name": "Admin helper", "cap_role_id": cap, "autonomy_level": "publish"}),
    )
    .await;
    let hits = find(&claude, json!({"query": "permissions"})).await;
    assert!(
        hits.iter().any(|h| h == "roles.permissions.set"),
        "{hits:?}"
    );
    let d = ok(
        &claude,
        "describe_capability",
        json!({"names": ["roles.permissions.set"]}),
    )
    .await;
    assert_eq!(d["capabilities"][0]["risk"], "security", "{d}");
    let p = invoke(
        &claude,
        "roles.permissions.set",
        json!({"role": role, "reason": "contributors read titles", "permissions": [
            {"collection": "article", "action": "read", "fields": ["title", "views"]}
        ]}),
    )
    .await;
    assert_eq!(p["applied"], false, "{p}");
    assert_eq!(p["decision"]["outcome"], "needs_approval", "{p}");
    assert_eq!(p["change_set"]["ops"][0]["kind"], "permission", "{p}");
    let id = p["id"].as_str().unwrap().to_string();
    let (s, _) = person.get("/items/article").await;
    assert_eq!(
        s,
        StatusCode::FORBIDDEN,
        "nothing applied before the approval"
    );
    // The agent cannot approve its own proposal.
    let (s, _) = claude
        .post(&format!("/change-sets/{id}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // A person approves: the permissions are live, limited to the fields.
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{id}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["status"], "applied", "{b}");
    let (s, b) = person.get("/items/article").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"][0]["title"], "alpha", "{b}");
    assert!(b["data"][0].get("secret").is_none(), "{b}");

    // An agent without administrator rights does not see the capability.
    let (_, plain) = agent(&env, json!({"name": "Plain", "cap_role_id": role})).await;
    let hits = find(&plain, json!({"query": "permissions"})).await;
    assert!(
        !hits.iter().any(|h| h == "roles.permissions.set"),
        "{hits:?}"
    );

    env.cleanup().await;
}

// ------------------------------------------ relations, hybrid, micro servers

async fn names_at(c: &Client, path: &str) -> Vec<String> {
    let tools = rpc_at(c, path, "tools/list", json!({})).await;
    tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn relations_are_typed_writable_filterable_and_expandable() {
    let env = Env::with_flex().await;
    let cap = admin_role(&env).await;
    let (_, claude) = agent(
        &env,
        json!({"name": "Editor", "cap_role_id": cap, "autonomy_level": "edit"}),
    )
    .await;
    env.collection("person", json!([{"name": "name", "type": "string"}]))
        .await;
    env.collection("tag", json!([{"name": "label", "type": "string"}]))
        .await;
    // The relations are added through capabilities too.
    let p = invoke(
        &claude,
        "schema.collection.create",
        json!({"name": "post", "fields": [{"name": "title", "type": "string"}],
               "relations": [{"name": "author", "kind": "many_to_one", "target": "person",
                              "inverse": "posts"}]}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    let p = invoke(
        &claude,
        "schema.relation.add",
        json!({"collection": "post",
               "relation": {"name": "tags", "kind": "many_to_many", "target": "tag"}}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    let (_, ada) = env
        .admin
        .post("/items/person", json!({"name": "Ada"}))
        .await;
    let ada = ada["data"]["id"].as_str().unwrap().to_string();
    let (_, t) = env.admin.post("/items/tag", json!({"label": "rust"})).await;
    let tag = t["data"]["id"].as_str().unwrap().to_string();

    // The item capabilities know the relations.
    let d = ok(
        &claude,
        "describe_capability",
        json!({"names": ["items.post.create", "items.post.search", "items.person.get"]}),
    )
    .await;
    let data = &d["capabilities"][0]["input_schema"]["properties"]["data"]["properties"];
    assert_eq!(data["author_id"]["format"], "uuid", "{d}");
    assert_eq!(data["tags"]["items"]["format"], "uuid", "{d}");
    let search = &d["capabilities"][1];
    assert!(
        search["description"]
            .as_str()
            .unwrap()
            .contains("author (many_to_one -> person"),
        "{search}"
    );
    assert!(search["input_schema"]["properties"]["expand"].is_object());
    assert!(
        d["capabilities"][2]["description"]
            .as_str()
            .unwrap()
            .contains("posts (one_to_many <- post.author"),
        "{d}"
    );

    // Write with a key and an id list, through a change set.
    let p = invoke(
        &claude,
        "items.post.create",
        json!({"data": {"title": "Hello", "author_id": ada, "tags": [tag]}}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    // A reference to a missing item is refused like REST refuses it.
    let missing = "00000000-0000-4000-8000-000000000001";
    let p = invoke(
        &claude,
        "items.post.create",
        json!({"data": {"title": "Orphan", "author_id": missing}}),
    )
    .await;
    assert_ne!(p["applied"], true, "{p}");

    // Filter across the relation, embed it, select nested fields.
    let s = invoke(
        &claude,
        "items.post.search",
        json!({"filter": {"author.name": "Ada"}, "expand": ["author", "tags"]}),
    )
    .await;
    assert_eq!(s["total_count"], 1, "{s}");
    assert_eq!(s["items"][0]["author"]["name"], "Ada", "{s}");
    assert_eq!(s["items"][0]["tags"][0]["label"], "rust", "{s}");
    let s = invoke(
        &claude,
        "items.post.search",
        json!({"fields": ["title", "author.name"]}),
    )
    .await;
    assert_eq!(s["items"][0]["author"], json!({"name": "Ada"}), "{s}");
    let g = invoke(
        &claude,
        "items.person.get",
        json!({"id": ada, "expand": ["posts"]}),
    )
    .await;
    assert_eq!(g["item"]["posts"][0]["title"], "Hello", "{g}");
    // A relation that does not exist is the error REST gives.
    let e = invoke_fails(&claude, "items.post.search", json!({"expand": ["editor"]})).await;
    assert_eq!(e["status"], 400, "{e}");

    // Hybrid collections: the same reads and writes, through change sets
    // whose flex part commits after the main transaction (ADR-023).
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "product", "mode": "hybrid", "fields": [
                {"name": "title", "type": "string"},
                {"name": "color", "type": "string", "storage": "flex"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let (s, b) = env
        .admin
        .post("/items/product", json!({"title": "Mug", "color": "red"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let mug = b["data"]["id"].as_str().unwrap().to_string();
    let hits = find(&claude, json!({"collection": "product"})).await;
    for c in [
        "items.product.search",
        "items.product.create",
        "items.product.update",
        "items.product.delete",
    ] {
        assert!(hits.iter().any(|h| h == c), "{c} in {hits:?}");
    }
    let s = invoke(
        &claude,
        "items.product.search",
        json!({"filter": {"color": "red"}}),
    )
    .await;
    assert_eq!(s["items"][0]["title"], "Mug", "{s}");
    // A write of both parts, applied at level `edit` as a change set.
    let p = invoke(
        &claude,
        "items.product.create",
        json!({"data": {"title": "Bowl", "color": "blue"}}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    assert_eq!(p["change_set"]["status"], "applied", "{p}");
    assert_eq!(p["change_set"]["ops"][0]["kind"], "item_create", "{p}");
    let p = invoke(
        &claude,
        "items.product.update",
        json!({"id": mug, "data": {"color": "green"}}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    let set = p["change_set"]["id"].as_str().unwrap().to_string();
    let (_, b) = env
        .admin
        .get(&list_uri("product", &json!({"title": "Bowl"}), ""))
        .await;
    assert_eq!(b["data"][0]["color"], "blue", "{b}");
    let doc: Option<Value> =
        sqlx::query_scalar("SELECT doc FROM flex_entities WHERE id = $1::uuid")
            .bind(&mug)
            .fetch_optional(&env.flex_pool().await)
            .await
            .unwrap();
    assert_eq!(doc.unwrap()["color"], "green", "the flex part is committed");
    // The write is in the activity log once, with its change set.
    let pool = env.db.pool(2).await;
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ochna_activity WHERE change_set_id = $1::uuid AND action = 'item.update'",
    )
    .bind(&set)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    let d = ok(
        &claude,
        "describe_collection",
        json!({"collection": "product"}),
    )
    .await;
    assert_eq!(d["mode"], "hybrid", "{d}");
    assert!(d.get("agent_writes").is_none(), "{d}");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn micro_servers_serve_one_domain_as_direct_tools() {
    let env = Env::new().await;
    env.article_collection().await;
    env.article(json!({"title": "alpha"})).await;

    // /mcp/d/items: the items capabilities, and nothing else.
    let names = names_at(&env.admin, "/mcp/d/items").await;
    assert!(
        names.contains(&"items.article.search".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"items.article.create".to_string()),
        "{names:?}"
    );
    assert!(names.iter().all(|n| n.starts_with("items.")), "{names:?}");
    let (v, err) = tool_at(
        &env.admin,
        "/mcp/d/items",
        "items.article.search",
        json!({}),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["items"][0]["title"], "alpha", "{v}");

    // /mcp/d/schema: schema capabilities only; the shortcuts and the
    // discovery tools are not tools here.
    let names = names_at(&env.admin, "/mcp/d/schema").await;
    assert!(names.contains(&"schema.field.add".to_string()), "{names:?}");
    assert!(
        names.contains(&"schema.relation.add".to_string()),
        "{names:?}"
    );
    assert!(names.iter().all(|n| n.starts_with("schema.")), "{names:?}");
    for (tool, args) in [
        ("items.article.search", json!({})),
        ("invoke", json!({"name": "items.article.search"})),
        ("search_items", json!({"collection": "article"})),
    ] {
        let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                         "params": {"name": tool, "arguments": args}});
        let r = env
            .admin
            .request(
                Method::POST,
                "/mcp/d/schema",
                &[
                    ("content-type", "application/json"),
                    ("accept", "application/json, text/event-stream"),
                    ("mcp-protocol-version", "2025-11-25"),
                    ("host", "localhost:8080"),
                ],
                Body::from(msg.to_string()),
            )
            .await;
        assert!(r.json().get("error").is_some(), "{tool}: {}", r.json());
    }
    let init = rpc_at(
        &env.admin,
        "/mcp/d/schema",
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "t", "version": "1"}}),
    )
    .await;
    assert!(
        init["instructions"]
            .as_str()
            .unwrap()
            .contains("'schema' capabilities only"),
        "{init}"
    );

    // Same permission path: a reader role sees only what it may do.
    let role = env.role("reader").await;
    env.permissions(
        &role,
        json!([{"collection": "article", "action": "read", "fields": ["title"]}]),
    )
    .await;
    let (_, reader) = env.user("reader", Some(&role)).await;
    let names = names_at(&reader, "/mcp/d/items").await;
    assert!(
        names.contains(&"items.article.search".to_string()),
        "{names:?}"
    );
    assert!(
        !names.contains(&"items.article.create".to_string()),
        "{names:?}"
    );
    assert!(
        names_at(&reader, "/mcp/d/schema")
            .await
            .iter()
            .all(|n| !n.ends_with(".add"))
    );

    // Same audit: the call above left a capability.invoke activity.
    let (_, b) = env
        .admin
        .get("/activity?action=capability.invoke&limit=100")
        .await;
    assert!(
        b["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["summary"]["capability"] == "items.article.search"),
        "{b}"
    );
    // Unknown domains are not served.
    let r = env
        .admin
        .request(
            Method::POST,
            "/mcp/d/nope",
            &[("content-type", "application/json")],
            Body::from("{}"),
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    env.cleanup().await;
}
