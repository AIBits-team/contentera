//! `max_tokens_per_day` (ADR-015, task A4): the agent's runtime reports the
//! model tokens it spent; once today's total reaches the limit, proposals and
//! MCP tool calls answer `429 agent_budget_exceeded` until 00:00 UTC.

mod common;

use axum::{
    body::Body,
    http::{Method, StatusCode},
};
use common::*;
use serde_json::{Value, json};

async fn mcp_raw(c: &Client, msg: Value) -> Reply {
    let headers = [
        ("content-type", "application/json"),
        ("accept", "application/json, text/event-stream"),
        ("mcp-protocol-version", "2025-11-25"),
        ("host", "localhost:8080"),
    ];
    c.request(Method::POST, "/mcp", &headers, Body::from(msg.to_string()))
        .await
}

/// Call a tool; returns (structuredContent, isError).
async fn tool(c: &Client, name: &str, args: Value) -> (Value, bool) {
    let r = mcp_raw(
        c,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": name, "arguments": args}}),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{name}");
    let body = r.json();
    assert!(body.get("error").is_none(), "{name}: {body}");
    let res = &body["result"];
    (res["structuredContent"].clone(), res["isError"] == true)
}

fn code(b: &Value) -> &str {
    b["error"]["code"].as_str().unwrap_or("<no error code>")
}

/// An editor role that reads and creates articles, a person with it, and an
/// agent of that person with an agent token.
async fn agent(env: &Env, limits: Value) -> (String, Client) {
    let role = env.role("editor").await;
    env.permissions(
        &role,
        json!([{"collection": "article", "action": "read"},
               {"collection": "article", "action": "create"}]),
    )
    .await;
    let (owner_id, _) = env.user("ed", Some(&role)).await;
    let mut body = json!({"name": "writer", "owner_user_id": owner_id});
    body.as_object_mut()
        .unwrap()
        .extend(limits.as_object().unwrap().clone());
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

async fn propose(bot: &Client, title: &str) -> (StatusCode, Value) {
    bot.post(
        "/change-sets",
        json!({"title": title, "ops": [{"kind": "item_create", "collection": "article",
                                        "data": {"title": title}}]}),
    )
    .await
}

async fn report(bot: &Client, tokens: i64) -> Value {
    let (s, b) = bot
        .post("/agents/me/usage", json!({"tokens": tokens}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    b["data"].clone()
}

fn details(e: &Value) -> Value {
    json!({"budget": e["details"]["budget"], "limit": e["details"]["limit"],
           "used": e["details"]["used"]})
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_over_its_token_budget_gets_budget_exceeded() {
    let env = Env::new().await;
    env.article_collection().await;
    let (agent_id, bot) = agent(&env, json!({"max_tokens_per_day": 1000})).await;

    // The runtime sees its budget before it spends anything.
    let (s, me) = bot.get("/agents/me").await;
    assert_eq!(s, StatusCode::OK, "{me}");
    assert_eq!(me["data"]["id"], agent_id.as_str(), "{me}");
    assert_eq!(me["data"]["max_tokens_per_day"], 1000, "{me}");
    assert_eq!(me["data"]["usage"]["tokens"], 0, "{me}");

    // Under the limit: everything works.
    let r = report(&bot, 600).await;
    assert_eq!(
        r,
        json!({"budget": "max_tokens_per_day", "limit": 1000, "used": 600,
               "remaining": 400, "exceeded": false, "resets_at": r["resets_at"]})
    );
    assert_eq!(propose(&bot, "one").await.0, StatusCode::CREATED);
    let (_, err) = tool(&bot, "describe_schema", json!({})).await;
    assert!(!err);

    // The report that crosses the limit is recorded in full (the tokens are
    // spent), and says the agent is out.
    let r = report(&bot, 500).await;
    assert_eq!(
        (r["used"].clone(), r["remaining"].clone()),
        (json!(1100), json!(0))
    );
    assert_eq!(r["exceeded"], true, "{r}");

    // From now on proposals and tool calls are refused, on REST and MCP alike.
    let (s, rest) = propose(&bot, "two").await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{rest}");
    assert_eq!(code(&rest), "agent_budget_exceeded", "{rest}");
    assert_eq!(
        details(&rest["error"]),
        json!({"budget": "max_tokens_per_day", "limit": 1000, "used": 1100})
    );
    assert!(rest["error"]["details"]["retry_after"].as_i64().unwrap() >= 1);
    let (mcp, is_err) = tool(&bot, "describe_schema", json!({})).await;
    assert!(is_err, "{mcp}");
    assert_eq!(mcp["error"]["status"], 429, "{mcp}");
    assert_eq!(mcp["error"]["code"], "agent_budget_exceeded", "{mcp}");
    assert_eq!(details(&mcp["error"]), details(&rest["error"]));
    let (mcp, is_err) = tool(
        &bot,
        "propose_changes",
        json!({"title": "three", "ops": [{"kind": "item_create", "collection": "article",
                                          "data": {"title": "three"}}]}),
    )
    .await;
    assert!(
        is_err && mcp["error"]["code"] == "agent_budget_exceeded",
        "{mcp}"
    );
    // Further reports are still recorded.
    assert_eq!(report(&bot, 10).await["used"], 1110);

    // The refused calls did not count as proposals or tool calls; they are
    // counted as token refusals.
    let (_, a) = env.admin.get(&format!("/agents/{agent_id}")).await;
    let usage = &a["data"]["usage"];
    assert_eq!(usage["tokens"], 1110, "{a}");
    assert_eq!(usage["tokens_denied"], 3, "{a}");
    assert_eq!(usage["proposals"], 1, "{a}");
    assert_eq!(usage["tool_calls"], 1, "{a}");
    assert_eq!(usage["proposals_denied"], 0, "{a}");

    // The first refusal of the day is in the activity log.
    let (_, log) = env
        .admin
        .get("/activity?action=agent.budget_exceeded")
        .await;
    let rows = log["data"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{log}");
    assert_eq!(rows[0]["summary"]["budget"], "max_tokens_per_day", "{log}");
    assert_eq!(rows[0]["item"], agent_id.as_str(), "{log}");

    // A higher limit lets the agent go on at once.
    let (s, b) = env
        .admin
        .patch(
            &format!("/agents/{agent_id}"),
            json!({"max_tokens_per_day": 5000}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(propose(&bot, "four").await.0, StatusCode::CREATED);

    // A new UTC day is a new counter.
    let (s, _) = env
        .admin
        .patch(
            &format!("/agents/{agent_id}"),
            json!({"max_tokens_per_day": 1000}),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(propose(&bot, "five").await.0, StatusCode::TOO_MANY_REQUESTS);
    let pool = env.db.pool(2).await;
    sqlx::query("UPDATE ochna_agent_usage SET day = day - 1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(propose(&bot, "six").await.0, StatusCode::CREATED);
    pool.close().await;
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_zero_token_budget_refuses_at_once_and_no_budget_is_unlimited() {
    let env = Env::new().await;
    env.article_collection().await;
    let (_, bot) = agent(&env, json!({"max_tokens_per_day": 0})).await;
    let (s, b) = propose(&bot, "one").await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{b}");
    assert_eq!(
        details(&b["error"]),
        json!({"budget": "max_tokens_per_day", "limit": 0, "used": 0})
    );
    let (mcp, is_err) = tool(&bot, "describe_schema", json!({})).await;
    assert!(
        is_err && mcp["error"]["code"] == "agent_budget_exceeded",
        "{mcp}"
    );

    // Without a limit, reports are counted and never refuse anything.
    let role = env.role("free").await;
    let (owner, _) = env.user("free", Some(&role)).await;
    let (s, b) = env
        .admin
        .post("/agents", json!({"name": "free", "owner_user_id": owner}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let id = b["data"]["id"].as_str().unwrap();
    let (_, t) = env
        .admin
        .post(&format!("/agents/{id}/tokens"), json!({"name": "run"}))
        .await;
    let free = Client::bearer(&env.node, t["data"]["token"].as_str().unwrap());
    let r = report(&free, 5_000_000).await;
    assert_eq!(r["limit"], Value::Null, "{r}");
    assert_eq!(r["remaining"], Value::Null, "{r}");
    assert_eq!(r["exceeded"], false, "{r}");
    let (_, is_err) = tool(&free, "describe_schema", json!({})).await;
    assert!(!is_err);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_agents_report_tokens_and_reports_are_checked() {
    let env = Env::new().await;
    env.article_collection().await;
    let (_, bot) = agent(&env, json!({"max_tokens_per_day": 100})).await;
    // People (administrators included) have no token budget.
    let (s, b) = env
        .admin
        .post("/agents/me/usage", json!({"tokens": 5}))
        .await;
    assert_eq!((s, code(&b)), (StatusCode::FORBIDDEN, "forbidden"), "{b}");
    assert_eq!(env.admin.get("/agents/me").await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        env.anon
            .post("/agents/me/usage", json!({"tokens": 5}))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    // Garbage is refused and not counted.
    for body in [
        json!({"tokens": -1}),
        json!({"tokens": 1_000_000_000_000_i64}),
        json!({"tokens": "many"}),
        json!({}),
        json!({"tokens": 1, "model": "x"}),
    ] {
        let (s, b) = bot.post("/agents/me/usage", body.clone()).await;
        assert!(
            s.is_client_error() && s != StatusCode::NOT_FOUND,
            "{body}: {s} {b}"
        );
    }
    let (_, me) = bot.get("/agents/me").await;
    assert_eq!(me["data"]["usage"]["tokens"], 0, "{me}");
    // An agent still cannot read other agents.
    assert_eq!(bot.get("/agents").await.0, StatusCode::FORBIDDEN);
    env.cleanup().await;
}
