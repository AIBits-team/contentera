//! Two in-process nodes on one database: schema propagation latency, DDL
//! serialisation and the polling fallback.

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::*;
use contentera_connect::schema::sync::SyncConfig;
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

/// A throw-away `valkey-server` on a free port, killed when dropped.
/// `CONTENTERA_TEST_VALKEY_SERVER` overrides the binary (default: the one on
/// the `PATH`).
struct ValkeyServer {
    child: std::process::Child,
    port: u16,
}

impl ValkeyServer {
    async fn start() -> ValkeyServer {
        let bin = std::env::var("CONTENTERA_TEST_VALKEY_SERVER")
            .unwrap_or_else(|_| "valkey-server".into());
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
                panic!("cannot start {bin}: {e} (set CONTENTERA_TEST_VALKEY_SERVER)")
            });
        let server = ValkeyServer { child, port };
        let up = wait_until(Duration::from_secs(10), || async {
            tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .is_ok()
        })
        .await;
        assert!(up.is_some(), "valkey-server never listened on {port}");
        server
    }

    fn settings(&self) -> contentera_server::valkey::ValkeySettings {
        let mut s = contentera_server::valkey::ValkeySettings::new(format!(
            "valkey://127.0.0.1:{}",
            self.port
        ));
        // one installation per test run: other tests may share the server
        s.key_prefix = format!("t{}:", uuid::Uuid::new_v4().simple());
        s
    }
}

impl Drop for ValkeyServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A node served on a real port, as a separate pod would be.
struct Pod {
    node: contentera_server::Node,
    base: String,
    stop: tokio::sync::watch::Sender<bool>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Pod {
    /// An `mcp` node counting budgets in `valkey`.
    async fn mcp(db: &TestDb, id: &str, valkey: contentera_server::valkey::ValkeySettings) -> Pod {
        let mut opts = test_options();
        opts.role = contentera_server::ServiceRole::Mcp;
        opts.valkey = Some(valkey);
        let pod = Pod::start(db, id, opts).await;
        assert_eq!(pod.node.role(), contentera_server::ServiceRole::Mcp);
        pod
    }

    async fn start(db: &TestDb, id: &str, opts: contentera_server::ServerOptions) -> Pod {
        let node = db.node_opts(id, SyncConfig::default(), opts).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (stop, rx) = tokio::sync::watch::channel(false);
        let server = tokio::spawn(contentera_server::serve(listener, node.router.clone(), rx));
        Pod {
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
    let server = ValkeyServer::start().await;
    let valkey = server.settings();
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

    let a = Pod::mcp(&env.db, "mcp-a", valkey.clone()).await;
    let b = Pod::mcp(&env.db, "mcp-b", valkey.clone()).await;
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
    let server = ValkeyServer::start().await;
    let env = Env::new().await;
    env.collection("post", json!([{"name": "title", "type": "string"}]))
        .await;
    let cap = admin_role(&env).await;
    let (_, bot) = agent(&env, json!({"name": "bot", "cap_role_id": cap})).await;
    let pod = Pod::mcp(&env.db, "mcp-a", server.settings()).await;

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

// ------------------------------------------------------- split roles (D3)

/// Options of a node of `role` with a fast scheduler and leader hand-over.
fn role_options(role: contentera_server::ServiceRole) -> contentera_server::ServerOptions {
    let mut o = test_options();
    o.role = role;
    o.scheduler.interval = Some(Duration::from_millis(100));
    o.scheduler.leader_retry = Duration::from_millis(200);
    o
}

/// The status of `GET`/`POST` `path` on `node` as `token`.
async fn status_on(node: &contentera_server::Node, token: &str, post: bool, path: &str) -> u16 {
    let c = Client::bearer(node, token);
    let (s, _) = if post {
        c.post(path, json!({})).await
    } else {
        c.get(path).await
    };
    s.as_u16()
}

/// An `api` node, a `worker`, two `scheduler` nodes and an `agent` node on
/// one database: each serves only its part, exactly one scheduler publishes
/// on schedule, and when it stops the other takes over.
#[tokio::test(flavor = "multi_thread")]
async fn split_roles_serve_their_part_and_one_scheduler_acts() {
    use contentera_server::ServiceRole as R;
    let env = Env::with_options(role_options(R::Api)).await;
    assert_eq!(env.node.role(), R::Api);
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "post", "workflow": "draft_publish",
                   "fields": [{"name": "title", "type": "string"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let (_, login) = Client::new(&env.node)
        .post(
            "/auth/login",
            json!({"email": ADMIN_EMAIL, "password": ADMIN_PASSWORD}),
        )
        .await;
    let token = login["data"]["access_token"].as_str().unwrap().to_string();
    let cap = admin_role(&env).await;
    let (_, bot) = agent(&env, json!({"name": "bot", "cap_role_id": cap})).await;

    let start = |id: &'static str, role| {
        let db = &env.db;
        async move {
            db.node_opts(id, SyncConfig::default(), role_options(role))
                .await
        }
    };
    let worker = start("worker", R::Worker).await;
    let sched_a = start("sched-a", R::Scheduler).await;
    let sched_b = start("sched-b", R::Scheduler).await;
    let agent_node = start("agent", R::Agent).await;
    let omni_node = start("omni", R::Omni).await;

    // Each role serves its own routes and answers 404 for the others.
    let api = &env.node;
    for (node, path, post, served) in [
        (api, "/items/post", false, true),
        (api, "/graphql", true, true),
        (api, "/schema", false, true),
        (api, "/mcp", true, false),
        (api, "/omni/status", false, false),
        (&worker, "/items/post", false, false),
        (&worker, "/mcp", true, false),
        (&worker, "/auth/login", true, false),
        (&sched_a, "/items/post", false, false),
        (&sched_a, "/graphql", true, false),
        (&agent_node, "/items/post", false, false),
        (&agent_node, "/schema", false, false),
        (&agent_node, "/agents", false, false),
        (&omni_node, "/omni/status", false, true),
        (&omni_node, "/items/post", false, false),
    ] {
        let s = status_on(node, &token, post, path).await;
        assert_eq!(s != 404, served, "{} {path}: {s}", node.role().as_str());
    }
    // The agent runtime: /mcp and the agent's own routes.
    assert_eq!(status_on(&agent_node, &bot, false, "/agents/me").await, 200);
    let ready = Client::new(&sched_a).get("/ready").await;
    assert_eq!(ready.0, StatusCode::OK, "{}", ready.1);
    assert_eq!(ready.1["role"], "scheduler");

    // Exactly one scheduler leads.
    let leader = wait_until(Duration::from_secs(5), || async {
        sched_a.metrics().scheduler_leader() || sched_b.metrics().scheduler_leader()
    })
    .await;
    assert!(leader.is_some(), "no scheduler became the leader");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (lead, standby) = if sched_a.metrics().scheduler_leader() {
        (sched_a, sched_b)
    } else {
        (sched_b, sched_a)
    };
    assert!(!standby.metrics().scheduler_leader());
    for node in [api, &worker, &agent_node, &omni_node] {
        assert!(!node.metrics().scheduler_leader());
        assert_eq!(
            node.metrics().scheduler_passes(),
            0,
            "{}",
            node.role().as_str()
        );
    }
    let (_, r) = Client::new(&standby).get("/ready").await;
    assert_eq!(r["scheduler"], "standby", "{r}");
    let (_, r) = Client::new(&lead).get("/ready").await;
    assert_eq!(r["scheduler"], "leader", "{r}");

    // A scheduled item is published by the leader alone.
    let publish_soon = |c: &Client, title: &'static str| {
        let c = c.with_token(token.clone());
        async move {
            let (s, b) = c.post("/items/post", json!({"title": title})).await;
            assert_eq!(s, StatusCode::CREATED, "{b}");
            let id = b["data"]["id"].as_str().unwrap().to_string();
            let at = chrono::Utc::now() + chrono::Duration::milliseconds(300);
            let (s, b) = c
                .put(
                    &format!("/items/post/{id}/schedule"),
                    json!({"publish_at": at.to_rfc3339()}),
                )
                .await;
            assert_eq!(s, StatusCode::OK, "{b}");
            id
        }
    };
    let published = |id: String| {
        let c = env.admin.clone();
        async move {
            wait_until(Duration::from_secs(10), || {
                let (c, id) = (&c, &id);
                async move {
                    let (_, b) = c.get(&format!("/items/post/{id}")).await;
                    b["data"]["status"] == "published"
                }
            })
            .await
            .is_some()
        }
    };
    let id = publish_soon(&env.admin, "first").await;
    assert!(published(id).await, "the leader never published");
    assert!(lead.metrics().scheduler_passes() > 0);
    assert_eq!(standby.metrics().scheduler_passes(), 0);

    // The leader stops; the standby takes over within the retry.
    let report = lead.shutdown(Duration::from_secs(5)).await;
    assert!(report.tasks_stopped);
    let took_over = wait_until(Duration::from_secs(5), || async {
        standby.metrics().scheduler_leader()
    })
    .await;
    assert!(took_over.is_some(), "the standby never took over");
    let id = publish_soon(&env.admin, "second").await;
    assert!(published(id).await, "the new leader never published");
    assert!(standby.metrics().scheduler_passes() > 0);

    for node in [worker, standby, agent_node, omni_node] {
        let _ = node.shutdown(Duration::from_secs(5)).await;
    }
    env.cleanup().await;
}

// ------------------------------------------------------- change events (D3)

/// A throw-away `nats-server -js` on a free port, killed when dropped. The
/// binary is `CONTENTERA_TEST_NATS_SERVER`, else `nats-server` on the `PATH`.
struct Nats {
    child: std::process::Child,
    port: u16,
    dir: std::path::PathBuf,
}

impl Nats {
    fn binary() -> String {
        if let Ok(bin) = std::env::var("CONTENTERA_TEST_NATS_SERVER") {
            return bin;
        }
        std::env::var_os("PATH")
            .and_then(|path| {
                std::env::split_paths(&path)
                    .map(|d| d.join("nats-server"))
                    .find(|p| p.is_file())
            })
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| {
                panic!(
                    "no nats-server: set CONTENTERA_TEST_NATS_SERVER to a nats-server binary \
                     (https://github.com/nats-io/nats-server/releases)"
                )
            })
    }

    async fn start() -> Nats {
        let bin = Nats::binary();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let dir = std::env::temp_dir().join(format!("contentera-nats-{}", uuid::Uuid::new_v4()));
        let child = std::process::Command::new(&bin)
            .args(["-js", "-a", "127.0.0.1", "-p", &port.to_string(), "-sd"])
            .arg(&dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap_or_else(|e| {
                panic!("cannot start {bin}: {e} (set CONTENTERA_TEST_NATS_SERVER)")
            });
        let nats = Nats { child, port, dir };
        let up = wait_until(Duration::from_secs(10), || async {
            tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .is_ok()
        })
        .await;
        assert!(up.is_some(), "nats-server never listened on {port}");
        nats
    }

    fn url(&self) -> String {
        format!("nats://127.0.0.1:{}", self.port)
    }

    fn settings(&self) -> contentera_server::events::NatsSettings {
        let mut s = contentera_server::events::NatsSettings::new(self.url());
        s.relay_interval = Duration::from_millis(50);
        s
    }
}

impl Drop for Nats {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The next change event: (subject without the prefix, payload).
async fn next_event(
    msgs: &mut async_nats::jetstream::consumer::pull::Stream,
    within: Duration,
) -> Option<(String, serde_json::Value)> {
    use futures_util::StreamExt;
    let m = tokio::time::timeout(within, msgs.next())
        .await
        .ok()??
        .unwrap();
    m.ack().await.unwrap();
    let subject = m
        .subject
        .as_str()
        .strip_prefix("contentera.events.")
        .unwrap()
        .to_string();
    Some((subject, serde_json::from_slice(&m.payload).unwrap()))
}

async fn outbox_rows(db: &TestDb) -> i64 {
    let pool = db.pool(1).await;
    let n = sqlx::query_scalar("SELECT count(*) FROM ochna_event_outbox")
        .fetch_one(&pool)
        .await
        .unwrap();
    pool.close().await;
    n
}

/// Writes through an `api` node reach NATS JetStream through the outbox,
/// relayed by a `worker`: in commit order per item, never for a rolled-back
/// write, kept in the outbox while no relay runs, and stored once when a row
/// is published twice.
#[tokio::test(flavor = "multi_thread")]
async fn change_events_reach_nats_in_order_and_survive_a_relay_outage() {
    use contentera_server::ServiceRole as R;
    let nats = Nats::start().await;
    let settings = nats.settings();
    let with_nats = |role| {
        let mut o = role_options(role);
        o.nats = Some(settings.clone());
        o
    };
    let env = Env::with_options(with_nats(R::Api)).await;
    let worker = env
        .db
        .node_opts("worker", SyncConfig::default(), with_nats(R::Worker))
        .await;
    let relaying = wait_until(Duration::from_secs(5), || async {
        worker.metrics().relay_leader()
    })
    .await;
    assert!(relaying.is_some(), "the worker never took the relay");
    assert!(!env.node.metrics().relay_leader(), "an api node relays");

    let js = async_nats::jetstream::new(async_nats::connect(nats.url()).await.unwrap());
    let stream = wait_until(Duration::from_secs(10), || async {
        js.get_stream(contentera_server::events::DEFAULT_STREAM)
            .await
            .is_ok()
    })
    .await;
    assert!(stream.is_some(), "the relay never created the stream");
    let consumer: async_nats::jetstream::consumer::PullConsumer = js
        .get_stream(contentera_server::events::DEFAULT_STREAM)
        .await
        .unwrap()
        .create_consumer(async_nats::jetstream::consumer::pull::Config::default())
        .await
        .unwrap();
    let mut msgs = consumer.messages().await.unwrap();
    let wait = Duration::from_secs(10);

    // A schema change, then one item's whole life, in order.
    env.collection("article", json!([{"name": "title", "type": "string"}]))
        .await;
    let (subject, ev) = next_event(&mut msgs, wait).await.expect("schema event");
    assert_eq!(subject, "schema.article", "{ev}");
    assert_eq!(ev["action"], "schema.apply");
    assert_eq!(ev["collection"], "article");
    // the api node heard it too and compared its schema
    let heard = wait_until(Duration::from_secs(5), || async {
        env.node.events().unwrap().schema_hints() > 0
    })
    .await;
    assert!(heard.is_some(), "the api node never heard the schema event");

    let (s, b) = env
        .admin
        .post("/items/article", json!({"title": "a"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let id = b["data"]["id"].as_str().unwrap().to_string();
    for t in ["b", "c"] {
        let (s, b) = env
            .admin
            .patch(&format!("/items/article/{id}"), json!({"title": t}))
            .await;
        assert_eq!(s, StatusCode::OK, "{b}");
    }
    let (s, _) = env.admin.delete(&format!("/items/article/{id}")).await;
    assert!(s.is_success());
    for (version, action) in [(1, "create"), (2, "update"), (3, "update"), (4, "delete")] {
        let (subject, ev) = next_event(&mut msgs, wait).await.expect("item event");
        assert_eq!(subject, format!("item.article.{action}"), "{ev}");
        assert_eq!(ev["key"], id.as_str(), "{ev}");
        assert_eq!(ev["version"], version, "{ev}");
        assert_eq!(ev["actor"]["kind"], "user", "{ev}");
    }

    // A rolled-back write leaves no event.
    let pool = env.db.pool(1).await;
    let mut tx = pool.begin().await.unwrap();
    let activity: i64 = sqlx::query_scalar(
        "INSERT INTO ochna_activity (actor_kind, actor_id, action, collection, item_key) \
         VALUES ('system', gen_random_uuid(), 'item.create', 'article', 'ghost') RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ochna_revisions (activity_id, collection, item_key, version, data) \
         VALUES ($1, 'article', 'ghost', 1, '{}')",
    )
    .bind(activity)
    .execute(&mut *tx)
    .await
    .unwrap();
    let inside: i64 = sqlx::query_scalar("SELECT count(*) FROM ochna_event_outbox")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(inside, 1, "the write's own transaction sees its event");
    tx.rollback().await.unwrap();

    // No relay: the event waits in the outbox, then the next relay sends it.
    let report = worker.shutdown(Duration::from_secs(5)).await;
    assert!(report.tasks_stopped);
    let (s, b) = env
        .admin
        .post("/items/article", json!({"title": "later"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let later = b["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(outbox_rows(&env.db).await, 1);
    assert!(
        next_event(&mut msgs, Duration::from_millis(500))
            .await
            .is_none()
    );
    let worker = env
        .db
        .node_opts("worker-2", SyncConfig::default(), with_nats(R::Worker))
        .await;
    let (subject, ev) = next_event(&mut msgs, wait)
        .await
        .expect("event after the outage");
    assert_eq!(subject, "item.article.create");
    assert_eq!(
        ev["key"],
        later.as_str(),
        "the rolled-back write was published: {ev}"
    );
    let drained = wait_until(Duration::from_secs(5), || async {
        outbox_rows(&env.db).await == 0
    })
    .await;
    assert!(drained.is_some());

    // A row published twice (a relay that died before deleting it) is
    // stored once.
    sqlx::query(
        "INSERT INTO ochna_event_outbox (subject, payload) \
         SELECT 'item.article.create', $1::jsonb",
    )
    .bind(&ev)
    .execute(&pool)
    .await
    .unwrap();
    let (s, b) = env
        .admin
        .post("/items/article", json!({"title": "last"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let last = b["data"]["id"].as_str().unwrap().to_string();
    let (_, ev) = next_event(&mut msgs, wait).await.expect("the last event");
    assert_eq!(ev["key"], last.as_str(), "a duplicate was delivered: {ev}");
    pool.close().await;

    let _ = worker.shutdown(Duration::from_secs(5)).await;
    env.cleanup().await;
}

// ------------------------------------------------- Valkey auth state (D3)

/// Two `api` nodes, with or without Valkey, throttled after 3 failures.
async fn two_api_nodes(
    valkey: Option<contentera_server::valkey::ValkeySettings>,
) -> (Env, contentera_server::Node) {
    let mut opts = role_options(contentera_server::ServiceRole::Api);
    opts.auth.throttle.free_failures = 3;
    opts.auth.throttle.base_delay = Duration::from_secs(60);
    opts.valkey = valkey;
    let env = Env::with_options(opts.clone()).await;
    let b = env.db.node_opts("api-b", SyncConfig::default(), opts).await;
    (env, b)
}

async fn login_status(
    node: &contentera_server::Node,
    password: &str,
) -> (StatusCode, serde_json::Value) {
    Client::new(node)
        .post(
            "/auth/login",
            json!({"email": ADMIN_EMAIL, "password": password}),
        )
        .await
}

/// The failed-login throttle counts on every node together with Valkey (and
/// per node without it); a logout on one node ends the session's access
/// token on the other; a permission change announced by one node reloads
/// the other's policy even when `NOTIFY` stays silent.
#[tokio::test(flavor = "multi_thread")]
async fn login_throttle_sessions_and_permissions_hold_across_two_api_nodes() {
    // Without Valkey: two failures on each node lock nobody.
    let (env, b) = two_api_nodes(None).await;
    for node in [&env.node, &b, &env.node, &b] {
        assert_eq!(
            login_status(node, "wrong password").await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        login_status(&env.node, ADMIN_PASSWORD).await.0,
        StatusCode::OK
    );
    let _ = b.shutdown(Duration::from_secs(5)).await;
    env.cleanup().await;

    let server = ValkeyServer::start().await;
    let (env, b) = two_api_nodes(Some(server.settings())).await;
    let a = &env.node;
    let connected = wait_until(Duration::from_secs(5), || async {
        b.budgets()
            .valkey_connection()
            .is_some_and(|v| v.is_connected())
            && a.budgets()
                .valkey_connection()
                .is_some_and(|v| v.is_connected())
    })
    .await;
    assert!(connected.is_some(), "never connected to valkey");

    // A session started on A ends on both nodes when it logs out on B.
    let (s, login) = login_status(a, ADMIN_PASSWORD).await;
    assert_eq!(s, StatusCode::OK, "{login}");
    let access = login["data"]["access_token"].as_str().unwrap().to_string();
    let refresh = login["data"]["refresh_token"].as_str().unwrap().to_string();
    for node in [a, &b] {
        assert_eq!(
            Client::bearer(node, &access).get("/users/me").await.0,
            StatusCode::OK
        );
    }
    let (s, _) = Client::new(&b)
        .post("/auth/logout", json!({"refresh_token": refresh}))
        .await;
    assert!(s.is_success(), "{s}");
    for node in [a, &b] {
        assert_eq!(
            Client::bearer(node, &access).get("/users/me").await.0,
            StatusCode::UNAUTHORIZED,
            "a logged-out session's token still works on {}",
            node.service.node_id()
        );
    }
    // Another session of the same user is untouched.
    let (_, other) = login_status(&b, ADMIN_PASSWORD).await;
    let other = other["data"]["access_token"].as_str().unwrap().to_string();
    assert_eq!(
        Client::bearer(a, &other).get("/users/me").await.0,
        StatusCode::OK
    );

    // A permission change bypassing NOTIFY, announced by A, reaches B.
    let (s, b2) = Client::bearer(a, &other)
        .post(
            "/schema/collections",
            json!({"name": "note", "fields": [{"name": "t", "type": "string"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b2}");
    let anon_b = Client::new(&b);
    assert_ne!(anon_b.get("/items/note").await.0, StatusCode::OK);
    let pool = env.db.pool(1).await;
    let connector = contentera_connect::PostgresConnector::new(pool.clone());
    let mut session = connector.session().await.unwrap();
    sqlx::query("ALTER TABLE ochna_permissions DISABLE TRIGGER ochna_permissions_notify")
        .execute(session.conn())
        .await
        .unwrap();
    contentera_auth::replace_permissions_in(
        &mut session,
        None,
        vec![contentera_auth::PermissionInput::new(
            "note",
            contentera_auth::Action::Read,
        )],
    )
    .await
    .unwrap();
    sqlx::query("ALTER TABLE ochna_permissions ENABLE TRIGGER ochna_permissions_notify")
        .execute(session.conn())
        .await
        .unwrap();
    session.commit().await.unwrap();
    pool.close().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_ne!(
        anon_b.get("/items/note").await.0,
        StatusCode::OK,
        "NOTIFY was not silent"
    );
    a.auth.reload_policy().await.unwrap();
    let seen = wait_until(Duration::from_secs(3), || async {
        anon_b.get("/items/note").await.0 == StatusCode::OK
    })
    .await;
    assert!(seen.is_some(), "node B never reloaded its policy");

    // Two failures on each node: the shared throttle locks the account on
    // both, correct password or not.
    for node in [a, &b, a, &b] {
        let (s, body) = login_status(node, "wrong password").await;
        assert!(
            s == StatusCode::UNAUTHORIZED || s == StatusCode::TOO_MANY_REQUESTS,
            "{s} {body}"
        );
    }
    for node in [a, &b] {
        let (s, body) = login_status(node, ADMIN_PASSWORD).await;
        assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{body}");
        assert_eq!(body["error"]["code"], "too_many_attempts", "{body}");
    }

    let _ = b.shutdown(Duration::from_secs(5)).await;
    env.cleanup().await;
}

/// The throttle per address counts in Valkey for every node, and apart from
/// the one per email: what a caller sends as the email cannot reach it.
#[tokio::test(flavor = "multi_thread")]
async fn the_throttle_per_address_is_shared_and_counts_on_its_own() {
    use contentera_auth::{LoginLimiter, ThrottleConfig};
    use contentera_server::{cluster::ValkeyLoginThrottle, valkey::Valkey};

    let server = ValkeyServer::start().await;
    let settings = server.settings();
    let node = || {
        let valkey = std::sync::Arc::new(Valkey::connect(&settings).unwrap());
        let cfg = |free_failures| ThrottleConfig {
            free_failures,
            ..Default::default()
        };
        (
            ValkeyLoginThrottle::new(valkey.clone(), cfg(2)),
            ValkeyLoginThrottle::new(valkey, cfg(4)).scoped("login-ip"),
        )
    };
    let ((email_a, ip_a), (_, ip_b)) = (node(), node());
    let ip = Some("203.0.113.9");
    for _ in 0..3 {
        email_a.record_failure("", ip).await;
    }
    assert!(email_a.check("", ip).await.is_err());
    assert!(ip_a.check("", ip).await.is_ok());
    for l in [&ip_a, &ip_b, &ip_a, &ip_b, &ip_a] {
        l.record_failure("", ip).await;
    }
    for l in [&ip_a, &ip_b] {
        assert!(l.check("", ip).await.is_err());
        assert!(l.check("", Some("198.51.100.1")).await.is_ok());
    }
}
