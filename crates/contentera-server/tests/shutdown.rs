//! Graceful shutdown (task A4): a node whose background workers and requests
//! are busy still exits within the shutdown grace. `PgPool::close` waits for
//! every connection to come back, so the node must stop its tasks first (the
//! `LISTEN` connections in particular) and bound the wait.

mod common;

use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use axum::http::StatusCode;
use common::*;
use serde_json::json;
use sqlx::{Connection, PgConnection};

/// A collection with a publishing workflow, so the scheduler queries its table.
async fn workflow_collection(env: &Env) {
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "post", "workflow": "draft_publish",
                   "fields": [{"name": "title", "type": "string"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
}

/// Take an exclusive lock on the `post` table (`c_post`) in a transaction that stays
/// open: every query on it (the scheduler's, a request's) waits.
async fn lock_posts(url: &str) -> PgConnection {
    let mut c = PgConnection::connect(url).await.unwrap();
    sqlx::query("BEGIN").execute(&mut c).await.unwrap();
    sqlx::query("LOCK TABLE c_post IN ACCESS EXCLUSIVE MODE")
        .execute(&mut c)
        .await
        .unwrap();
    c
}

/// Wait until `n` sessions of this database wait for the lock.
async fn lock_waiters(url: &str, n: i64) {
    let pool = sqlx::PgPool::connect(url).await.unwrap();
    let waited = wait_until(Duration::from_secs(10), || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
            >= n
    })
    .await;
    pool.close().await;
    assert!(waited.is_some(), "{n} session(s) never waited for the lock");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_with_busy_workers_shuts_down_in_time() {
    let mut opts = test_options();
    opts.scheduler.interval = Some(Duration::from_millis(50));
    let env = Env::with_flex_options(opts).await;
    workflow_collection(&env).await;
    let url = env.db.url();

    // The scheduler is stuck on the lock, holding a connection, and so is a
    // request that will still be running when the grace period ends.
    let lock = lock_posts(&url).await;
    let admin = env.admin.clone();
    let stuck = tokio::spawn(async move { admin.get("/items/post").await });
    lock_waiters(&url, 2).await;

    let Env {
        db, flex_db, node, ..
    } = env;
    let pool = node.service.pool().clone();
    // Behind a service the connections are not this node's.
    let own = !node.service.db().is_remote();
    let started = Instant::now();
    let report = node.shutdown(Duration::from_secs(2)).await;
    let took = started.elapsed();
    assert!(took < Duration::from_secs(3), "shutdown took {took:?}");
    assert!(report.tasks_stopped, "{report:?}");
    // The request still holds its connection: the pool cannot be closed
    // cleanly, but the node does not wait for it.
    assert_eq!(report.pools_closed, !own, "{report:?}");
    assert_eq!(pool.is_closed(), own);

    drop(lock);
    let _ = stuck.await;
    db.cleanup().await;
    if let Some(f) = flex_db {
        f.cleanup().await;
    }
}

/// Without a stuck request every connection comes back: the `LISTEN` tasks
/// (schema sync, policy, flex registry) and the scheduler stop, and the
/// pools close well before the deadline.
#[tokio::test(flavor = "multi_thread")]
async fn a_busy_scheduler_is_stopped_and_the_pools_close() {
    let mut opts = test_options();
    opts.scheduler.interval = Some(Duration::from_millis(50));
    let env = Env::with_flex_options(opts).await;
    workflow_collection(&env).await;
    let url = env.db.url();
    let lock = lock_posts(&url).await;
    lock_waiters(&url, 1).await;

    let Env {
        db, flex_db, node, ..
    } = env;
    let started = Instant::now();
    let report = node.shutdown(Duration::from_secs(10)).await;
    let took = started.elapsed();
    assert!(report.tasks_stopped, "{report:?}");
    assert!(report.pools_closed, "{report:?}");
    assert!(took < Duration::from_secs(3), "shutdown took {took:?}");

    drop(lock);
    db.cleanup().await;
    if let Some(f) = flex_db {
        f.cleanup().await;
    }
}

/// The real binary: SIGTERM while the scheduler and a request are stuck on a
/// lock, and the process is gone within `CONTENTERA_SHUTDOWN_GRACE_SECS`.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn sigterm_exits_within_the_grace_period() {
    let env = Env::new().await;
    workflow_collection(&env).await;
    // anonymous callers may read posts, so the request below reaches the table
    env.permissions("public", json!([{"collection": "post", "action": "read"}]))
        .await;
    let url = env.db.url();
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let mut child = Command::new(env!("CARGO_BIN_EXE_contentera-server"))
        .env("DATABASE_URL", &url)
        .env("CONTENTERA_BIND", format!("127.0.0.1:{port}"))
        .env(
            "CONTENTERA_JWT_SECRET",
            "a-test-secret-that-is-long-enough-0123456789",
        )
        .env("CONTENTERA_SCHEDULER_INTERVAL_SECS", "1")
        .env("CONTENTERA_SHUTDOWN_GRACE_SECS", "3")
        .env_remove("CONTENTERA_ADMIN_DIR")
        .env("RUST_LOG", "info,sqlx=warn")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let ready = wait_until(Duration::from_secs(30), || async {
        std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
    })
    .await;
    assert!(ready.is_some(), "the server never listened");

    let lock = lock_posts(&url).await;
    // A request that waits for the locked table, so the server cannot drain
    // before the grace period ends; the scheduler waits too.
    let mut conn = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    conn.write_all(b"GET /items/post HTTP/1.1\r\nhost: localhost\r\n\r\n")
        .unwrap();
    lock_waiters(&url, 2).await;

    let started = Instant::now();
    let killed = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let exited = wait_until(Duration::from_secs(8), || {
        let done = child.try_wait().unwrap().is_some();
        async move { done }
    })
    .await;
    let took = started.elapsed();
    if exited.is_none() {
        let _ = child.kill();
    }
    let mut log = String::new();
    // the log goes to stdout
    if let Some(mut e) = child.stdout.take() {
        let _ = e.read_to_string(&mut log);
    }
    assert!(
        exited.is_some(),
        "still running {took:?} after SIGTERM\n{log}"
    );
    assert!(
        took < Duration::from_secs(4),
        "exited {took:?} after SIGTERM with a grace of 3 s\n{log}"
    );
    // it waited for the request, then gave up on it, and stopped anyway
    assert!(
        took >= Duration::from_secs(2),
        "exited after {took:?}\n{log}"
    );
    assert!(log.contains("requests still in flight"), "{log}");
    assert!(log.contains("shut down"), "{log}");

    drop(conn);
    drop(lock);
    env.cleanup().await;
}
