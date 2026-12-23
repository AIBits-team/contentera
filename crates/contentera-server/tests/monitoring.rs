//! Built-in monitoring (ADR-033): what a node stores about itself, and the
//! `/monitoring` routes over it. The nodes here sample every 100 ms.

mod common;

use std::time::Duration;

use axum::{
    body::Body,
    http::{Method, StatusCode},
};
use common::{Client, TestDb, test_options};
use contentera_connect::schema::sync::SyncConfig;
use contentera_server::{Node, ServerOptions, ServiceRole, monitor::logs::LogBuffer};
use serde_json::{Value, json};
use tracing_subscriber::prelude::*;

fn options() -> ServerOptions {
    let mut o = test_options();
    o.monitoring.interval = Duration::from_millis(100);
    o
}

async fn start(db: &TestDb, id: &str, opts: ServerOptions) -> Node {
    db.node_opts(id, SyncConfig::default(), opts).await
}

/// Ask until `ok` likes the answer.
async fn until(c: &Client, path: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let mut last = Value::Null;
    for _ in 0..100 {
        let (status, body) = c.get(path).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        if ok(&body) {
            return body;
        }
        last = body;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{path} never answered as expected: {last:#}");
}

fn metric<'a>(body: &'a Value, id: &str) -> &'a Value {
    body["data"]["metrics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap()
}

#[tokio::test]
async fn requests_become_metrics_and_health() {
    let db = TestDb::create().await;
    let node = start(&db, "one", options()).await;
    let admin = Client::admin(&node).await;
    for _ in 0..12 {
        assert_eq!(admin.get("/schema").await.0, StatusCode::OK);
        assert_eq!(admin.get("/items/nope").await.0, StatusCode::NOT_FOUND);
    }
    // Publishing is not set up here: a 503, but not a failure.
    let (status, body) = admin.get("/omni/status").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "omni_disabled");
    let (status, _) = admin
        .post("/graphql", json!({"query": "{ __typename }"}))
        .await;
    assert_eq!(status, StatusCode::OK);

    let body = until(&admin, "/monitoring/metrics?range=1h&area=speed", |b| {
        metric(b, "requests")["lines"]
            .as_array()
            .is_some_and(|l| l.len() == 3)
    })
    .await;
    let requests = metric(&body, "requests");
    assert_eq!(requests["points"].as_array().unwrap().len(), 30);
    assert_eq!(requests["before"], Value::Null);
    let lines: Vec<_> = requests["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["key"].as_str().unwrap())
        .collect();
    assert_eq!(lines, ["rest", "graphql", "omni"]);
    assert!(metric(&body, "latency_p95")["now"].as_f64().unwrap() > 0.0);
    assert_eq!(metric(&body, "error_rate")["now"], 0.0);
    assert!(metric(&body, "refused")["now"].as_f64().unwrap() > 0.0);

    // The cluster pass measured the database, and one node is well.
    let body = until(&admin, "/monitoring/health?range=1h", |b| {
        b["data"]["database"]["size_bytes"].is_number()
    })
    .await;
    let health = &body["data"];
    assert_eq!(health["status"], "ok", "{health:#}");
    assert_eq!(health["services"][0]["role"], "all");
    assert_eq!(health["services"][0]["nodes"][0]["node_id"], "one");
    assert_eq!(health["dependencies"]["valkey"], "off");
    assert_eq!(health["metrics"].as_array().unwrap().len(), 4);

    // The same numbers for Prometheus.
    let reply = admin
        .request(Method::GET, "/metrics", &[], Body::empty())
        .await;
    let text = String::from_utf8(reply.body).unwrap();
    assert!(
        text.contains(
            r#"contentera_http_requests_total{node="one",interface="graphql",outcome="ok"} 1"#
        ),
        "{text}"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn a_node_that_vanishes_is_reported_and_one_that_stops_is_not() {
    let db = TestDb::create().await;
    let node = start(&db, "one", options()).await;
    let admin = Client::admin(&node).await;
    let mut worker = options();
    worker.role = ServiceRole::Worker;
    let stopped = start(&db, "stopped", worker.clone()).await;
    until(&admin, "/monitoring/health", |b| {
        b["data"]["services"].as_array().unwrap().len() == 2
    })
    .await;
    stopped.shutdown(Duration::from_secs(5)).await;
    let body = until(&admin, "/monitoring/health", |b| {
        b["data"]["services"].as_array().unwrap().len() == 1
    })
    .await;
    assert_eq!(body["data"]["status"], "ok");

    // A node whose last sample is old, without a farewell.
    sqlx::query(
        "INSERT INTO ochna_monitor_samples (at, node_id, role, secs) \
         VALUES (now() - interval '5 minutes', 'gone', 'worker', 60)",
    )
    .execute(node.service.pool())
    .await
    .unwrap();
    let (_, body) = admin.get("/monitoring/health").await;
    assert_eq!(body["data"]["status"], "down");
    assert_eq!(
        body["data"]["issues"],
        json!([{"severity": "down", "code": "service_down", "subject": "worker"}])
    );
    db.cleanup().await;
}

#[tokio::test]
async fn a_failing_request_can_be_followed_through_the_log() {
    let db = TestDb::create().await;
    let buffer = LogBuffer::default();
    // For the whole process: a subscriber of one thread misses events whose
    // call site another test reached first.
    tracing_subscriber::registry()
        .with(tracing_subscriber::filter::LevelFilter::INFO)
        .with(buffer.layer())
        .init();
    let mut opts = options();
    opts.monitoring.logs = Some(buffer);
    let node = start(&db, "one", opts).await;
    let admin = Client::admin(&node).await;

    let id = "4bf92f3577b34da6a3ce929d0e0e4736";
    let parent = format!("00-{id}-00f067aa0ba902b7-01");
    let reply = admin
        .request(
            Method::GET,
            "/items/nope?search=private-words",
            &[("traceparent", &parent)],
            Body::empty(),
        )
        .await;
    assert_eq!(reply.headers["x-trace-id"], id);
    let reply = admin
        .request(Method::GET, "/schema", &[], Body::empty())
        .await;
    assert_eq!(reply.headers["x-trace-id"].len(), 32);

    let body = until(&admin, &format!("/monitoring/logs?trace={id}"), |b| {
        !b["data"].as_array().unwrap().is_empty()
    })
    .await;
    let line = &body["data"][0];
    assert_eq!(
        (&line["level"], &line["message"], &line["service"]),
        (&json!("info"), &json!("request refused"), &json!("all"))
    );
    let fields = &line["fields"];
    assert_eq!(fields["route"], "/items/{collection}");
    assert_eq!(fields["status"], 400);
    assert!(!fields["code"].as_str().unwrap().is_empty(), "{fields}");
    assert!(fields["phases"]["work"].is_number(), "{fields}");
    assert!(fields["phases"]["sign_in"].is_number(), "{fields}");
    assert!(!body.to_string().contains("private-words"));
    let bars = body["meta"]["volume"]["bars"].as_array().unwrap();
    assert_eq!(
        bars.iter()
            .map(|b| b["info"].as_i64().unwrap())
            .sum::<i64>(),
        1
    );

    // Search takes the text as it is, and pages follow the last line seen.
    let (_, none) = admin.get("/monitoring/logs?q=re%25est").await;
    assert_eq!(none["data"], json!([]));
    let (_, all) = admin.get("/monitoring/logs?limit=500").await;
    let ids = |b: &Value| -> Vec<i64> {
        b["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["id"].as_i64().unwrap())
            .collect()
    };
    let all = ids(&all);
    assert!(all.len() > 2);
    let (_, first) = admin.get("/monitoring/logs?limit=1").await;
    assert_eq!(first["meta"]["more"], true);
    let last = ids(&first)[0];
    let (_, next) = admin
        .get(&format!("/monitoring/logs?limit=1&before={last}"))
        .await;
    assert!(ids(&next)[0] < last);
    for bad in [
        "level=debug",
        "limit=0",
        "since=yesterday",
        "since=2026-01-02T00:00:00Z&until=2026-01-01T00:00:00Z",
    ] {
        let (status, body) = admin.get(&format!("/monitoring/logs?{bad}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }
    db.cleanup().await;
}

#[tokio::test]
async fn alerts_open_and_close_by_themselves() {
    let db = TestDb::create().await;
    let node = start(&db, "one", options()).await;
    let admin = Client::admin(&node).await;
    let (_, body) = admin.get("/monitoring/alerts").await;
    assert_eq!(
        body["data"]["rules"].as_array().unwrap().len(),
        2,
        "the two to start with"
    );

    let rule =
        json!({"metric": "requests", "op": "above", "threshold": 0.001, "window_minutes": 5});
    let (status, body) = admin.post("/monitoring/alerts", rule.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let path = format!(
        "/monitoring/alerts/{}",
        body["data"]["id"].as_str().unwrap()
    );
    let body = until(&admin, "/monitoring/health", |b| {
        b["data"]["status"] == "warn"
    })
    .await;
    assert_eq!(body["data"]["issues"][0]["code"], "alert");
    assert_eq!(body["data"]["alerts"][0]["metric"], "requests");

    // Out of reach: it ends, and the event stays in the history.
    let (status, body) = admin.patch(&path, json!({"threshold": 1e9})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["firing_since"], Value::Null);
    let (_, body) = admin.get("/monitoring/alerts").await;
    assert!(body["data"]["events"][0]["resolved_at"].is_string());

    let (_, log) = admin.get("/activity?action=alert.*").await;
    let actions: Vec<_> = log["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| &a["action"])
        .collect();
    assert_eq!(actions, ["alert.update", "alert.create"]);

    for (field, bad) in [
        ("metric", json!("nope")),
        ("op", json!("equals")),
        ("threshold", json!(-1)),
        ("window_minutes", json!(7)),
    ] {
        let mut r = rule.clone();
        r[field] = bad;
        let (status, body) = admin.post("/monitoring/alerts", r).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["details"]["field"], field);
    }
    assert_eq!(admin.delete(&path).await.0, StatusCode::NO_CONTENT);
    assert_eq!(admin.delete(&path).await.0, StatusCode::NOT_FOUND);
    db.cleanup().await;
}

#[tokio::test]
async fn only_administrators_may_look() {
    let db = TestDb::create().await;
    let node = start(&db, "one", options()).await;
    let admin = Client::admin(&node).await;
    let (_, role) = admin
        .post("/roles", json!({"name": "Editor", "app_access": true}))
        .await;
    let user = json!({"email": "e@example.com", "password": "a long enough password", "role_id": role["data"]["id"]});
    let (status, body) = admin.post("/users", user).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let editor = Client::login(&node, "e@example.com", "a long enough password").await;
    for path in ["health", "metrics", "logs", "alerts"] {
        let path = format!("/monitoring/{path}");
        assert_eq!(
            Client::new(&node).get(&path).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(editor.get(&path).await.0, StatusCode::FORBIDDEN);
    }
    db.cleanup().await;
}

#[tokio::test]
async fn old_data_is_merged_and_then_deleted() {
    let db = TestDb::create().await;
    let mut off = options();
    off.monitoring.enabled = false;
    let quiet = start(&db, "quiet", off).await;
    let pool = quiet.service.pool().clone();
    // Three samples of one half hour three days ago, one past the retention.
    sqlx::query(
        "INSERT INTO ochna_monitor_samples (at, node_id, role, secs, metrics) \
         SELECT date_bin('30 minutes', now() - interval '3 days', 'epoch') + n * interval '1 minute', \
                'old', 'api', 60, jsonb_build_object('rest_n', 10 * n, 'g_db_used', n) \
         FROM generate_series(1, 3) n \
         UNION ALL SELECT now() - interval '15 days', 'old', 'api', 60, '{}'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ochna_monitor_logs (at, node_id, role, level, target, message) \
         VALUES (now() - interval '8 days', 'old', 'api', 'info', 't', 'm')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let busy = start(&db, "busy", options()).await;
    let mut rows: Vec<(f32, Value, bool)> = Vec::new();
    for _ in 0..50 {
        rows = sqlx::query_as(
            "SELECT secs, metrics, compacted FROM ochna_monitor_samples WHERE node_id = 'old'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        if rows.len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    // Counters add up; a gauge keeps its latest value.
    assert_eq!(rows, [(180.0, json!({"rest_n": 60, "g_db_used": 3}), true)]);
    let logs: i64 = sqlx::query_scalar("SELECT count(*) FROM ochna_monitor_logs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(logs, 0);
    drop(busy);
    db.cleanup().await;
}
