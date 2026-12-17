//! Two in-process nodes on one database: schema propagation latency, DDL
//! serialisation and the polling fallback.

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::*;
use contentera_schema::sync::SyncConfig;
use serde_json::json;
use sqlx::Connection;

/// (5) Create through node A; node B's snapshot must reflect it in < 1 s.
#[tokio::test(flavor = "multi_thread")]
async fn schema_change_on_node_a_is_live_on_node_b_within_one_second() {
    let db = TestDb::create().await;
    let node_a = db.node("node-a").await;
    let node_b = db.node("node-b").await;
    let (a, b) = (Client::admin(&node_a).await, Client::admin(&node_b).await);
    // let both listeners attach before the first change
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(node_b.service.handle().version(), 0);

    let mut samples = Vec::new();
    for i in 1..=10 {
        let start = std::time::Instant::now();
        let (status, body) = a
            .post(
                "/schema/collections",
                json!({"name": format!("model_{i}"), "fields": [{"name": "title", "type": "string"}]}),
            )
            .await;
        let api_time = start.elapsed();
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let version = body["version"].as_i64().unwrap();
        assert_eq!(version, i);

        // Node A is live as soon as the API call returns.
        assert_eq!(node_a.service.handle().version(), version);

        // Node B converges through NOTIFY (+100 ms debounce).
        let elapsed_on_b = wait_until(Duration::from_secs(3), || async {
            node_b.service.handle().version() >= version
        })
        .await
        .expect("node B never converged");
        let total = start.elapsed();
        println!(
            "schema change #{i}: API call {:>6.1} ms, node B live after {:>6.1} ms total (waited {:.1} ms)",
            api_time.as_secs_f64() * 1e3,
            total.as_secs_f64() * 1e3,
            elapsed_on_b.as_secs_f64() * 1e3,
        );
        assert!(
            total < Duration::from_secs(1),
            "schema took {total:?} to reach node B (limit 1s)"
        );
        samples.push(total);

        // And B actually serves it.
        let (_, schema) = b.get("/schema").await;
        assert_eq!(schema["node_id"], "node-b");
        assert_eq!(schema["version"], version);
        assert!(
            schema["collections"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["name"] == format!("model_{i}")),
            "{schema}"
        );
    }
    let max = samples.iter().max().unwrap();
    let min = samples.iter().min().unwrap();
    let avg = samples.iter().sum::<Duration>() / samples.len() as u32;
    println!(
        "SCHEMA-TO-LIVE (create via A -> visible on B): min {:.1} ms, avg {:.1} ms, max {:.1} ms over {} changes",
        min.as_secs_f64() * 1e3,
        avg.as_secs_f64() * 1e3,
        max.as_secs_f64() * 1e3,
        samples.len()
    );

    drop((node_a, node_b));
    db.cleanup().await;
}

/// Concurrent DDL from different nodes is serialised by the advisory lock:
/// both succeed, versions are distinct and consecutive.
#[tokio::test(flavor = "multi_thread")]
async fn concurrent_changes_from_two_nodes_are_serialised() {
    let db = TestDb::create().await;
    let pool = db.pool(2).await;
    let node_a = db.node("node-a").await;
    let node_b = db.node("node-b").await;
    let (a, b) = (Client::admin(&node_a).await, Client::admin(&node_b).await);

    let mut versions = Vec::new();
    for round in 0..3 {
        let (ra, rb) = tokio::join!(
            a.post(
                "/schema/collections",
                json!({"name": format!("a_{round}"), "fields": [{"name": "x", "type": "text"}]})
            ),
            b.post(
                "/schema/collections",
                json!({"name": format!("b_{round}"), "fields": [{"name": "x", "type": "text"}]})
            ),
        );
        assert_eq!(ra.0, StatusCode::CREATED, "{}", ra.1);
        assert_eq!(rb.0, StatusCode::CREATED, "{}", rb.1);
        versions.push(ra.1["version"].as_i64().unwrap());
        versions.push(rb.1["version"].as_i64().unwrap());
    }
    versions.sort();
    assert_eq!(
        versions,
        [1, 2, 3, 4, 5, 6],
        "strictly monotonic, no gaps, no duplicates"
    );
    assert_eq!(counter(&pool).await, 6);
    assert_eq!(count(&pool, "ochna_schema_versions").await, 6);

    // Both nodes converge to all six collections.
    for n in [&node_a, &node_b] {
        wait_until(Duration::from_secs(3), || async {
            n.service.handle().version() == 6
        })
        .await
        .expect("converged");
        assert_eq!(n.service.snapshot().collections.len(), 6);
    }
    drop((node_a, node_b));
    db.cleanup().await;
}

/// If NOTIFY is never delivered (here: registry changed behind the server's
/// back with no pg_notify), the poll fallback still converges.
#[tokio::test(flavor = "multi_thread")]
async fn poll_fallback_converges_without_notification() {
    let db = TestDb::create().await;
    let pool = db.pool(2).await;
    let node = db
        .node_with(
            "node-poll",
            SyncConfig {
                debounce: Duration::from_millis(100),
                poll_interval: Duration::from_millis(300),
                ..SyncConfig::default()
            },
        )
        .await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    let mut tx = pool.begin().await.unwrap();
    sqlx::query("UPDATE ochna_schema_counter SET version = 7")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ochna_collections (id, name, table_name, created_version, updated_version) \
         VALUES (gen_random_uuid(), 'sneaky', 'c_sneaky', 7, 7)",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let took = wait_until(Duration::from_secs(3), || async {
        node.service.handle().version() == 7
    })
    .await
    .expect("poll fallback must converge");
    println!(
        "poll fallback converged after {:.0} ms (poll interval 300 ms)",
        took.as_secs_f64() * 1e3
    );
    assert!(node.service.snapshot().collection("sneaky").is_some());
    drop(node);
    db.cleanup().await;
}

/// A node that starts later loads the full current schema immediately.
#[tokio::test(flavor = "multi_thread")]
async fn late_joining_node_loads_current_schema() {
    let db = TestDb::create().await;
    let node_a = db.node("node-a").await;
    let a = Client::admin(&node_a).await;
    a.post(
        "/schema/collections",
        json!({"name": "early", "fields": [{"name": "t", "type": "text"}]}),
    )
    .await;

    let node_b = db.node("node-b").await;
    assert_eq!(node_b.service.handle().version(), 1);
    assert!(node_b.service.snapshot().collection("early").is_some());
    drop((node_a, node_b));
    db.cleanup().await;
}

// ------------------------------------------------------- the `mcp` role

/// A throw-away `redis-server` (Valkey speaks the same protocol) on a free
/// port, killed when dropped. `CONTENTERA_TEST_REDIS_SERVER` overrides the
/// binary (default `/usr/bin/redis-server`).
struct Redis {
    child: std::process::Child,
    port: u16,
}

impl Redis {
    async fn start() -> Redis {
        let bin = std::env::var("CONTENTERA_TEST_REDIS_SERVER")
            .unwrap_or_else(|_| "/usr/bin/redis-server".into());
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let child = std::process::Command::new(&bin)
            .args(["--port", &port.to_string(), "--bind", "127.0.0.1"])
            .args(["--save", "", "--appendonly", "no"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap_or_else(|e| {
                panic!("cannot start {bin}: {e} (set CONTENTERA_TEST_REDIS_SERVER)")
            });
        let redis = Redis { child, port };
        let up = wait_until(Duration::from_secs(10), || async {
            tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .is_ok()
        })
        .await;
        assert!(up.is_some(), "redis-server never listened on {port}");
        redis
    }

    fn settings(&self) -> contentera_server::valkey::ValkeySettings {
        let mut s = contentera_server::valkey::ValkeySettings::new(format!(
            "redis://127.0.0.1:{}",
            self.port
        ));
        // one installation per test run: other tests may share the server
        s.key_prefix = format!("t{}:", uuid::Uuid::new_v4().simple());
        s
    }
}

impl Drop for Redis {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// An `mcp` node served on a real port, as a separate pod would be.
struct McpPod {
    node: contentera_server::Node,
    base: String,
    stop: tokio::sync::watch::Sender<bool>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl McpPod {
    async fn start(
        db: &TestDb,
        id: &str,
        valkey: contentera_server::valkey::ValkeySettings,
    ) -> McpPod {
        let mut opts = test_options();
        opts.role = contentera_server::ServiceRole::Mcp;
        opts.valkey = Some(valkey);
        let node = db.node_opts(id, SyncConfig::default(), opts).await;
        assert_eq!(node.role(), contentera_server::ServiceRole::Mcp);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (stop, rx) = tokio::sync::watch::channel(false);
        let server = tokio::spawn(contentera_server::serve(listener, node.router.clone(), rx));
        McpPod {
            node,
            base,
            stop,
            server,
        }
    }

    /// What SIGTERM does in the binary: drain, then stop accepting.
    fn terminate(&self) {
        self.node.drain();
        let _ = self.stop.send(true);
    }
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap()
}

/// Call one MCP tool on `base` as `token`: (structuredContent, isError).
async fn call_tool(
    base: &str,
    token: &str,
    name: &str,
    args: serde_json::Value,
) -> (serde_json::Value, bool) {
    let r = http()
        .post(format!("{base}/mcp"))
        .bearer_auth(token)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2025-11-25")
        .body(
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": name, "arguments": args}})
            .to_string(),
        )
        .send()
        .await
        .expect("mcp request");
    let status = r.status();
    let body: serde_json::Value = r.json().await.expect("mcp answer is JSON");
    assert_eq!(status.as_u16(), 200, "{name}: {body}");
    assert!(body.get("error").is_none(), "{name}: {body}");
    let res = &body["result"];
    (res["structuredContent"].clone(), res["isError"] == true)
}

async fn capability_names(base: &str, token: &str, collection: &str) -> Vec<String> {
    let (v, err) = call_tool(
        base,
        token,
        "find_capabilities",
        json!({"collection": collection}),
    )
    .await;
    assert!(!err, "{v}");
    v["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["name"].as_str().unwrap().to_string())
        .collect()
}

/// The administrator role's id (agents capped by it can do everything).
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

/// Create an agent as the administrator and mint a token: (id, secret).
async fn agent(env: &Env, body: serde_json::Value) -> (String, String) {
    let (s, b) = env.admin.post("/agents", body).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let id = b["data"]["id"].as_str().unwrap().to_string();
    let (s, t) = env
        .admin
        .post(&format!("/agents/{id}/tokens"), json!({"name": "run"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{t}");
    (id, t["data"]["token"].as_str().unwrap().to_string())
}

/// Two `mcp` nodes on their own ports, sharing PostgreSQL and Valkey, next to
/// an all-in-one node: they serve `/mcp` and the operational routes only,
/// share one agent budget, and both see a schema change within the lease.
#[tokio::test(flavor = "multi_thread")]
async fn two_mcp_nodes_share_budgets_and_see_schema_changes() {
    let redis = Redis::start().await;
    let valkey = redis.settings();
    let mut opts = test_options();
    opts.valkey = Some(valkey.clone());
    let env = Env::with_options(opts).await;
    env.collection("article", json!([{"name": "title", "type": "string"}]))
        .await;
    let cap = admin_role(&env).await;
    let (_, scout) = agent(
        &env,
        json!({"name": "scout", "cap_role_id": cap, "autonomy_level": "edit"}),
    )
    .await;
    let (chatty_id, chatty) = agent(
        &env,
        json!({"name": "chatty", "cap_role_id": cap, "max_tool_calls_per_day": 4}),
    )
    .await;

    let a = McpPod::start(&env.db, "mcp-a", valkey.clone()).await;
    let b = McpPod::start(&env.db, "mcp-b", valkey.clone()).await;
    let client = http();

    // Only /mcp and the operational routes are served.
    for pod in [&a, &b] {
        let connected = wait_until(Duration::from_secs(5), || async {
            pod.node
                .budgets()
                .valkey_connection()
                .is_some_and(|v| v.is_connected())
        })
        .await;
        assert!(connected.is_some(), "never connected to valkey");
        let r = client
            .get(format!("{}/ready", pod.base))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200);
        let ready: serde_json::Value = r.json().await.unwrap();
        assert_eq!(ready["role"], "mcp", "{ready}");
        assert_eq!(ready["valkey"], "connected", "{ready}");
        let r = client
            .get(format!("{}/health", pod.base))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200);
        for path in [
            "/items/article",
            "/schema",
            "/graphql",
            "/soap",
            "/openapi.json",
            "/agents",
        ] {
            let r = client
                .get(format!("{}{path}", pod.base))
                .bearer_auth(&scout)
                .send()
                .await
                .unwrap();
            assert_eq!(r.status().as_u16(), 404, "{path} is served by an mcp node");
        }
        let r = client
            .post(format!("{}/auth/login", pod.base))
            .json(&json!({"email": ADMIN_EMAIL, "password": ADMIN_PASSWORD}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 404, "login is served by an mcp node");
    }

    // One budget across both nodes: 4 calls in all, wherever they land.
    for pod in [&a, &b, &a, &b] {
        let (v, err) = call_tool(&pod.base, &chatty, "describe_schema", json!({})).await;
        assert!(!err, "{v}");
    }
    for pod in [&a, &b] {
        let (v, err) = call_tool(&pod.base, &chatty, "describe_schema", json!({})).await;
        assert!(err, "{v}");
        assert_eq!(v["error"]["code"], "agent_budget_exceeded", "{v}");
        assert_eq!(v["error"]["details"]["limit"], 4, "{v}");
    }
    // The all-in-one node reads the same counters.
    let (_, got) = env.admin.get(&format!("/agents/{chatty_id}")).await;
    assert_eq!(got["data"]["usage"]["tool_calls"], 4, "{got}");
    assert_eq!(got["data"]["usage"]["tool_calls_denied"], 2, "{got}");
    // Nothing was counted in PostgreSQL.
    let pool = env.db.pool(1).await;
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ochna_agent_usage")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    pool.close().await;

    // Warm both catalogues, then change the schema through the other node.
    for pod in [&a, &b] {
        assert!(capability_names(&pod.base, &scout, "page").await.is_empty());
    }
    let before = (
        a.node.metrics().catalogue_invalidations(),
        b.node.metrics().catalogue_invalidations(),
    );
    let changed = std::time::Instant::now();
    env.collection("page", json!([{"name": "title", "type": "string"}]))
        .await;
    let lease = SyncConfig::default().lease;
    for pod in [&a, &b] {
        let seen = wait_until(lease + Duration::from_millis(500), || async {
            capability_names(&pod.base, &scout, "page")
                .await
                .iter()
                .any(|n| n == "items.page.search")
        })
        .await;
        assert!(seen.is_some(), "{} never saw the new collection", pod.base);
    }
    assert!(changed.elapsed() < lease + Duration::from_secs(1));
    // The per-pod catalogue cache was dropped by the change itself.
    assert!(a.node.metrics().catalogue_invalidations() > before.0);
    assert!(b.node.metrics().catalogue_invalidations() > before.1);

    // The Prometheus endpoint.
    let text = client
        .get(format!("{}/metrics", a.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        text.contains("contentera_mcp_requests_in_flight{node=\"mcp-a\"} 0"),
        "{text}"
    );
    assert!(
        text.contains("# TYPE contentera_mcp_requests_total counter"),
        "{text}"
    );

    for pod in [a, b] {
        pod.terminate();
        pod.server.await.unwrap().unwrap();
        let _ = pod.node.shutdown(Duration::from_secs(5)).await;
    }
    env.cleanup().await;
}

/// An `mcp` node told to stop finishes the calls it is serving: `/ready`
/// turns `503 draining`, new connections are refused, and the call in
/// flight completes before the server returns.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopping_mcp_node_finishes_its_in_flight_calls() {
    let redis = Redis::start().await;
    let env = Env::new().await;
    env.collection("post", json!([{"name": "title", "type": "string"}]))
        .await;
    let cap = admin_role(&env).await;
    let (_, bot) = agent(&env, json!({"name": "bot", "cap_role_id": cap})).await;
    let pod = McpPod::start(&env.db, "mcp-a", redis.settings()).await;

    // Hold the call inside the database with a table lock.
    let url = env.db.url();
    let mut lock = sqlx::PgConnection::connect(&url).await.unwrap();
    sqlx::query("BEGIN").execute(&mut lock).await.unwrap();
    sqlx::query("LOCK TABLE c_post IN ACCESS EXCLUSIVE MODE")
        .execute(&mut lock)
        .await
        .unwrap();
    let call = {
        let (base, bot) = (pod.base.clone(), bot.clone());
        tokio::spawn(async move {
            call_tool(&base, &bot, "count_items", json!({"collection": "post"})).await
        })
    };
    let waiting = wait_until(Duration::from_secs(10), || async {
        pod.node.metrics().mcp_in_flight() == 1
    })
    .await;
    assert!(waiting.is_some(), "the call never reached the node");
    let pool = env.db.pool(1).await;
    let blocked = wait_until(Duration::from_secs(10), || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
            >= 1
    })
    .await;
    pool.close().await;
    assert!(blocked.is_some(), "the call never waited for the lock");

    // SIGTERM: `/ready` turns 503 at once, then no new connections.
    pod.node.drain();
    let r = http()
        .get(format!("{}/ready", pod.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 503);
    let ready: serde_json::Value = r.json().await.unwrap();
    assert_eq!(ready["status"], "draining", "{ready}");
    let ready_before = pod.base.clone();
    pod.terminate();
    let refused = wait_until(Duration::from_secs(5), || async {
        http()
            .get(format!("{ready_before}/ready"))
            .send()
            .await
            .is_err()
    })
    .await;
    assert!(
        refused.is_some(),
        "a stopping node still accepts connections"
    );
    assert!(
        !pod.server.is_finished(),
        "the server stopped with a call in flight"
    );

    // The call completes once the database lets it.
    tokio::time::sleep(Duration::from_millis(200)).await;
    sqlx::query("ROLLBACK").execute(&mut lock).await.unwrap();
    let (v, err) = tokio::time::timeout(Duration::from_secs(10), call)
        .await
        .expect("the in-flight call never finished")
        .unwrap();
    assert!(!err, "{v}");
    assert_eq!(v["count"], 0, "{v}");
    tokio::time::timeout(Duration::from_secs(10), pod.server)
        .await
        .expect("the server never returned")
        .unwrap()
        .unwrap();
    assert_eq!(pod.node.metrics().mcp_in_flight(), 0);
    let _ = pod.node.shutdown(Duration::from_secs(5)).await;
    drop(lock);
    env.cleanup().await;
}

/// The `mcp` role's `statement_timeout` cancels a statement that waits too
/// long and the call fails with a retryable error instead of holding a
/// connection.
#[tokio::test(flavor = "multi_thread")]
async fn an_mcp_node_cancels_slow_statements() {
    let env = Env::new().await;
    env.collection("post", json!([{"name": "title", "type": "string"}]))
        .await;
    let cap = admin_role(&env).await;
    let (_, bot) = agent(&env, json!({"name": "bot", "cap_role_id": cap})).await;
    let mut settings = contentera_db::PoolSettings::new(3);
    settings.statement_timeout = Duration::from_millis(300);
    let pool = contentera_db::connect_with(&env.db.url(), settings)
        .await
        .unwrap();
    let mut opts = test_options();
    opts.role = contentera_server::ServiceRole::Mcp;
    let node = contentera_server::Node::start_with_pool(
        pool,
        "mcp-slow".into(),
        SyncConfig::default(),
        opts,
    )
    .await
    .unwrap();
    let client = Client::bearer(&node, bot);

    let mut lock = sqlx::PgConnection::connect(&env.db.url()).await.unwrap();
    sqlx::query("BEGIN").execute(&mut lock).await.unwrap();
    sqlx::query("LOCK TABLE c_post IN ACCESS EXCLUSIVE MODE")
        .execute(&mut lock)
        .await
        .unwrap();
    let started = std::time::Instant::now();
    let r = client
        .request(
            axum::http::Method::POST,
            "/mcp",
            &[
                ("content-type", "application/json"),
                ("accept", "application/json, text/event-stream"),
                ("mcp-protocol-version", "2025-11-25"),
                ("host", "localhost:8080"),
            ],
            axum::body::Body::from(
                json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": {"name": "count_items", "arguments": {"collection": "post"}}})
                .to_string(),
            ),
        )
        .await;
    assert!(started.elapsed() < Duration::from_secs(5));
    let body = r.json();
    let res = &body["result"];
    assert_eq!(res["isError"], true, "{body}");
    assert_eq!(
        res["structuredContent"]["error"]["code"], "statement_timeout",
        "{body}"
    );
    sqlx::query("ROLLBACK").execute(&mut lock).await.unwrap();
    drop(lock);
    let _ = node.shutdown(Duration::from_secs(5)).await;
    env.cleanup().await;
}
