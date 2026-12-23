//! Backup plans (DC13): the plan makes backups by itself, and a server that
//! starts on a restored one has everything.

mod common;

use std::{str::FromStr, time::Duration};

use axum::http::StatusCode;
use common::{Client, TestDb, test_options, test_url};
use contentera_connect::schema::sync::SyncConfig;
use contentera_flex::FlexConfig;
use contentera_server::{Node, ServerOptions, backups::BackupOptions};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool, postgres::PgConnectOptions};

/// The URL of another database on the test server.
fn url_of(database: &str) -> String {
    let mut url = url::Url::parse(&test_url()).unwrap();
    url.set_path(database);
    url.into()
}

fn options(main: &str, flex: &str, folder: &str) -> ServerOptions {
    let mut opts = test_options();
    opts.flex = Some(FlexConfig::new(url_of(flex)));
    let backups = BackupOptions::from_lookup(&|name| {
        Some(match name {
            "DATABASE_URL" => url_of(main),
            "CONTENTERA_FLEX_DATABASE_URL" => url_of(flex),
            "CONTENTERA_BACKUP_TO" => folder.to_string(),
            "CONTENTERA_BACKUP_KEY" => "0a".repeat(32),
            _ => return None,
        })
    });
    let mut backups = backups.unwrap().unwrap();
    backups.poll = Duration::from_millis(100);
    opts.backups = Some(backups);
    opts
}

/// The state once `ok` likes it.
async fn until(c: &Client, ok: impl Fn(&Value) -> bool) -> Value {
    let mut last = Value::Null;
    for _ in 0..600 {
        let (status, body) = c.get("/backups").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        last = body["data"].clone();
        if ok(&last) {
            return last;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the backups never got there: {last:#}");
}

/// The last run of `kind`, when it ended.
fn ended<'a>(state: &'a Value, kind: &str) -> Option<&'a Value> {
    let runs = state["runs"].as_array().unwrap();
    runs.iter()
        .find(|r| r["kind"] == kind)
        .filter(|r| !r["finished_at"].is_null())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_starts_on_a_restored_backup() {
    let (db, flex) = (TestDb::create().await, TestDb::create().await);
    let folder = tempfile::tempdir().unwrap();
    let place = folder.path().to_str().unwrap();
    let opts = options(&db.name, &flex.name, place);
    let node = db.node_opts("one", SyncConfig::default(), opts).await;
    let admin = Client::admin(&node).await;
    for (name, mode) in [("page", "typed"), ("note", "flex")] {
        let fields = json!([{"name": "title", "type": "string"}]);
        let body = json!({"name": name, "mode": mode, "fields": fields});
        let (s, b) = admin.post("/schema/collections", body).await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
        let (s, b) = admin
            .post(&format!("/items/{name}"), json!({"title": "kept"}))
            .await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
    }

    // Nobody asked: the plan makes the first backup and tests it.
    until(&admin, |s| ended(s, "check").is_some()).await;
    let (s, b) = admin.post("/backups", json!({})).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{b}");
    let id = b["data"]["id"].clone();
    let state = until(&admin, |s| {
        ended(s, "backup").is_some_and(|r| r["id"] == id)
    })
    .await;
    let run = ended(&state, "backup").unwrap();
    assert_eq!(run["state"], "done", "{state:#}");
    assert_eq!(state["trouble"], Value::Null, "{state:#}");
    assert_eq!(state["storage"]["place"], place);
    let known = state["backups"].as_array().unwrap();
    assert_eq!(known.len(), 2);
    assert!(!known[1]["checked_at"].is_null() && known[1]["check_error"].is_null());
    let name = known[0]["name"].as_str().unwrap().to_string();
    assert_eq!(run["backup"], name);

    let (s, b) = admin
        .post(&format!("/backups/{name}/restore"), json!({}))
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{b}");
    let state = until(&admin, |s| ended(s, "restore").is_some()).await;
    let made = &ended(&state, "restore").unwrap()["result"];
    let restored = |part: usize| made[part]["database"].as_str().unwrap().to_string();
    let (main, side) = (restored(0), restored(1));

    // Who restored it is in the activity log.
    let (_, log) = admin.get("/activity?action=backup.restore").await;
    assert_eq!(log["data"][0]["item"], name, "{log}");
    node.shutdown(Duration::from_secs(5)).await;

    // Content, flex items, accounts and the backups themselves are there.
    let server = PgConnectOptions::from_str(&test_url()).unwrap();
    let pool = PgPool::connect_with(server.clone().database(&main))
        .await
        .unwrap();
    let opts = options(&main, &side, place);
    let new = Node::start_on(pool, "two".into(), SyncConfig::default(), opts)
        .await
        .unwrap();
    let admin = Client::admin(&new).await;
    for collection in ["page", "note"] {
        let (s, b) = admin.get(&format!("/items/{collection}")).await;
        assert_eq!(
            (s, &b["data"][0]["title"]),
            (StatusCode::OK, &json!("kept")),
            "{b}"
        );
    }
    until(&admin, |s| s["backups"].as_array().unwrap().len() == 2).await;
    new.shutdown(Duration::from_secs(5)).await;

    let clean = PgPool::connect_with(server).await.unwrap();
    for name in [main, side] {
        let sql = format!("DROP DATABASE {name} WITH (FORCE)");
        sqlx::query(AssertSqlSafe(sql))
            .execute(&clean)
            .await
            .unwrap();
    }
    db.cleanup().await;
    flex.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn who_may_do_what() {
    let db = TestDb::create().await;
    // Not set up.
    let node = db.node("one").await;
    let admin = Client::admin(&node).await;
    let (_, b) = admin.get("/backups").await;
    assert_eq!(b["data"]["set_up"], false);
    let (s, b) = admin.post("/backups", json!({})).await;
    assert_eq!(
        (s, &b["error"]["code"]),
        (StatusCode::CONFLICT, &json!("backups_not_set_up"))
    );
    assert_eq!(
        Client::new(&node).get("/backups").await.0,
        StatusCode::UNAUTHORIZED
    );

    // The plan.
    let mut plan = json!({"every": "week", "hour": 3, "weekday": 7, "keep_days": 30,
        "keep_months": 0, "check_weekly": false});
    let (s, b) = admin.put("/backups/plan", plan.clone()).await;
    assert_eq!(
        (s, &b["data"]["weekday"]),
        (StatusCode::OK, &json!(7)),
        "{b}"
    );
    plan["hour"] = json!(24);
    let (s, b) = admin.put("/backups/plan", plan).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{b}");
    assert_eq!(admin.get("/backups").await.1["data"]["plan"]["hour"], 3);

    // A token never typed a password.
    let (s, b) = admin.post("/tokens", json!({"name": "program"})).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let program = Client::bearer(&node, b["data"]["token"].as_str().unwrap());
    assert_eq!(program.get("/backups").await.0, StatusCode::OK);
    for name in ["x/restore", "x"] {
        let path = format!("/backups/{name}");
        let (s, b) = match name {
            "x" => program.delete(&path).await,
            _ => program.post(&path, json!({})).await,
        };
        assert_eq!(
            (s, &b["error"]["code"]),
            (StatusCode::FORBIDDEN, &json!("password_needed"))
        );
    }
    node.shutdown(Duration::from_secs(5)).await;
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_storage_that_is_gone_is_reported() {
    let (db, flex) = (TestDb::create().await, TestDb::create().await);
    let opts = options(&db.name, &flex.name, "/nowhere/at/all");
    let node = db.node_opts("one", SyncConfig::default(), opts).await;
    let admin = Client::admin(&node).await;
    let state = until(&admin, |s| ended(s, "backup").is_some()).await;
    let run = ended(&state, "backup").unwrap();
    assert_eq!(run["state"], "failed");
    assert!(run["error"].as_str().unwrap().contains("folder"), "{run}");
    assert_eq!(state["trouble"], "backup_failed");
    // It is not tried again all the time.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (_, b) = admin.get("/backups").await;
    assert_eq!(b["data"]["runs"].as_array().unwrap().len(), 1);
    let (_, health) = admin.get("/monitoring/health").await;
    let issues = health["data"]["issues"].to_string();
    assert!(issues.contains("backup_failed"), "{health}");
    node.shutdown(Duration::from_secs(5)).await;
    db.cleanup().await;
    flex.cleanup().await;
}
