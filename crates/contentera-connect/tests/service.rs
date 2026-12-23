//! Database Connect as a service with two copies: how a caller finds them,
//! and what it notices when one goes away.

use std::{net::SocketAddr, str::FromStr, sync::Arc, time::Duration};

use contentera_audit::Actor;
use contentera_connect::{
    Author, Certificate, Connector, Database, Duty, Host, PostgresConnector, ReadRequest,
    SavePackage, SchemaService, Service, ServiceToken, Write,
};
use contentera_core::Error;
use contentera_query::{ReadOp, Scope, VarContext};
use contentera_schema::{ApplyOptions, Change, CollectionDef, FieldDef, FieldType};
use serde_json::json;
use sqlx::{
    AssertSqlSafe, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};
use uuid::Uuid;

const BOUND: Duration = Duration::from_secs(10);

struct Copy {
    at: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<contentera_core::Result<()>>,
}

impl Copy {
    async fn stop(mut self) {
        let _ = self.stop.take().unwrap().send(());
        self.ended().await;
    }

    async fn ended(self) {
        let ended = tokio::time::timeout(BOUND, self.task).await;
        ended.expect("it stops in time").unwrap().unwrap();
    }
}

struct Db {
    admin: PgPool,
    pool: PgPool,
    name: String,
    token: ServiceToken,
}

impl Db {
    async fn create() -> Db {
        let url = std::env::var("TEST_DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres@127.0.0.1:5434/contentera".to_string());
        let base =
            PgConnectOptions::from_str(&contentera_db::normalize_database_url(&url)).unwrap();
        let pool = |max, options| {
            PgPoolOptions::new()
                .max_connections(max)
                .connect_with(options)
        };
        let admin = pool(1, base.clone()).await.unwrap();
        // Hex only, generated here: safe to interpolate.
        let name = format!("contentera_s_{}", Uuid::new_v4().simple());
        sqlx::query(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
            .execute(&admin)
            .await
            .unwrap();
        let pool = pool(20, base.database(&name)).await.unwrap();
        PostgresConnector::new(pool.clone())
            .migrate()
            .await
            .unwrap();
        let token = token();
        Db {
            admin,
            pool,
            name,
            token,
        }
    }

    async fn copy(&self, certificate: Option<Certificate>) -> Copy {
        let here = PostgresConnector::new(self.pool.clone());
        let schema = SchemaService::start(here.clone(), "service").await.unwrap();
        let host = Host::new(schema, here, self.token.clone()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(host.serve(listener, certificate, async {
            let _ = stopped.await;
        }));
        let stop = Some(stop);
        Copy { at, stop, task }
    }

    fn service(&self, copies: &[&Copy]) -> Service {
        Service {
            urls: copies.iter().map(|c| format!("http://{}", c.at)).collect(),
            token: self.token.clone(),
            ca: None,
            agents: false,
        }
    }

    async fn dial(&self, copies: &[&Copy]) -> Database {
        Database::dial(self.service(copies), BOUND).await.unwrap()
    }

    async fn drop(self) {
        self.pool.close().await;
        let sql = format!("DROP DATABASE \"{}\" WITH (FORCE)", self.name);
        sqlx::query(AssertSqlSafe(sql))
            .execute(&self.admin)
            .await
            .unwrap();
    }
}

fn token() -> ServiceToken {
    ServiceToken::parse(&Uuid::new_v4().simple().to_string()).unwrap()
}

/// A caller's schema service with the collection `post`.
async fn with_posts(db: &Database) -> SchemaService {
    let schema = SchemaService::start(db.clone(), "caller").await.unwrap();
    let post = CollectionDef::new("post", vec![FieldDef::new("title", FieldType::String)]);
    let made = schema
        .apply(Change::CreateCollection(post), ApplyOptions::default())
        .await
        .unwrap();
    assert!(made.applied);
    // The caller knows its own change at once.
    assert_eq!(schema.snapshot().version, made.version);
    schema
}

fn post(title: &str) -> SavePackage {
    let op = json!({"op": "create", "collection": "post", "items": [{"title": title}]});
    SavePackage {
        collection: "post".into(),
        write: Write::Items {
            op: serde_json::from_value(op).unwrap(),
            expected: None,
        },
        scope: Scope::default(),
        vars: VarContext::anonymous(),
        references: Vec::new(),
        validation: None,
        by: Author {
            actor: Actor::system(),
            ip: None,
            change_set: None,
        },
        claim: None,
    }
}

async fn posts(db: &Database, schema: &SchemaService) -> usize {
    let request = ReadRequest {
        op: ReadOp::new("post"),
        scope: Scope::default(),
        vars: VarContext::anonymous(),
    };
    let output = db.read(&schema.snapshot(), request).await.unwrap();
    output.rows.len()
}

#[tokio::test]
async fn a_caller_needs_the_token() {
    let db = Db::create().await;
    let copy = db.copy(None).await;
    let mut service = db.service(&[&copy]);
    service.token = token();
    // At once: waiting would not help.
    let refused = tokio::time::timeout(BOUND / 2, Database::dial(service, BOUND)).await;
    let Err(e) = refused.unwrap() else {
        panic!("a wrong token")
    };
    assert!(matches!(e, Error::Config(_)), "{e}");
    copy.stop().await;
    let nobody = db.service(&[]);
    let Err(e) = Database::dial(nobody, Duration::ZERO).await else {
        panic!("no address")
    };
    assert!(e.to_string().contains("no address"), "{e}");
    db.drop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_that_stops_loses_no_save_and_refuses_none() {
    let db = Db::create().await;
    let (a, b) = (db.copy(None).await, db.copy(None).await);
    let there = db.dial(&[&a, &b]).await;
    let schema = Arc::new(with_posts(&there).await);
    let writers = (0..8).map(|w| {
        let (there, schema) = (there.clone(), schema.clone());
        tokio::spawn(async move {
            let until = tokio::time::Instant::now() + Duration::from_secs(4);
            let mut saved = 0;
            while tokio::time::Instant::now() < until {
                let package = post(&format!("{w}-{saved}"));
                there.save(&schema.snapshot(), package).await.unwrap();
                saved += 1;
            }
            saved
        })
    });
    let writers: Vec<_> = writers.collect();
    tokio::time::sleep(Duration::from_millis(500)).await;
    a.stop().await;
    let mut saved = 0;
    for w in writers {
        saved += w.await.unwrap();
    }
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM c_post")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(stored, saved);
    assert!(posts(&there, &schema).await > 0);
    b.stop().await;
    // Nobody is left.
    let e = there.save(&schema.snapshot(), post("x")).await.unwrap_err();
    assert!(e.to_string().contains("database service"), "{e}");
    db.drop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_ends_with_its_caller_and_outlives_a_stop() {
    let db = Db::create().await;
    let (a, b) = (db.copy(None).await, db.copy(None).await);
    let there = db.dial(&[&a]).await;
    let schema = with_posts(&there).await;

    // Undone when the caller lets go of it, together with its lock.
    let mut left = there.session().await.unwrap();
    left.lock_schema().await.unwrap();
    left.save(&schema.snapshot(), &post("left")).await.unwrap();
    drop(left);
    let mut next = there.session().await.unwrap();
    next.lock_schema().await.unwrap();
    next.rollback().await.unwrap();
    assert_eq!(posts(&there, &schema).await, 0);

    // A stop waits for what is open.
    let mut open = there.session().await.unwrap();
    open.save(&schema.snapshot(), &post("kept")).await.unwrap();
    let stopping = tokio::spawn(a.stop());
    tokio::time::sleep(Duration::from_secs(2)).await;
    open.save(&schema.snapshot(), &post("too")).await.unwrap();
    open.commit().await.unwrap();
    stopping.await.unwrap();
    let there = db.dial(&[&b]).await;
    assert_eq!(posts(&there, &schema).await, 2);
    b.stop().await;
    db.drop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn duties_and_signals_move_to_the_other_copy() {
    let db = Db::create().await;
    let (a, b) = (db.copy(None).await, db.copy(None).await);
    let (only_a, both) = (db.dial(&[&a]).await, db.dial(&[&a, &b]).await);
    let mut lead = only_a.try_lead(Duty::Scheduler).await.unwrap().unwrap();
    assert!(lead.still_held().await);
    assert!(both.try_lead(Duty::Scheduler).await.unwrap().is_none());
    // One of the two hears through the copy that stops.
    let mut heard = [
        both.permission_signals().await.unwrap(),
        both.permission_signals().await.unwrap(),
    ];
    a.stop().await;
    assert!(!lead.still_held().await);
    let mut lead = both.try_lead(Duty::Scheduler).await.unwrap().unwrap();
    assert!(lead.still_held().await);
    // It may have missed something, and says so.
    let [x, y] = &mut heard;
    let moved = tokio::time::timeout(BOUND, async {
        tokio::select! { x = x.next() => x, y = y.next() => y }
    });
    assert!(moved.await.unwrap());
    sqlx::query("SELECT pg_notify('ochna_auth', '')")
        .execute(&db.pool)
        .await
        .unwrap();
    for h in &mut heard {
        assert!(tokio::time::timeout(BOUND, h.next()).await.unwrap());
    }
    drop((heard, lead));
    b.stop().await;
    db.drop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn listeners_do_not_use_up_the_connections() {
    let db = Db::create().await;
    let a = db.copy(None).await;
    let there = db.dial(&[&a]).await;
    let mut heard = Vec::new();
    for _ in 0..db.pool.options().get_max_connections() * 2 {
        heard.push(there.permission_signals().await.unwrap());
    }
    let mut other = there.review_signals().await.unwrap();
    there.health().await.unwrap();
    sqlx::query("SELECT pg_notify('ochna_auth', 'x')")
        .execute(&db.pool)
        .await
        .unwrap();
    for h in &mut heard {
        let text = tokio::time::timeout(BOUND, h.next_text()).await.unwrap();
        assert_eq!(text.as_deref(), Some("x"));
    }
    let silent = tokio::time::timeout(Duration::from_millis(200), other.next_text());
    assert!(silent.await.is_err(), "it hears its own channel only");
    drop((heard, other));
    a.stop().await;
    db.drop().await;
}

#[tokio::test]
async fn the_way_there_can_be_encrypted() {
    let db = Db::create().await;
    let made = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let certificate = Certificate {
        chain: made.cert.pem(),
        key: made.signing_key.serialize_pem(),
    };
    let copy = db.copy(Some(certificate)).await;
    let mut service = db.service(&[]);
    service.urls = vec![format!("https://localhost:{}", copy.at.port())];
    // Not signed by anybody the system trusts.
    let unknown = Database::dial(service.clone(), Duration::ZERO).await;
    assert!(unknown.is_err());
    service.ca = Some(made.cert.pem());
    let there = Database::dial(service, BOUND).await.unwrap();
    there.health().await.unwrap();
    drop(there);
    copy.stop().await;
    db.drop().await;
}
