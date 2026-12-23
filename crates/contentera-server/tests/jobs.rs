//! Long jobs and change notifications (MF6, ADR-031), with PostgreSQL 16 and,
//! where marked, a throw-away `nats-server -js` (`CONTENTERA_TEST_NATS_SERVER`):
//!
//! * a job capability started on one `mcp` pod answers a task handle, runs on
//!   a `worker` (handed over through JetStream), and `tasks/get` on another
//!   `mcp` pod answers it;
//! * a schema change and a permission change notify the subscribed clients
//!   whose own catalogue changed, and only those; draining ends the stream;
//! * a job whose worker is killed after it proposed its change set is
//!   retried by another worker without a second change set.

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::*;
use contentera_server::ServiceRole as R;
use serde_json::{Value, json};

const LATEST: &str = "2026-07-28";
const LEGACY: &str = "2025-11-25";

/// A throw-away `nats-server -js` on a free port, killed when dropped.
struct Nats {
    child: std::process::Child,
    port: u16,
    dir: std::path::PathBuf,
}

impl Nats {
    async fn start() -> Nats {
        let bin = std::env::var("CONTENTERA_TEST_NATS_SERVER").unwrap_or_else(|_| {
            std::env::var_os("PATH")
                .and_then(|path| {
                    std::env::split_paths(&path)
                        .map(|d| d.join("nats-server"))
                        .find(|p| p.is_file())
                })
                .map(|p| p.display().to_string())
                .expect("no nats-server: set CONTENTERA_TEST_NATS_SERVER")
        });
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
            .unwrap_or_else(|e| panic!("cannot start {bin}: {e}"));
        let up = wait_until(Duration::from_secs(10), || async {
            tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .is_ok()
        })
        .await;
        assert!(up.is_some(), "nats-server never listened on {port}");
        Nats { child, port, dir }
    }

    fn settings(&self) -> contentera_server::events::NatsSettings {
        let mut s =
            contentera_server::events::NatsSettings::new(format!("nats://127.0.0.1:{}", self.port));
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

/// A node served on a real port, as a separate pod would be.
struct Pod {
    node: contentera_server::Node,
    base: String,
    stop: tokio::sync::watch::Sender<bool>,
}

impl Pod {
    async fn start(db: &TestDb, id: &str, opts: contentera_server::ServerOptions) -> Pod {
        let node = db.node_opts(id, SyncConfig::default(), opts).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (stop, rx) = tokio::sync::watch::channel(false);
        tokio::spawn(contentera_server::serve(listener, node.router.clone(), rx));
        Pod { node, base, stop }
    }

    fn terminate(&self) {
        self.node.drain();
        let _ = self.stop.send(true);
    }
}

use contentera_connect::schema::sync::SyncConfig;

fn options(role: R, nats: Option<&Nats>) -> contentera_server::ServerOptions {
    let mut o = test_options();
    o.role = role;
    o.nats = nats.map(Nats::settings);
    o.jobs.poll_interval = Duration::from_millis(200);
    o.jobs.lease = Duration::from_secs(2);
    o
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap()
}

/// Per-request metadata of a 2026-07-28 client; `tasks`: it declares the
/// tasks extension.
fn meta(tasks: bool) -> Value {
    let caps = if tasks {
        json!({"extensions": {"io.modelcontextprotocol/tasks": {}}})
    } else {
        json!({})
    };
    json!({
        "io.modelcontextprotocol/protocolVersion": LATEST,
        "io.modelcontextprotocol/clientInfo": {"name": "test-client", "version": "1.0"},
        "io.modelcontextprotocol/clientCapabilities": caps
    })
}

/// One 2026-07-28 JSON-RPC request to `base/mcp`; returns the whole answer.
async fn rpc(base: &str, token: &str, method: &str, name: Option<&str>, params: Value) -> Value {
    let mut req = http()
        .post(format!("{base}/mcp"))
        .bearer_auth(token)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", LATEST)
        .header("mcp-method", method);
    if let Some(n) = name {
        req = req.header("mcp-name", n);
    }
    let r = req
        .body(json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string())
        .send()
        .await
        .expect("mcp request");
    let status = r.status();
    let text = r.text().await.unwrap();
    serde_json::from_str(&text).unwrap_or_else(|_| panic!("{method}: not JSON ({status}): {text}"))
}

/// A legacy (2025-11-25) tool call: (structuredContent, isError).
async fn legacy_tool(base: &str, token: &str, name: &str, args: Value) -> (Value, bool) {
    let r = http()
        .post(format!("{base}/mcp"))
        .bearer_auth(token)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", LEGACY)
        .body(
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": name, "arguments": args}})
            .to_string(),
        )
        .send()
        .await
        .unwrap();
    let body: Value = r.json().await.unwrap();
    assert!(body.get("error").is_none(), "{name}: {body}");
    (
        body["result"]["structuredContent"].clone(),
        body["result"]["isError"] == true,
    )
}

/// The administrator role's id.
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
async fn agent(env: &Env, body: Value) -> (String, String) {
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

async fn scalar(db: &TestDb, sql: &'static str) -> i64 {
    let pool = db.pool(1).await;
    let n: i64 = sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap();
    pool.close().await;
    n
}

async fn job_row(db: &TestDb, id: &str) -> (String, i32, Option<String>) {
    let pool = db.pool(1).await;
    let row: (String, i32, Option<String>) =
        sqlx::query_as("SELECT status, attempts, lease_owner FROM ochna_jobs WHERE id = $1::uuid")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    pool.close().await;
    row
}

/// Poll `tasks/get` on `base` until the task is no longer `working`.
async fn finished_task(base: &str, token: &str, id: &str) -> Value {
    let mut last = Value::Null;
    for _ in 0..100 {
        last = rpc(
            base,
            token,
            "tasks/get",
            Some(id),
            json!({"_meta": meta(true), "taskId": id}),
        )
        .await;
        if last["result"]["status"] != "working" {
            return last;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("the task never finished: {last}");
}

/// An `mcp` pod starts a job, a `worker` (woken through JetStream) runs it,
/// and another `mcp` pod answers `tasks/get`; jobs of others stay hidden; a
/// client without the tasks extension gets the same job as a plain result
/// and follows it with `jobs.get`.
#[tokio::test(flavor = "multi_thread")]
async fn a_job_runs_on_a_worker_and_any_mcp_pod_answers_tasks_get() {
    let nats = Nats::start().await;
    let env = Env::with_options(options(R::Api, Some(&nats))).await;
    env.collection(
        "article",
        json!([{"name": "title", "type": "string"}, {"name": "status", "type": "string"}]),
    )
    .await;
    let cap = admin_role(&env).await;
    let (_, bot) = agent(
        &env,
        json!({"name": "bot", "cap_role_id": cap, "autonomy_level": "edit"}),
    )
    .await;
    let (_, other) = agent(&env, json!({"name": "other", "cap_role_id": cap})).await;

    let mcp_a = Pod::start(&env.db, "mcp-a", options(R::Mcp, Some(&nats))).await;
    let mcp_b = Pod::start(&env.db, "mcp-b", options(R::Mcp, Some(&nats))).await;
    // The worker polls slowly: the job must reach it through JetStream.
    let mut worker_opts = options(R::Worker, Some(&nats));
    worker_opts.jobs.poll_interval = Duration::from_secs(3600);
    let worker = Pod::start(&env.db, "worker", worker_opts).await;

    // The server advertises the extension and list_changed notifications.
    let d = rpc(
        &mcp_a.base,
        &bot,
        "server/discover",
        None,
        json!({"_meta": meta(true)}),
    )
    .await;
    let caps = &d["result"]["capabilities"];
    assert!(
        caps["extensions"]["io.modelcontextprotocol/tasks"].is_object(),
        "{d}"
    );
    assert_eq!(caps["tools"]["listChanged"], true, "{d}");

    // Start an import of 250 items on pod A: a task handle at once.
    let items: Vec<Value> = (0..250)
        .map(|i| json!({"title": format!("a{i:03}"), "status": "draft"}))
        .collect();
    let r = rpc(
        &mcp_a.base,
        &bot,
        "tools/call",
        Some("invoke"),
        json!({"_meta": meta(true), "name": "invoke",
               "arguments": {"name": "items.article.create_many", "arguments": {"items": items}}}),
    )
    .await;
    let res = &r["result"];
    assert_eq!(res["resultType"], "task", "{r}");
    assert_eq!(res["status"], "working", "{r}");
    assert!(res["pollIntervalMs"].as_u64().unwrap() > 0, "{r}");
    let task = res["taskId"].as_str().unwrap().to_string();

    // Pod B answers tasks/get; the worker did the work.
    let done = finished_task(&mcp_b.base, &bot, &task).await;
    let t = &done["result"];
    assert_eq!(t["status"], "completed", "{done}");
    assert_eq!(t["resultType"], "complete", "{done}");
    let out = &t["result"]["structuredContent"];
    assert_eq!(out["applied"], true, "{done}");
    let sets = out["change_sets"].as_array().unwrap();
    assert_eq!(sets.len(), 2, "250 items are two change sets: {done}");
    assert!(sets.iter().all(|s| s["status"] == "applied"), "{done}");
    let (status, attempts, ran_on) = job_row(&env.db, &task).await;
    assert_eq!(
        (status.as_str(), attempts, ran_on.as_deref()),
        ("completed", 1, Some("worker"))
    );
    assert_eq!(env.article_count().await, 250);

    // Another agent cannot see the task, on any pod (-32602, as unknown).
    let r = rpc(
        &mcp_a.base,
        &other,
        "tasks/get",
        Some(&task),
        json!({"_meta": meta(true), "taskId": task}),
    )
    .await;
    assert_eq!(r["error"]["code"], -32602, "{r}");
    // A client that did not declare the extension may not call tasks/get.
    let r = rpc(
        &mcp_b.base,
        &bot,
        "tasks/get",
        Some(&task),
        json!({"_meta": meta(false), "taskId": task}),
    )
    .await;
    assert_eq!(r["error"]["code"], -32021, "{r}");

    // Without the extension the call answers the handle as a plain result,
    // followed with jobs.get on the other pod.
    let (v, err) = legacy_tool(
        &mcp_a.base,
        &bot,
        "invoke",
        json!({"name": "items.article.update_many",
               "arguments": {"filter": {"title": {"_starts_with": "a00"}}, "data": {"status": "review"}}}),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["task"]["status"], "working", "{v}");
    assert!(v["next_step"].as_str().unwrap().contains("jobs.get"), "{v}");
    let id = v["task"]["taskId"].as_str().unwrap().to_string();
    let mut job = Value::Null;
    for _ in 0..100 {
        let (v, err) = legacy_tool(
            &mcp_b.base,
            &bot,
            "invoke",
            json!({"name": "jobs.get", "arguments": {"id": id}}),
        )
        .await;
        assert!(!err, "{v}");
        job = v;
        if job["status"] != "working" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(job["status"], "completed", "{job}");
    assert_eq!(job["result"]["applied"], true, "{job}");
    let (_, n) = env
        .admin
        .get(&list_uri(
            "article",
            &json!({"status": {"_eq": "review"}}),
            "&meta=total_count&limit=1",
        ))
        .await;
    assert_eq!(n["meta"]["total_count"], 10, "{n}");

    // A bulk update whose filter does not parse fails at once, not later.
    let (v, err) = legacy_tool(
        &mcp_a.base,
        &bot,
        "invoke",
        json!({"name": "items.article.update_many",
               "arguments": {"filter": {"title": {"_nope": 1}}, "data": {"status": "x"}}}),
    )
    .await;
    assert!(err, "{v}");

    for p in [&mcp_a, &mcp_b, &worker] {
        p.terminate();
    }
    drop((mcp_a, mcp_b, worker));
    env.cleanup().await;
}

/// The SSE events of a `subscriptions/listen` stream, as JSON.
struct Listen {
    resp: reqwest::Response,
    buf: String,
}

impl Listen {
    async fn open(base: &str, token: &str) -> Listen {
        let resp = http()
            .post(format!("{base}/mcp"))
            .bearer_auth(token)
            .timeout(Duration::from_secs(120))
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", LATEST)
            .header("mcp-method", "subscriptions/listen")
            .body(
                json!({"jsonrpc": "2.0", "id": 42, "method": "subscriptions/listen",
                       "params": {"_meta": meta(false),
                                  "notifications": {"toolsListChanged": true, "resourcesListChanged": true}}})
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        let ct = resp.headers()["content-type"].to_str().unwrap().to_string();
        assert!(ct.starts_with("text/event-stream"), "{ct}");
        Listen {
            resp,
            buf: String::new(),
        }
    }

    /// The next JSON-RPC message within `within` (keep-alive comments are
    /// skipped); `None` at the deadline or when the stream ends.
    async fn next(&mut self, within: Duration) -> Option<Value> {
        let deadline = tokio::time::Instant::now() + within;
        loop {
            while let Some(i) = self.buf.find("\n\n") {
                let event: String = self.buf.drain(..i + 2).collect();
                let data: String = event
                    .lines()
                    .filter_map(|l| l.strip_prefix("data:"))
                    .map(str::trim)
                    .collect();
                if !data.is_empty()
                    && let Ok(v) = serde_json::from_str(&data)
                {
                    return Some(v);
                }
            }
            let chunk = tokio::time::timeout_at(deadline, self.resp.chunk())
                .await
                .ok()?
                .ok()??;
            self.buf
                .push_str(&String::from_utf8_lossy(&chunk).replace("\r\n", "\n"));
        }
    }

    /// The next notification's method, skipping nothing else.
    async fn method(&mut self, within: Duration) -> Option<String> {
        self.next(within)
            .await
            .map(|v| v["method"].as_str().unwrap_or("<response>").to_string())
    }
}

/// A schema change notifies a subscribed client; a client whose catalogue
/// the change does not touch is not notified until a permission change
/// gives it the new collection; a draining pod ends its streams.
#[tokio::test(flavor = "multi_thread")]
async fn a_schema_change_notifies_subscribed_clients() {
    let env = Env::with_options(options(R::Api, None)).await;
    env.collection("article", json!([{"name": "title", "type": "string"}]))
        .await;
    let cap = admin_role(&env).await;
    let (_, admin_bot) = agent(&env, json!({"name": "admin-bot", "cap_role_id": cap})).await;
    let reader = env.role("reader").await;
    env.permissions(
        &reader,
        json!([{"collection": "article", "action": "read", "fields": ["*"]}]),
    )
    .await;
    let (_, reader_bot) = agent(&env, json!({"name": "reader-bot", "cap_role_id": reader})).await;

    let pod = Pod::start(&env.db, "mcp", options(R::Mcp, None)).await;
    let mut admin_stream = Listen::open(&pod.base, &admin_bot).await;
    let mut reader_stream = Listen::open(&pod.base, &reader_bot).await;
    for s in [&mut admin_stream, &mut reader_stream] {
        let ack = s
            .next(Duration::from_secs(5))
            .await
            .expect("acknowledgement");
        assert_eq!(
            ack["method"], "notifications/subscriptions/acknowledged",
            "{ack}"
        );
        assert_eq!(
            ack["params"]["notifications"]["toolsListChanged"], true,
            "{ack}"
        );
        assert_eq!(
            ack["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"], 42,
            "{ack}"
        );
    }

    // A new collection (through the api node): the administrator's agent
    // sees new tools and a new resource; the reader may not read it.
    env.collection("secret", json!([{"name": "code", "type": "string"}]))
        .await;
    let mut got = Vec::new();
    while got.len() < 2 {
        match admin_stream.method(Duration::from_secs(10)).await {
            Some(m) => got.push(m),
            None => break,
        }
    }
    got.sort();
    assert_eq!(
        got,
        [
            "notifications/resources/list_changed",
            "notifications/tools/list_changed"
        ],
    );
    assert_eq!(reader_stream.method(Duration::from_secs(2)).await, None);

    // Reading `secret` is granted to the reader: now its catalogue changed.
    env.permissions(
        &reader,
        json!([{"collection": "article", "action": "read", "fields": ["*"]},
               {"collection": "secret", "action": "read", "fields": ["*"]}]),
    )
    .await;
    let m = reader_stream.method(Duration::from_secs(10)).await;
    assert_eq!(m.as_deref(), Some("notifications/tools/list_changed"));

    // Draining ends the stream with its final result.
    pod.node.drain();
    let last = loop {
        match admin_stream.next(Duration::from_secs(10)).await {
            Some(v) if v.get("method").is_some() => continue,
            other => break other,
        }
    };
    let last = last.expect("a final result");
    assert_eq!(last["id"], 42, "{last}");
    assert_eq!(
        last["result"]["_meta"]["io.modelcontextprotocol/subscriptionId"], 42,
        "{last}"
    );

    pod.terminate();
    drop(pod);
    env.cleanup().await;
}

/// A worker that dies right after its job proposed (and applied) its change
/// set leaves the job running with a lease nobody renews; another worker
/// takes it over and finds the change set instead of proposing it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_killed_workers_job_is_retried_without_a_doubled_change_set() {
    let env = Env::with_options(options(R::Api, None)).await;
    env.collection("article", json!([{"name": "title", "type": "string"}]))
        .await;
    let cap = admin_role(&env).await;
    let (_, bot) = agent(
        &env,
        json!({"name": "bot", "cap_role_id": cap, "autonomy_level": "edit"}),
    )
    .await;
    let mcp = Pod::start(&env.db, "mcp", options(R::Mcp, None)).await;
    let mut dying = options(R::Worker, None);
    dying.jobs.fail_after_propose = true;
    let worker_a = Pod::start(&env.db, "worker-a", dying).await;

    let (v, err) = legacy_tool(
        &mcp.base,
        &bot,
        "invoke",
        json!({"name": "items.article.create_many",
               "arguments": {"items": [{"title": "one"}, {"title": "two"}, {"title": "three"}]}}),
    )
    .await;
    assert!(!err, "{v}");
    let id = v["task"]["taskId"].as_str().unwrap().to_string();

    // Worker A proposes and applies the change set, then dies.
    let proposed = wait_until(Duration::from_secs(10), || async {
        scalar(
            &env.db,
            "SELECT count(*) FROM ochna_change_sets WHERE status = 'applied'",
        )
        .await
            == 1
    })
    .await;
    assert!(proposed.is_some(), "worker A never proposed");
    worker_a.terminate();
    let report = worker_a.node.shutdown(Duration::from_secs(5)).await;
    assert!(report.pools_closed, "{report:?}");
    let (status, attempts, owner) = job_row(&env.db, &id).await;
    assert_eq!(
        (status.as_str(), attempts, owner.as_deref()),
        ("working", 1, Some("worker-a"))
    );

    // Worker B takes it over once the lease has run out.
    let worker_b = Pod::start(&env.db, "worker-b", options(R::Worker, None)).await;
    let (mut job, mut finished) = (Value::Null, None);
    for _ in 0..100 {
        let (v, _) = legacy_tool(
            &mcp.base,
            &bot,
            "invoke",
            json!({"name": "jobs.get", "arguments": {"id": id}}),
        )
        .await;
        if v["status"] != "working" {
            finished = Some(());
            job = v;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(finished.is_some(), "worker B never finished the job");
    assert_eq!(job["status"], "completed", "{job}");
    assert_eq!(job["result"]["applied"], true, "{job}");
    let (status, attempts, owner) = job_row(&env.db, &id).await;
    assert_eq!(
        (status.as_str(), attempts, owner.as_deref()),
        ("completed", 2, Some("worker-b"))
    );
    // One change set, three items: nothing was doubled.
    assert_eq!(
        scalar(&env.db, "SELECT count(*) FROM ochna_change_sets").await,
        1
    );
    let expected = contentera_mcp::capability::job_change_set_id(id.parse().unwrap(), 0);
    assert_eq!(
        job["result"]["change_sets"][0]["id"],
        expected.to_string(),
        "{job}"
    );
    assert_eq!(env.article_count().await, 3);

    mcp.terminate();
    worker_b.terminate();
    drop((mcp, worker_b));
    env.cleanup().await;
}

/// Proposing with a fixed id twice stores one change set: an agent's that
/// may apply is applied once, a person's waits once.
#[tokio::test(flavor = "multi_thread")]
async fn proposing_with_a_fixed_id_twice_stores_one_change_set() {
    use contentera_changeset::{Author, AuthorKind, Proposal, Status};
    let env = Env::new().await;
    env.collection("article", json!([{"name": "title", "type": "string"}]))
        .await;
    let cap = admin_role(&env).await;
    let (agent_id, _) = agent(
        &env,
        json!({"name": "bot", "cap_role_id": cap, "autonomy_level": "edit"}),
    )
    .await;
    let agent_id: uuid::Uuid = agent_id.parse().unwrap();
    let (_, me) = env.admin.get("/users/me").await;
    let owner: uuid::Uuid = me["data"]["id"].as_str().unwrap().parse().unwrap();
    let op = || {
        vec![contentera_changeset::ChangeOp::ItemCreate {
            collection: "article".into(),
            data: serde_json::from_value(json!({"title": "once"})).unwrap(),
            draft: false,
        }]
    };
    let proposal = || Proposal {
        title: "Create one".into(),
        reason: String::new(),
        ops: op(),
    };
    let bot = Author {
        kind: AuthorKind::Agent,
        id: agent_id,
        on_behalf_of: Some(owner),
        autonomy: Some(contentera_changeset::AutonomyLevel::Edit),
    };
    let id = uuid::Uuid::new_v4();
    let first = env
        .node
        .changesets
        .propose_with_id(id, proposal(), bot.clone())
        .await
        .unwrap();
    let again = env
        .node
        .changesets
        .propose_with_id(id, proposal(), bot.clone())
        .await
        .unwrap();
    assert_eq!(first.change_set.id, id);
    assert_eq!(again.change_set.id, id);
    assert_eq!(again.change_set.status, Status::Applied);
    assert_eq!(env.article_count().await, 1);

    // The worker stopped before it applied the set, and the agent's level was
    // lowered since: the set waits for a person.
    sqlx::query("UPDATE ochna_change_sets SET status = 'proposed' WHERE id = $1")
        .bind(id)
        .execute(env.node.service.pool())
        .await
        .unwrap();
    let lowered = Author {
        autonomy: Some(contentera_changeset::AutonomyLevel::Suggest),
        ..bot.clone()
    };
    let p = env
        .node
        .changesets
        .propose_with_id(id, proposal(), lowered)
        .await
        .unwrap();
    assert_eq!(
        (p.applied, p.change_set.status),
        (false, Status::Proposed),
        "a lowered level is respected"
    );
    assert_eq!(env.article_count().await, 1);

    // A person's set waits for approval, once.
    let person = Author::user(owner);
    let pid = uuid::Uuid::new_v4();
    for _ in 0..2 {
        let p = env
            .node
            .changesets
            .propose_with_id(pid, proposal(), person.clone())
            .await
            .unwrap();
        assert_eq!(
            (p.change_set.id, p.change_set.status),
            (pid, Status::Proposed)
        );
    }
    // The id belongs to its author.
    let err = env
        .node
        .changesets
        .propose_with_id(id, proposal(), person)
        .await
        .unwrap_err();
    assert!(
        matches!(err, contentera_changeset::ChangeSetError::Forbidden(_)),
        "{err}"
    );
    assert_eq!(
        scalar(&env.db, "SELECT count(*) FROM ochna_change_sets").await,
        2
    );
    env.cleanup().await;
}
