//! The gateway binary in front of real nodes of each service role (ADR-028),
//! served on real ports against PostgreSQL (`TEST_DATABASE_URL`, see
//! `crates/scripts/test-pg.sh`).

mod common;

use std::{
    net::SocketAddr,
    str::FromStr,
    time::{Duration, Instant},
};

use common::*;
use contentera_auth::{AuthConfig, PasswordParams};
use contentera_connect::schema::sync::SyncConfig;
use contentera_server::{Node, ServerOptions, ServiceRole};
use serde_json::{Value, json};
use sqlx::{
    AssertSqlSafe, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

const JWT_SECRET: &str = "gateway-test-jwt-secret-0123456789abcdef0123456789";
const ADMIN_EMAIL: &str = "admin@example.com";
const ADMIN_PASSWORD: &str = "correct horse battery staple";

struct TestDb {
    admin: PgPool,
    options: PgConnectOptions,
    name: String,
}

impl TestDb {
    async fn create() -> TestDb {
        let url = std::env::var("TEST_DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres@127.0.0.1:5433/contentera_test".into());
        let base = PgConnectOptions::from_str(&url).expect("TEST_DATABASE_URL is a postgres URL");
        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(base.clone())
            .await
            .unwrap_or_else(|e| {
                panic!("cannot connect to test PostgreSQL at {url}: {e} (crates/scripts/test-pg.sh start)")
            });
        let name = format!("contentera_gw_{}", uuid::Uuid::new_v4().simple());
        sqlx::query(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
            .execute(&admin)
            .await
            .unwrap();
        TestDb {
            admin,
            options: base.database(&name),
            name,
        }
    }

    async fn cleanup(self) {
        let _ = sqlx::query(AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)",
            self.name
        )))
        .execute(&self.admin)
        .await;
    }
}

/// A node on a real port.
struct Pod {
    name: String,
    node: Node,
    addr: SocketAddr,
    stop: tokio::sync::watch::Sender<bool>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Pod {
    async fn start(db: &TestDb, name: &str, role: ServiceRole, sync: SyncConfig) -> Pod {
        let mut auth = AuthConfig::new(JWT_SECRET);
        auth.password = PasswordParams::insecure_fast_for_tests();
        let mut opts = ServerOptions::new(auth);
        opts.role = role;
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .connect_with(db.options.clone())
            .await
            .unwrap();
        let node = Node::start_with_pool(pool, name.to_string(), sync, opts)
            .await
            .expect("start node");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop, rx) = tokio::sync::watch::channel(false);
        let server = tokio::spawn(contentera_server::serve(listener, node.router.clone(), rx));
        Pod {
            name: name.to_string(),
            node,
            addr,
            stop,
            server,
        }
    }

    /// Stop accepting connections (as a node that went away).
    async fn stop(&self) {
        let _ = self.stop.send(true);
        let t = Instant::now();
        while !self.server.is_finished() && t.elapsed() < Duration::from_secs(10) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

fn config(pools: &[(&str, &[&Pod])], interval_ms: u64) -> String {
    let mut s = String::from("pools:\n");
    for (pool, pods) in pools {
        s.push_str(&format!("  {pool}:\n"));
        for p in *pods {
            s.push_str(&format!(
                "    - {{ name: {}, address: \"{}\" }}\n",
                p.name, p.addr
            ));
        }
    }
    s.push_str(&format!(
        "health: {{ interval_ms: {interval_ms}, timeout_ms: 2000 }}\nexpose_upstream: true\n"
    ));
    s
}

async fn call(
    gw: &GatewayProc,
    method: &str,
    path: &str,
    token: Option<&str>,
    extra: &[(&str, &str)],
    body: Option<Value>,
) -> Reply {
    let auth = token.map(|t| format!("Bearer {t}"));
    let mut headers: Vec<(&str, &str)> = extra.to_vec();
    if let Some(a) = &auth {
        headers.push(("Authorization", a));
    }
    if body.is_some() {
        headers.push(("Content-Type", "application/json"));
    }
    headers.push(("Accept", "application/json, text/event-stream"));
    let bytes = body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
    request(gw.addr, method, path, &headers, &bytes)
        .await
        .unwrap()
}

async fn login(gw: &GatewayProc, any_api: &Pod) -> String {
    any_api
        .node
        .auth
        .bootstrap_admin(ADMIN_EMAIL, ADMIN_PASSWORD)
        .await
        .unwrap();
    let r = call(
        gw,
        "POST",
        "/auth/login",
        None,
        &[],
        Some(json!({"email": ADMIN_EMAIL, "password": ADMIN_PASSWORD})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()["data"]["access_token"]
        .as_str()
        .unwrap()
        .to_string()
}

fn version_of(r: &Reply) -> i64 {
    r.header("x-contentera-schema-version")
        .and_then(|v| v.parse().ok())
        .unwrap_or(-1)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_role_serves_its_routes_through_the_gateway() {
    let db = TestDb::create().await;
    let api = Pod::start(&db, "api-1", ServiceRole::Api, SyncConfig::default()).await;
    let mcp = Pod::start(&db, "mcp-1", ServiceRole::Mcp, SyncConfig::default()).await;
    let agent = Pod::start(&db, "agent-1", ServiceRole::Agent, SyncConfig::default()).await;
    let omni = Pod::start(&db, "omni-1", ServiceRole::Omni, SyncConfig::default()).await;
    let gw = GatewayProc::start(
        "roles",
        &config(
            &[
                ("api", &[&api]),
                ("mcp", &[&mcp]),
                ("agent", &[&agent]),
                ("omni", &[&omni]),
            ],
            200,
        ),
    )
    .await;
    for pool in ["api", "mcp", "agent", "omni"] {
        gw.wait_pool_ready(pool, 1).await;
    }
    let token = login(&gw, &api).await;

    // each of these is a 404 on every other role
    let r = call(&gw, "GET", "/openapi.json", Some(&token), &[], None).await;
    assert_eq!(
        (r.status, r.upstream()),
        (200, "api-1".into()),
        "{}",
        r.text()
    );
    let r = call(
        &gw,
        "POST",
        "/mcp",
        Some(&token),
        &[],
        Some(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "gateway-test", "version": "1"}}}),
        ),
    )
    .await;
    assert_eq!(r.upstream(), "mcp-1");
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(r.text().contains("protocolVersion"), "{}", r.text());
    let r = call(&gw, "GET", "/agents/me", Some(&token), &[], None).await;
    assert_eq!(r.upstream(), "agent-1");
    assert_ne!(r.status, 404, "{}", r.text());
    let r = call(&gw, "GET", "/omni/status", Some(&token), &[], None).await;
    assert_eq!(r.upstream(), "omni-1");
    assert_ne!(r.status, 404, "{}", r.text());
    let r = call(&gw, "GET", "/agents/mine", Some(&token), &[], None).await;
    assert_eq!(
        (r.status, r.upstream()),
        (200, "api-1".into()),
        "{}",
        r.text()
    );

    drop(gw);
    for p in [&api, &mcp, &agent, &omni] {
        p.stop().await;
    }
    drop((api, mcp, agent, omni));
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_draining_node_is_taken_out_of_rotation() {
    let db = TestDb::create().await;
    let a = Pod::start(&db, "api-a", ServiceRole::Api, SyncConfig::default()).await;
    let b = Pod::start(&db, "api-b", ServiceRole::Api, SyncConfig::default()).await;
    let gw = GatewayProc::start("realdrain", &config(&[("api", &[&a, &b])], 100)).await;
    gw.wait_pool_ready("api", 2).await;
    let token = login(&gw, &a).await;
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..4 {
        seen.push(
            call(&gw, "GET", "/openapi.json", Some(&token), &[], None)
                .await
                .upstream(),
        );
    }
    assert!(
        seen.contains(&"api-a".to_string()) && seen.contains(&"api-b".to_string()),
        "{seen:?}"
    );

    // SIGTERM on a node: `/ready` says draining at once
    a.node.drain();
    gw.wait_pool_ready("api", 1).await;
    for _ in 0..10 {
        let r = call(&gw, "GET", "/openapi.json", Some(&token), &[], None).await;
        assert_eq!(
            (r.status, r.upstream()),
            (200, "api-b".into()),
            "{}",
            r.text()
        );
    }
    assert!(
        gw.metrics()
            .await
            .contains("upstream=\"api-a\",state=\"draining\"} 0")
    );

    drop(gw);
    a.stop().await;
    b.stop().await;
    drop((a, b));
    db.cleanup().await;
}

/// A node that is behind (it learns of schema changes only through its lease
/// or a request, here an hour) and a node that is current: the gateway sends
/// requests to the current one, and a request that names the version it
/// needs is served with at least that version even by the stale node once it
/// is the only one left. Also: the current node going away under a write
/// without an `Idempotency-Key` is a failed connection, retried at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn schema_pinning_and_connect_retry_with_real_nodes() {
    let db = TestDb::create().await;
    let hour = Duration::from_secs(3600);
    let stale_sync = SyncConfig {
        debounce: hour,
        poll_interval: hour,
        lease: hour,
    };
    let fresh = Pod::start(&db, "api-fresh", ServiceRole::Api, SyncConfig::default()).await;
    let stale = Pod::start(&db, "api-stale", ServiceRole::Api, stale_sync).await;
    // probed once at start, then only what responses say
    let gw = GatewayProc::start("realpin", &config(&[("api", &[&fresh, &stale])], 3_600_000)).await;
    gw.wait_pool_ready("api", 2).await;
    let token = login(&gw, &fresh).await;

    // the change goes straight to the fresh node: the stale one does not hear of it
    let collection = json!({"name": "pinned", "fields": [{"name": "title", "type": "string"}]});
    let direct = request(
        fresh.addr,
        "POST",
        "/schema/collections",
        &[
            ("Authorization", &format!("Bearer {token}")),
            ("Content-Type", "application/json"),
        ],
        collection.to_string().as_bytes(),
    )
    .await
    .unwrap();
    assert_eq!(direct.status, 201, "{}", direct.text());
    let v = version_of(&direct);
    assert!(v >= 1);
    assert!(
        stale.node.service.handle().version() < v,
        "setup: the stale node is behind"
    );

    // the gateway learns the fresh node's version from its next answer
    let mut served = Vec::new();
    for _ in 0..6 {
        let r = call(&gw, "GET", "/schema", Some(&token), &[], None).await;
        assert_eq!(r.status, 200, "{}", r.text());
        served.push((r.upstream(), version_of(&r)));
    }
    // once it saw v on the fresh node, every request went there
    let first_fresh = served.iter().position(|(n, _)| n == "api-fresh").unwrap();
    assert!(
        served[first_fresh..]
            .iter()
            .all(|(n, ver)| n == "api-fresh" && *ver == v),
        "{served:?}"
    );

    // the fresh node goes away; the gateway still believes it ready
    fresh.stop().await;
    let vs = v.to_string();
    let r = call(
        &gw,
        "GET",
        "/schema",
        Some(&token),
        &[("X-Contentera-Schema-Version", &vs)],
        None,
    )
    .await;
    assert_eq!(
        (r.status, r.upstream()),
        (200, "api-stale".into()),
        "{}",
        r.text()
    );
    assert_eq!(
        r.json()["version"].as_i64(),
        Some(v),
        "served with the version asked for"
    );
    assert_eq!(version_of(&r), v);

    // a write without a key: the refused connection is retried on the next node
    let r = call(
        &gw,
        "POST",
        "/items/pinned",
        Some(&token),
        &[],
        Some(json!({"title": "after"})),
    )
    .await;
    assert_eq!(
        (r.status, r.upstream()),
        (201, "api-stale".into()),
        "{}",
        r.text()
    );

    drop(gw);
    stale.stop().await;
    drop((fresh, stale));
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn change_set_events_stream_through_the_gateway() {
    let db = TestDb::create().await;
    let api = Pod::start(&db, "api-1", ServiceRole::Api, SyncConfig::default()).await;
    let gw = GatewayProc::start("realsse", &config(&[("api", &[&api])], 200)).await;
    gw.wait_pool_ready("api", 1).await;
    let token = login(&gw, &api).await;
    let r = call(
        &gw,
        "POST",
        "/schema/collections",
        Some(&token),
        &[],
        Some(json!({"name": "note", "fields": [{"name": "title", "type": "string"}]})),
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.text());

    let auth = format!("Bearer {token}");
    let mut s = Stream::open(gw.addr, "/change-sets/events", &[("Authorization", &auth)]).await;
    assert_eq!(s.status, 200, "{}", s.head);
    s.read_until("data: ready", Duration::from_secs(5)).await;
    assert!(
        gw.metrics()
            .await
            .contains("contentera_gateway_upstream_in_flight{pool=\"api\",upstream=\"api-1\"} 1"),
        "the open stream is in flight"
    );

    let r = call(
        &gw,
        "POST",
        "/change-sets",
        Some(&token),
        &[],
        Some(json!({"title": "t", "reason": "gateway test", "ops": [
            {"kind": "item_create", "collection": "note", "data": {"title": "x"}}
        ]})),
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.text());
    s.read_until("data: changed", Duration::from_secs(10)).await;

    drop(s);
    drop(gw);
    api.stop().await;
    drop(api);
    db.cleanup().await;
}
