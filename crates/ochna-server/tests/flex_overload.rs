//! A flex pool that is saturated is overloaded, not down: requests that wait
//! too long for a connection fail with a retryable 503, but the flex store
//! stays available, so the requests that do get a connection (and the next
//! ones) are not refused at once. (Found by the benchmark: 64 concurrent
//! bulk writes on a pool of 10 made every flex request fail with
//! `flex_unavailable` for as long as the overload lasted.) A flex database
//! that really is unreachable is still detected: `tests/resilience.rs`.

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::*;
use ochna_flex::FlexConfig;
use ochna_schema::sync::SyncConfig;
use serde_json::{Value, json};

#[tokio::test(flavor = "multi_thread")]
async fn a_saturated_flex_pool_does_not_make_flex_unavailable() {
    let db = TestDb::create().await;
    let flex_db = TestDb::create().await;
    let mut opts = test_options();
    let mut cfg = FlexConfig::new(flex_db.url());
    cfg.max_connections = 3; // the registry listener holds one
    cfg.acquire_timeout = Duration::from_millis(80);
    opts.flex = Some(cfg);
    let node = db.node_opts("n1", SyncConfig::default(), opts).await;
    let admin = Client::admin(&node).await;
    let (s, b) = admin
        .post(
            "/schema/collections",
            json!({"name": "fx", "mode": "flex", "fields": [{"name": "title", "type": "string"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");

    // a warm connection, so that the burst below is not about connecting
    let (s, b) = admin.post("/items/fx", json!({"title": "warm"})).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");

    // sixteen writers of 1000 items each share the two free connections: the ones
    // that wait longer than the acquire timeout are turned away
    let items: Vec<Value> = (0..1000)
        .map(|i| json!({"title": format!("t{i}")}))
        .collect();
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..12 {
        let (c, body) = (admin.clone(), Value::Array(items.clone()));
        set.spawn(async move { c.post("/items/fx", body).await });
    }
    let mut results = Vec::new();
    while let Some(r) = set.join_next().await {
        results.push(r.unwrap());
    }
    let created = results
        .iter()
        .filter(|(s, _)| *s == StatusCode::CREATED)
        .count();
    let turned_away: Vec<_> = results
        .iter()
        .filter(|(s, _)| *s != StatusCode::CREATED)
        .collect();
    assert!(
        !turned_away.is_empty(),
        "the pool never ran dry, the test proves nothing"
    );
    assert!(created > 0, "somebody must get the connection: {results:?}");
    for (s, b) in &turned_away {
        assert_eq!(*s, StatusCode::SERVICE_UNAVAILABLE, "{b}");
    }
    // the overload says retry; it is not the "database unreachable" state
    // that refuses everything until the health probe has seen it recover
    assert!(
        turned_away
            .iter()
            .all(|(_, b)| b["error"]["code"] != "flex_unavailable"),
        "{turned_away:?}"
    );
    let (s, b) = admin.get("/items/fx?limit=1").await;
    assert_eq!(s, StatusCode::OK, "right after the overload: {b}");
    drop(node);
    db.cleanup().await;
    flex_db.cleanup().await;
}
