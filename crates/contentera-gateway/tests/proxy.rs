//! The gateway binary in front of fake nodes whose readiness, schema version
//! and failures the test controls: routing, rotation, pinning, retries and
//! streaming, deterministic and without a database.

mod common;

use std::time::{Duration, Instant};

use common::*;

fn pools(entries: &[(&str, &[&FakeNode])]) -> String {
    let mut s = String::from("pools:\n");
    for (pool, nodes) in entries {
        s.push_str(&format!("  {pool}:\n"));
        for n in *nodes {
            s.push_str(&format!(
                "    - {{ name: {}, address: \"{}\" }}\n",
                n.name, n.addr
            ));
        }
    }
    s
}

const FAST: &str = "health: { interval_ms: 100, timeout_ms: 500 }\nexpose_upstream: true\n";

/// Send `n` requests and return which node served each.
async fn served(
    gw: &GatewayProc,
    method: &str,
    path: &str,
    hdrs: &[(&str, &str)],
    n: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..n {
        let r = request(gw.addr, method, path, hdrs, b"{}").await.unwrap();
        assert_eq!(r.status, 200, "{method} {path}: {}", r.text());
        out.push(r.upstream());
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn every_role_gets_its_routes_and_the_gateway_answers_its_own() {
    let api1 = FakeNode::start("api-a", 1).await;
    let api2 = FakeNode::start("api-b", 1).await;
    let mcp = FakeNode::start("mcp-a", 1).await;
    let agent = FakeNode::start("agent-a", 1).await;
    let omni = FakeNode::start("omni-a", 1).await;
    let yaml = pools(&[
        ("api", &[&api1, &api2]),
        ("mcp", &[&mcp]),
        ("agent", &[&agent]),
        ("omni", &[&omni]),
    ]) + FAST;
    let gw = GatewayProc::start("routes", &yaml).await;
    gw.wait_pool_ready("api", 2).await;
    gw.wait_pool_ready("omni", 1).await;
    gw.wait_pool_ready("mcp", 1).await;
    gw.wait_pool_ready("agent", 1).await;

    assert_eq!(
        served(&gw, "POST", "/mcp", &[], 2).await,
        ["mcp-a", "mcp-a"]
    );
    assert_eq!(
        served(&gw, "GET", "/mcp/t/content", &[], 1).await,
        ["mcp-a"]
    );
    assert_eq!(served(&gw, "GET", "/agents/me", &[], 1).await, ["agent-a"]);
    assert_eq!(
        served(&gw, "POST", "/agents/me/usage", &[], 1).await,
        ["agent-a"]
    );
    assert_eq!(served(&gw, "GET", "/omni/status", &[], 1).await, ["omni-a"]);
    // everything else, the agents' administration included, goes to `api`,
    // evenly while the nodes are idle
    let mut api = served(&gw, "GET", "/items/post", &[], 4).await;
    api.extend(served(&gw, "GET", "/agents/mine", &[], 2).await);
    api.extend(served(&gw, "POST", "/graphql", &[], 2).await);
    assert_eq!(api.iter().filter(|n| *n == "api-a").count(), 4, "{api:?}");
    assert_eq!(api.iter().filter(|n| *n == "api-b").count(), 4, "{api:?}");
    // the request reached the node as sent
    assert!(
        mcp.hits()
            .contains(&("GET".into(), "/mcp/t/content".into(), None))
    );

    // the gateway's own routes are not forwarded
    let before = api1.hits().len() + api2.hits().len();
    let h = get(gw.addr, "/health").await.unwrap();
    assert_eq!((h.status, h.json()["status"].as_str()), (200, Some("ok")));
    let r = get(gw.addr, "/ready").await.unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["pools"]["api"]["ready"], 2);
    let m = gw.metrics().await;
    assert!(
        m.contains(
            "contentera_gateway_upstream_ready{pool=\"mcp\",upstream=\"mcp-a\",state=\"ready\"} 1"
        ),
        "{m}"
    );
    assert!(
        m.contains("contentera_gateway_responses_total{pool=\"api\",class=\"2xx\"} 8"),
        "{m}"
    );
    assert_eq!(api1.hits().len() + api2.hits().len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draining_node_leaves_the_rotation_and_comes_back() {
    let a = FakeNode::start("a", 1).await;
    let b = FakeNode::start("b", 1).await;
    let gw = GatewayProc::start("drain", &(pools(&[("api", &[&a, &b])]) + FAST)).await;
    gw.wait_pool_ready("api", 2).await;

    a.set(|s| s.ready = false);
    gw.wait_pool_ready("api", 1).await;
    let hits_before = a.hits().len();
    assert!(
        served(&gw, "GET", "/items/x", &[], 10)
            .await
            .iter()
            .all(|n| n == "b")
    );
    assert_eq!(
        a.hits().len(),
        hits_before,
        "a draining node gets no new request"
    );
    let m = gw.metrics().await;
    assert!(m.contains("upstream=\"a\",state=\"draining\"} 0"), "{m}");

    a.set(|s| s.ready = true);
    gw.wait_pool_ready("api", 2).await;
    let back = served(&gw, "GET", "/items/x", &[], 4).await;
    assert!(back.contains(&"a".to_string()), "{back:?}");

    // nobody ready: a 503 the client can retry, from the gateway itself
    a.set(|s| s.ready = false);
    b.set(|s| s.ready = false);
    gw.wait_pool_ready("api", 0).await;
    let r = get(gw.addr, "/items/x").await.unwrap();
    assert_eq!(r.status, 503, "{}", r.text());
    assert_eq!(r.json()["error"]["code"], "no_upstream");
    assert_eq!(r.header("retry-after"), Some("1"));
    assert_eq!(get(gw.addr, "/ready").await.unwrap().status, 503);
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_are_pinned_to_the_newest_schema_version() {
    let a = FakeNode::start("a", 4).await;
    let b = FakeNode::start("b", 5).await;
    let c = FakeNode::start("c", 4).await;
    let gw = GatewayProc::start("pin", &(pools(&[("api", &[&a, &b, &c])]) + FAST)).await;
    gw.wait_pool_ready("api", 3).await;

    // b is ahead: it alone serves until the others are seen at its version
    assert!(
        served(&gw, "GET", "/items/x", &[], 6)
            .await
            .iter()
            .all(|n| n == "b")
    );
    // a client that asks for v5 never lands on a node known at v4
    let v5 = [("X-Contentera-Schema-Version", "5")];
    assert!(
        served(&gw, "POST", "/items/x", &v5, 4)
            .await
            .iter()
            .all(|n| n == "b")
    );
    // v6, which nobody has yet: the newest node, which catches up itself
    let v6 = [("X-Contentera-Schema-Version", "6")];
    assert!(
        served(&gw, "GET", "/items/x", &v6, 2)
            .await
            .iter()
            .all(|n| n == "b")
    );

    a.set(|s| s.version = 5);
    c.set(|s| s.version = 5);
    let t = Instant::now();
    loop {
        let mut seen = served(&gw, "GET", "/items/x", &[], 6).await;
        seen.sort();
        seen.dedup();
        if seen.len() == 3 {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "the caught-up nodes never came back: {seen:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let m = gw.metrics().await;
    assert!(
        m.contains("contentera_gateway_upstream_schema_version{pool=\"api\",upstream=\"a\"} 5"),
        "{m}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn only_safe_or_keyed_requests_are_repeated_after_they_were_sent() {
    let bad = FakeNode::start("bad", 1).await;
    let good = FakeNode::start("good", 1).await;
    let gw = GatewayProc::start("retry", &(pools(&[("api", &[&bad, &good])]) + FAST)).await;
    gw.wait_pool_ready("api", 2).await;
    // `bad` receives every request and hangs up without an answer
    bad.set(|s| s.drop_requests = true);

    // idle nodes alternate, so half of the first attempts land on `bad`
    for _ in 0..6 {
        let r = request(gw.addr, "GET", "/items/x", &[], b"").await.unwrap();
        assert_eq!(
            (r.status, r.upstream()),
            (200, "good".to_string()),
            "{}",
            r.text()
        );
    }
    let mut failed = 0;
    for i in 0..6 {
        let r = request(gw.addr, "POST", &format!("/items/plain-{i}"), &[], b"{}")
            .await
            .unwrap();
        match r.status {
            200 => assert_eq!(r.upstream(), "good"),
            502 => {
                failed += 1;
                assert_eq!(r.json()["error"]["code"], "bad_gateway", "{}", r.text());
            }
            s => panic!("unexpected {s}: {}", r.text()),
        }
    }
    assert_eq!(
        failed, 3,
        "a write without a key that reached a node is not repeated"
    );
    let plain_attempts = |n: &FakeNode| {
        n.hits()
            .iter()
            .filter(|h| h.1.starts_with("/items/plain-"))
            .count()
    };
    assert_eq!(
        plain_attempts(&bad) + plain_attempts(&good),
        6,
        "one attempt per unkeyed write"
    );

    for i in 0..6 {
        let key = format!("k-{i}");
        let r = request(
            gw.addr,
            "POST",
            &format!("/items/keyed-{i}"),
            &[("Idempotency-Key", &key)],
            b"{}",
        )
        .await
        .unwrap();
        assert_eq!(
            (r.status, r.upstream()),
            (200, "good".to_string()),
            "{}",
            r.text()
        );
    }
    // the repeat carried the same key and body
    let keyed_on_bad: Vec<_> = bad
        .hits()
        .into_iter()
        .filter(|h| h.1.starts_with("/items/keyed-"))
        .collect();
    assert_eq!(keyed_on_bad.len(), 3);
    for (_, path, key) in keyed_on_bad {
        let n = path.trim_start_matches("/items/keyed-");
        assert!(
            good.hits()
                .contains(&("POST".into(), path.clone(), key.clone())),
            "{path}"
        );
        assert_eq!(key, Some(format!("k-{n}")));
    }
    assert!(
        gw.metrics()
            .await
            .contains("contentera_gateway_retries_total{pool=\"api\"} 6")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_refuses_connections_is_skipped_for_any_request() {
    let gone = FakeNode::start("gone", 1).await;
    let alive = FakeNode::start("alive", 1).await;
    // a slow poller: only the failed connection can take `gone` out
    let yaml = pools(&[("api", &[&gone, &alive])])
        + "health: { interval_ms: 3600000, timeout_ms: 500 }\nexpose_upstream: true\n";
    let gw = GatewayProc::start("connect", &yaml).await;
    gw.wait_pool_ready("api", 2).await;
    gone.kill();

    for i in 0..4 {
        // writes without a key too: a refused connection never reached a node
        let r = request(gw.addr, "POST", &format!("/items/w{i}"), &[], b"{}")
            .await
            .unwrap();
        assert_eq!(
            (r.status, r.upstream()),
            (200, "alive".to_string()),
            "{}",
            r.text()
        );
    }
    let m = gw.metrics().await;
    assert!(
        m.contains(
            "contentera_gateway_upstream_ready{pool=\"api\",upstream=\"gone\",state=\"down\"} 0"
        ),
        "{m}"
    );
    assert!(
        m.contains(
            "contentera_gateway_upstream_connect_failures_total{pool=\"api\",upstream=\"gone\"} 1"
        ),
        "removed at the first failure: {m}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn server_sent_events_stream_through_and_count_as_in_flight() {
    let node = FakeNode::start("sse", 1).await;
    let gw = GatewayProc::start("sse", &(pools(&[("api", &[&node])]) + FAST)).await;
    gw.wait_pool_ready("api", 1).await;

    let t = Instant::now();
    let mut s = Stream::open(gw.addr, "/stream", &[]).await;
    assert_eq!(s.status, 200, "{}", s.head);
    assert!(
        s.head.to_ascii_lowercase().contains("text/event-stream"),
        "{}",
        s.head
    );
    s.read_until("data: sse 1", Duration::from_secs(2)).await;
    // the first event arrives on its own, long before the stream ends (1 s)
    assert!(
        t.elapsed() < Duration::from_millis(700),
        "buffered: {:?}",
        t.elapsed()
    );
    let m = gw.metrics().await;
    assert!(
        m.contains("contentera_gateway_upstream_in_flight{pool=\"api\",upstream=\"sse\"} 1"),
        "an open stream is in flight: {m}"
    );
    s.read_until("data: sse 3", Duration::from_secs(2)).await;
    s.read_until("data: sse 5", Duration::from_secs(2)).await;
    // finished: no longer in flight
    let t = Instant::now();
    loop {
        if gw
            .metrics()
            .await
            .contains("contentera_gateway_upstream_in_flight{pool=\"api\",upstream=\"sse\"} 0")
        {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "{}",
            gw.metrics().await
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sigterm_lets_an_open_stream_finish() {
    let node = FakeNode::start("sse", 1).await;
    let mut gw = GatewayProc::start("term", &(pools(&[("api", &[&node])]) + FAST)).await;
    gw.wait_pool_ready("api", 1).await;
    let mut s = Stream::open(gw.addr, "/stream", &[]).await;
    s.read_until("data: sse 1", Duration::from_secs(2)).await;
    let reader = tokio::spawn(async move {
        s.read_until("data: sse 5", Duration::from_secs(5)).await;
    });
    let addr = gw.addr;
    let took = tokio::task::spawn_blocking(move || {
        let took = gw.terminate();
        (took, gw)
    });
    // draining: the gateway tells its load balancer at once
    tokio::time::sleep(Duration::from_millis(200)).await;
    let r = get(addr, "/ready").await.unwrap();
    assert_eq!(
        (r.status, r.json()["status"].as_str()),
        (503, Some("draining"))
    );
    reader
        .await
        .expect("the stream finished during the shutdown");
    let (took, gw) = took.await.unwrap();
    let took = took.unwrap_or_else(|| panic!("the gateway did not exit\n{}", gw.log_text()));
    assert!(
        took < Duration::from_secs(5),
        "it exits once the stream is done: {took:?}"
    );
}

/// The node finds the client by reading `X-Forwarded-For` from the right, so
/// the gateway must keep every line it got, in order, and put its peer last.
#[tokio::test(flavor = "multi_thread")]
async fn the_forwarded_chain_is_kept_and_extended() {
    let api = FakeNode::start("api-a", 1).await;
    let gw = GatewayProc::start("xff", &(pools(&[("api", &[&api])]) + FAST)).await;
    gw.wait_pool_ready("api", 1).await;
    let forwarded = || api.state.lock().unwrap().forwarded.clone();

    served(&gw, "GET", "/items/post", &[], 1).await;
    assert_eq!(forwarded(), ["127.0.0.1"]);

    // the client's own line, then the line of the load balancer in front
    let lines = [
        ("x-forwarded-for", "8.8.8.8"),
        ("x-forwarded-for", "203.0.113.9"),
    ];
    served(&gw, "GET", "/items/post", &lines, 1).await;
    assert_eq!(forwarded(), ["8.8.8.8, 203.0.113.9, 127.0.0.1"]);
}
