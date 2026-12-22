//! The API layer and settings (MF5, ADR-030), against a real PostgreSQL:
//! the settings registry over REST and its enforcement on REST, GraphQL,
//! SOAP and agent tokens; GraphQL persisted queries; and the same through
//! change sets proposed by an agent over `/mcp`, where a `security` setting
//! waits for an administrator who is a person.

mod common;

use axum::{
    body::Body,
    http::{Method, StatusCode},
};
use common::*;
use serde_json::{Value, json};

async fn rpc(c: &Client, method: &str, params: Value) -> Value {
    let headers = [
        ("content-type", "application/json"),
        ("accept", "application/json, text/event-stream"),
        ("mcp-protocol-version", "2025-11-25"),
        ("host", "localhost:8080"),
    ];
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let r = c
        .request(Method::POST, "/mcp", &headers, Body::from(msg.to_string()))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{method}");
    let body = r.json();
    assert!(body.get("error").is_none(), "{method}: {body}");
    body["result"].clone()
}

async fn invoke(c: &Client, capability: &str, args: Value) -> Value {
    let res = rpc(
        c,
        "tools/call",
        json!({"name": "invoke", "arguments": {"name": capability, "arguments": args}}),
    )
    .await;
    assert!(res["isError"] != true, "{capability}({args}): {res}");
    res["structuredContent"].clone()
}

async fn find(c: &Client, query: &str) -> Vec<String> {
    let res = rpc(
        c,
        "tools/call",
        json!({"name": "find_capabilities", "arguments": {"query": query, "limit": 50}}),
    )
    .await;
    res["structuredContent"]["capabilities"]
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
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn agent(env: &Env, body: Value) -> (String, Client) {
    let (s, b) = env.admin.post("/agents", body).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let id = b["data"]["id"].as_str().unwrap().to_string();
    let (s, t) = env
        .admin
        .post(&format!("/agents/{id}/tokens"), json!({"name": "run"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{t}");
    (
        id,
        Client::bearer(&env.node, t["data"]["token"].as_str().unwrap()),
    )
}

async fn graphql(c: &Client, body: Value) -> Value {
    let r = c
        .request(
            Method::POST,
            "/graphql",
            &[("content-type", "application/json")],
            Body::from(body.to_string()),
        )
        .await;
    r.json()
}

fn code(v: &Value) -> &str {
    v["errors"][0]["extensions"]["code"].as_str().unwrap_or("")
}

async fn reader(env: &Env) -> Client {
    let role = env.role("reader").await;
    env.permissions(&role, json!([{"collection": "article", "action": "read"}]))
        .await;
    env.user("reader", Some(&role)).await.1
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_are_listed_changed_reset_and_enforced() {
    let env = Env::new().await;
    env.article_collection().await;
    for i in 0..5 {
        env.article(json!({"title": format!("a{i}")})).await;
    }
    let person = reader(&env).await;

    let (s, b) = env.admin.get("/settings").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let keys: Vec<&str> = b["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["key"].as_str().unwrap())
        .collect();
    assert!(keys.contains(&"rest.max_limit") && keys.contains(&"auth.agent_token_ttl_secs"));
    let (_, b) = env.admin.get("/settings?group=auth").await;
    assert!(
        b["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["class"] == "security"),
        "{b}"
    );
    let (s, _) = env.admin.get("/settings?group=nope").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, b) = env.admin.get("/settings/rest.max_limit").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["data"]["value"], 1000, "{b}");
    assert_eq!(b["data"]["source"], "default", "{b}");
    let (s, _) = env.admin.get("/settings/rest.nope").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // People who are not administrators neither read nor change them.
    let (s, _) = person.get("/settings").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = person
        .put("/settings/rest.max_limit", json!({"value": 2}))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Values are checked.
    for bad in [json!(0), json!(1001), json!("2"), json!(true), Value::Null] {
        let (s, b) = env
            .admin
            .put("/settings/rest.max_limit", json!({ "value": bad }))
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}: {b}");
    }

    // rest.max_limit and rest.default_limit shape REST lists.
    let (s, b) = env
        .admin
        .put("/settings/rest.max_limit", json!({"value": 3}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["source"], "stored");
    let (s, b) = person.get("/items/article?limit=4").await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{b}");
    assert_eq!(b["error"]["code"], "limit_exceeded", "{b}");
    let (_, b) = person.get("/items/article").await;
    assert_eq!(
        b["data"].as_array().unwrap().len(),
        3,
        "default capped by the max"
    );
    let (s, _) = env
        .admin
        .put("/settings/rest.default_limit", json!({"value": 2}))
        .await;
    assert_eq!(s, StatusCode::OK);
    let (_, b) = person.get("/items/article").await;
    assert_eq!(b["data"].as_array().unwrap().len(), 2);
    let (s, b) = env.admin.delete("/settings/rest.max_limit").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["data"]["source"], "default");
    let (s, b) = person.get("/items/article?limit=5").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"].as_array().unwrap().len(), 5);

    // soap.enabled
    let (s, _) = env.admin.get("/soap?wsdl").await;
    assert_eq!(s, StatusCode::OK);
    env.admin
        .put("/settings/soap.enabled", json!({"value": false}))
        .await;
    let (s, _) = env.admin.get("/soap?wsdl").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    env.admin.delete("/settings/soap.enabled").await;
    let (s, _) = env.admin.get("/soap?wsdl").await;
    assert_eq!(s, StatusCode::OK);

    // graphql.max_depth
    let q = json!({"query": "{ article_list { items { id title } } }"});
    let v = graphql(&person, q.clone()).await;
    assert!(v.get("errors").is_none(), "{v}");
    env.admin
        .put("/settings/graphql.max_depth", json!({"value": 1}))
        .await;
    let v = graphql(&person, q).await;
    assert_eq!(code(&v), "query_too_deep", "{v}");

    // auth.agent_token_ttl_secs
    env.admin
        .put("/settings/auth.agent_token_ttl_secs", json!({"value": 600}))
        .await;
    let (s, b) = env.admin.post("/agents", json!({"name": "ttl"})).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let id = b["data"]["id"].as_str().unwrap();
    let (_, t) = env
        .admin
        .post(&format!("/agents/{id}/tokens"), json!({"name": "t"}))
        .await;
    let exp: chrono::DateTime<chrono::Utc> =
        serde_json::from_value(t["data"]["expires_at"].clone()).unwrap();
    let left = exp - chrono::Utc::now();
    assert!(
        left <= chrono::Duration::seconds(600) && left > chrono::Duration::seconds(500),
        "{left}"
    );

    // Every change is in the activity log.
    let (_, log) = env.admin.get("/activity?action=settings.set").await;
    assert!(log["data"].as_array().unwrap().len() >= 7, "{log}");

    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn persisted_queries_run_by_hash_or_name_and_can_be_required() {
    let env = Env::new().await;
    env.article_collection().await;
    env.article(json!({"title": "alpha"})).await;
    let person = reader(&env).await;
    let text = "query Recent { article_list(limit: 5) { items { id title } } }";

    let (s, b) = env
        .admin
        .post(
            "/graphql/persisted-queries",
            json!({"name": "recent", "query": text, "description": "Latest articles"}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let hash = b["data"]["sha256"].as_str().unwrap().to_string();
    assert_eq!(hash.len(), 64);
    let (s, _) = env
        .admin
        .post(
            "/graphql/persisted-queries",
            json!({"name": "recent", "query": "{ article_list { items { id } } }"}),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = env
        .admin
        .post(
            "/graphql/persisted-queries",
            json!({"name": "broken", "query": "{ article { id }"}),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = person
        .post(
            "/graphql/persisted-queries",
            json!({"name": "mine", "query": text}),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, b) = env.admin.get("/graphql/persisted-queries").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["data"][0]["name"], "recent");
    let (s, b) = env
        .admin
        .get(&format!("/graphql/persisted-queries/{hash}"))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["data"]["query"], text);

    // Run by hash (Apollo style) and by name (documentId), with the caller's permissions.
    let by_hash = graphql(
        &person,
        json!({"extensions": {"persistedQuery": {"version": 1, "sha256Hash": hash}}}),
    )
    .await;
    assert_eq!(
        by_hash["data"]["article_list"]["items"][0]["title"], "alpha",
        "{by_hash}"
    );
    let by_name = graphql(&person, json!({"documentId": "recent"})).await;
    assert_eq!(by_name["data"], by_hash["data"]);
    let v = graphql(&env.anon, json!({"documentId": "recent"})).await;
    assert!(
        v.get("errors").is_some(),
        "the Public role reads nothing: {v}"
    );
    let v = graphql(&person, json!({"documentId": "nope"})).await;
    assert_eq!(code(&v), "persisted_query_not_found", "{v}");
    let v = graphql(
        &person,
        json!({"documentId": "recent", "query": "{ article_list { items { id } } }"}),
    )
    .await;
    assert_eq!(code(&v), "persisted_query_mismatch", "{v}");

    // Persisted queries only: ad-hoc queries are refused, except for administrators.
    env.admin
        .put(
            "/settings/graphql.persisted_queries_only",
            json!({"value": true}),
        )
        .await;
    let v = graphql(
        &person,
        json!({"query": "{ article_list { items { id } } }"}),
    )
    .await;
    assert_eq!(code(&v), "persisted_query_required", "{v}");
    let v = graphql(&person, json!({"documentId": format!("sha256:{hash}")})).await;
    assert_eq!(
        v["data"]["article_list"]["items"][0]["title"], "alpha",
        "{v}"
    );
    let v = graphql(
        &env.admin,
        json!({"query": "{ article_list { items { id } } }"}),
    )
    .await;
    assert!(v.get("errors").is_none(), "{v}");

    let (s, _) = env.admin.delete("/graphql/persisted-queries/recent").await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let v = graphql(&person, json!({"documentId": "recent"})).await;
    assert_eq!(code(&v), "persisted_query_not_found", "{v}");

    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_manages_the_api_layer_and_a_security_setting_waits_for_a_person() {
    let env = Env::new().await;
    env.article_collection().await;
    let cap = admin_role(&env).await;
    let (_, claude) = agent(
        &env,
        json!({"name": "Mesh helper", "cap_role_id": cap, "autonomy_level": "publish"}),
    )
    .await;

    let hits = find(&claude, "settings").await;
    for c in ["settings.list", "settings.get", "settings.set"] {
        assert!(hits.iter().any(|h| h == c), "{c}: {hits:?}");
    }
    let hits = find(&claude, "persisted query").await;
    assert!(
        hits.iter().any(|h| h == "mesh.graphql.persisted_query.add"),
        "{hits:?}"
    );
    let list = invoke(&claude, "settings.list", json!({"group": "rest"})).await;
    assert_eq!(list["data"].as_array().unwrap().len(), 2, "{list}");

    // An instant setting applies within the agent's level.
    let p = invoke(
        &claude,
        "settings.set",
        json!({"key": "rest.max_limit", "value": 50}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    assert_eq!(p["change_set"]["ops"][0]["kind"], "ext", "{p}");
    let got = invoke(&claude, "settings.get", json!({"key": "rest.max_limit"})).await;
    assert_eq!(got["data"]["value"], 50, "{got}");

    // A persisted query added by the agent runs.
    let p = invoke(
        &claude,
        "mesh.graphql.persisted_query.add",
        json!({"name": "titles", "query": "{ article_list { items { title } } }"}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    let v = graphql(&env.admin, json!({"documentId": "titles"})).await;
    assert!(v.get("errors").is_none(), "{v}");
    // Dropping it is destructive: it waits.
    let p = invoke(
        &claude,
        "mesh.graphql.persisted_query.drop",
        json!({"name": "titles"}),
    )
    .await;
    assert_eq!(p["applied"], false, "{p}");
    assert_eq!(p["risk"], "destructive", "{p}");

    // A security setting waits for a person at the highest level.
    let p = invoke(
        &claude,
        "settings.set",
        json!({"key": "auth.agent_token_ttl_secs", "value": 120, "reason": "short-lived tokens"}),
    )
    .await;
    assert_eq!(p["applied"], false, "{p}");
    assert_eq!(p["risk"], "security", "{p}");
    assert_eq!(p["decision"]["outcome"], "needs_approval", "{p}");
    let id = p["id"].as_str().unwrap().to_string();
    let (_, b) = env.admin.get("/settings/auth.agent_token_ttl_secs").await;
    assert_eq!(b["data"]["source"], "default", "nothing applied: {b}");
    // Not the agent, not a designated approver of destructive sets.
    let (s, _) = claude
        .post(&format!("/change-sets/{id}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, b) = env
        .admin
        .post(
            "/roles",
            json!({"name": "approvers", "app_access": true, "approve_change_sets": "destructive"}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let approver_role = b["data"]["id"].as_str().unwrap().to_string();
    let (_, approver) = env.user("approver", Some(&approver_role)).await;
    let (s, b) = approver
        .post(&format!("/change-sets/{id}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{b}");
    assert_eq!(b["error"]["code"], "approval_level_too_low", "{b}");
    // An administrator who is a person approves: it applies.
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{id}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["status"], "applied", "{b}");
    assert_eq!(b["data"]["risk"], "security", "{b}");
    let (_, b) = env.admin.get("/settings/auth.agent_token_ttl_secs").await;
    assert_eq!(b["data"]["value"], 120, "{b}");
    // Undo puts the default back.
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{id}/undo"), json!({}))
        .await;
    assert!(s.is_success(), "{b}");
    let (_, b) = env.admin.get("/settings/auth.agent_token_ttl_secs").await;
    assert_eq!(b["data"]["source"], "default", "{b}");

    // Raw operations are checked when proposed.
    let (s, b) = claude
        .post(
            "/change-sets",
            json!({"title": "bad", "ops": [
                {"kind": "ext", "domain": "settings", "op": "set",
                 "payload": {"key": "rest.max_limit", "value": 0}}
            ]}),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");
    let (s, _) = claude
        .post(
            "/change-sets",
            json!({"title": "bad", "ops": [{"kind": "ext", "domain": "nope", "op": "x"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Agents without administrator rights see none of it.
    let role = env.role("plain").await;
    let (_, plain) = agent(&env, json!({"name": "Plain", "cap_role_id": role})).await;
    let hits = find(&plain, "settings persisted").await;
    assert!(
        !hits
            .iter()
            .any(|h| h.starts_with("settings.") || h.starts_with("mesh.")),
        "{hits:?}"
    );

    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn schedules_drafts_and_roles_are_change_sets() {
    let env = Env::new().await;
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "post", "workflow": "draft_publish",
                   "fields": [{"name": "title", "type": "string", "nullable": false}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let (_, b) = env
        .admin
        .post("/items/post", json!({"title": "Notes"}))
        .await;
    let id = b["data"]["id"].as_str().unwrap().to_string();
    let cap = admin_role(&env).await;
    let (_, publisher) = agent(
        &env,
        json!({"name": "Publisher", "cap_role_id": cap, "autonomy_level": "publish"}),
    )
    .await;
    let (_, editor) = agent(
        &env,
        json!({"name": "Editor", "cap_role_id": cap, "autonomy_level": "edit"}),
    )
    .await;

    // Publish check: a read.
    let v = invoke(&publisher, "items.post.preview_publish", json!({"id": id})).await;
    assert_eq!(v["publishable"], true, "{v}");

    // Scheduling needs autonomy level publish to apply alone.
    let when = (chrono::Utc::now() + chrono::Duration::days(30)).to_rfc3339();
    let p = invoke(
        &editor,
        "items.post.set_schedule",
        json!({"id": id, "publish_at": when}),
    )
    .await;
    assert_eq!(p["applied"], false, "{p}");
    assert_eq!(p["decision"]["outcome"], "needs_approval", "{p}");
    let p = invoke(
        &publisher,
        "items.post.set_schedule",
        json!({"id": id, "publish_at": when}),
    )
    .await;
    assert_eq!(p["applied"], true, "{p}");
    let set = p["id"].as_str().unwrap().to_string();
    let (_, b) = env.admin.get(&format!("/items/post/{id}")).await;
    assert!(b["data"]["publish_at"].is_string(), "{b}");
    assert_eq!(b["data"]["status"], "draft", "{b}");
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{set}/undo"), json!({}))
        .await;
    assert!(s.is_success(), "{b}");
    let (_, b) = env.admin.get(&format!("/items/post/{id}")).await;
    assert!(b["data"]["publish_at"].is_null(), "undo clears it: {b}");

    // Discarding a pending draft version is destructive: a person approves.
    let (s, b) = env
        .admin
        .post(&format!("/items/post/{id}/publish"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (s, b) = env
        .admin
        .patch(&format!("/items/post/{id}"), json!({"title": "Notes v2"}))
        .await;
    assert!(s.is_success(), "{b}");
    let (s, _) = env.admin.get(&format!("/items/post/{id}/draft")).await;
    assert_eq!(s, StatusCode::OK, "a pending draft exists");
    let p = invoke(&publisher, "items.post.drop_draft", json!({"id": id})).await;
    assert_eq!(p["applied"], false, "{p}");
    assert_eq!(p["risk"], "destructive", "{p}");
    let set = p["id"].as_str().unwrap();
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{set}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["status"], "applied", "{b}");
    let (s, _) = env.admin.get(&format!("/items/post/{id}/draft")).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "the draft is gone");
    let (_, b) = env.admin.get(&format!("/items/post/{id}")).await;
    assert_eq!(b["data"]["title"], "Notes", "{b}");

    // Roles: security class, a person approves; undo brings a deleted role back.
    let p = invoke(
        &publisher,
        "roles.create",
        json!({"name": "Proofreaders", "app_access": true}),
    )
    .await;
    assert_eq!(p["applied"], false, "{p}");
    assert_eq!(p["risk"], "security", "{p}");
    let set = p["id"].as_str().unwrap();
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{set}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (_, roles) = env.admin.get("/roles").await;
    let role = roles["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Proofreaders")
        .expect("created")["id"]
        .as_str()
        .unwrap()
        .to_string();
    env.permissions(&role, json!([{"collection": "post", "action": "read"}]))
        .await;
    let p = invoke(
        &publisher,
        "roles.update",
        json!({"id": role, "description": "Read posts"}),
    )
    .await;
    let set = p["id"].as_str().unwrap();
    env.admin
        .post(&format!("/change-sets/{set}/approve"), json!({}))
        .await;
    let (_, b) = env.admin.get(&format!("/roles/{role}")).await;
    assert_eq!(b["data"]["description"], "Read posts", "{b}");
    let p = invoke(&publisher, "roles.delete", json!({"id": role})).await;
    let set = p["id"].as_str().unwrap().to_string();
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{set}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (s, _) = env.admin.get(&format!("/roles/{role}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{set}/undo"), json!({}))
        .await;
    assert!(s.is_success(), "{b}");
    let (s, b) = env.admin.get(&format!("/roles/{role}/permissions")).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(
        b["data"][0]["collection"], "post",
        "permissions are back: {b}"
    );
    // The approver reads in the summary what a role may do, not only the
    // title that the agent chose.
    for (cap, args, says) in [
        (
            "roles.create",
            json!({"title": "Fix a typo", "name": "Helpers", "admin_access": true}),
            "create role 'Helpers': ADMINISTRATOR ACCESS",
        ),
        (
            "roles.update",
            json!({"title": "Fix a typo", "id": role, "admin_access": true,
                   "approve_change_sets": "destructive"}),
            "ADMINISTRATOR ACCESS, approves change sets: destructive",
        ),
    ] {
        let p = invoke(&publisher, cap, args).await;
        let set = p["id"].as_str().unwrap();
        let (_, b) = env.admin.get(&format!("/change-sets/{set}")).await;
        let summary = b["data"]["plan"]["ops"][0]["summary"].as_str().unwrap();
        assert!(summary.contains(says), "{summary}");
    }
    // An agent never changes its own role.
    let p = invoke(
        &publisher,
        "roles.update",
        json!({"id": cap, "description": "mine"}),
    )
    .await;
    assert_eq!(p["decision"]["outcome"], "refused", "{p}");

    env.cleanup().await;
}
