//! The contract, tested through [`Connect`] on a real PostgreSQL. A new
//! connector or transport has to pass the same tests (ADR-036).

use std::{str::FromStr, sync::Arc};

use async_trait::async_trait;
use contentera_audit::{Actor, AuditService, Page, actions};
use contentera_connect::{
    Abilities, ActivityNote, Connect, Connector, Health, PostgresConnector, ReadRequest, SaveError,
    SavePackage, VisibleItems,
};
use contentera_db::idempotency::{self, Begin, Effect, Keyed, Settings};
use contentera_query::{
    Filter, ItemKey, Operation, Output, QueryError, ReadOp, Scope, SortSpec, VarContext,
};
use contentera_schema::{
    ApplyOptions, Change, CollectionDef, FieldDef, FieldType, RelationDef, SchemaService,
    SchemaSnapshot,
};
use serde_json::{Value, json};
use sqlx::{
    AssertSqlSafe, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use uuid::Uuid;

struct Db {
    admin: PgPool,
    pool: PgPool,
    schema: SchemaService,
    connect: Connect,
    name: String,
}

impl Db {
    async fn create() -> Db {
        let url = std::env::var("TEST_DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres@127.0.0.1:5434/contentera".to_string());
        let base = PgConnectOptions::from_str(&contentera_db::normalize_database_url(&url))
            .expect("TEST_DATABASE_URL must be a valid postgres URL");
        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(base.clone())
            .await
            .unwrap_or_else(|e| panic!("cannot connect to test PostgreSQL at {url}: {e}"));
        // Hex only, generated here: safe to interpolate.
        let name = format!("contentera_c_{}", Uuid::new_v4().simple());
        sqlx::query(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
            .execute(&admin)
            .await
            .unwrap();
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect_with(base.database(&name))
            .await
            .unwrap();
        contentera_db::run_migrations(&pool).await.unwrap();
        contentera_audit::migrate(&pool).await.unwrap();
        let schema = SchemaService::start(pool.clone(), "test-node")
            .await
            .unwrap();
        let field = |n: &str, t| FieldDef::new(n, t);
        let author = CollectionDef::new("author", vec![field("name", FieldType::String)]);
        let post = CollectionDef::new(
            "post",
            vec![
                field("title", FieldType::String),
                field("secret", FieldType::String),
                field("rank", FieldType::Integer),
            ],
        )
        .with_relation(RelationDef::many_to_one("author", "author"));
        for c in [author, post] {
            schema
                .apply(Change::CreateCollection(c), ApplyOptions::default())
                .await
                .unwrap();
        }
        Db {
            connect: Connect::new(Arc::new(PostgresConnector::new(pool.clone()))),
            admin,
            pool,
            schema,
            name,
        }
    }

    async fn save(&self, p: SavePackage) -> Result<Output, SaveError> {
        self.connect.save(&self.schema.snapshot(), p).await
    }

    async fn read(&self, op: ReadOp, scope: Scope) -> Result<Output, QueryError> {
        let request = ReadRequest {
            op,
            scope,
            vars: VarContext::anonymous(),
        };
        self.connect.read(&self.schema.snapshot(), request).await
    }

    async fn titles(&self) -> Vec<Value> {
        let mut op = ReadOp::new("post");
        op.sort = vec![SortSpec::asc("title")];
        let out = self.read(op, Scope::default()).await.unwrap();
        out.rows.iter().map(|r| r["title"].clone()).collect()
    }

    async fn history(&self, key: &str) -> Vec<contentera_audit::Revision> {
        let page = Page::default();
        let audit = AuditService::new(self.pool.clone());
        audit.list_revisions("post", key, page).await.unwrap().0
    }

    async fn log_size(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM ochna_activity")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn drop(self) {
        self.pool.close().await;
        sqlx::query(AssertSqlSafe(format!(
            "DROP DATABASE \"{}\" WITH (FORCE)",
            self.name
        )))
        .execute(&self.admin)
        .await
        .unwrap();
    }
}

fn package(op: Value, action: &'static str, touched: &[&str]) -> SavePackage {
    let op: Operation = serde_json::from_value(op).unwrap();
    SavePackage {
        activity: ActivityNote {
            actor: Actor::system(),
            ip: None,
            collection: op.collection().to_string(),
            action,
            touched: touched.iter().map(ToString::to_string).collect(),
            change_set: None,
            before: Default::default(),
            extra: Default::default(),
        },
        op,
        scope: Scope::default(),
        vars: VarContext::anonymous(),
        references: Vec::new(),
        validation: None,
        claim: None,
    }
}

fn create(items: Value) -> SavePackage {
    let op = json!({"op": "create", "collection": "post", "items": items});
    package(op, actions::ITEM_CREATE, &[])
}

fn update(target: Value, patch: Value) -> SavePackage {
    let op = json!({"op": "update", "collection": "post", "target": target, "patch": patch});
    package(op, actions::ITEM_UPDATE, &["title"])
}

fn filter(v: Value) -> Filter {
    Filter::from_json(&v).unwrap()
}

#[tokio::test]
async fn a_save_writes_the_item_and_its_history_together() {
    let db = Db::create().await;
    let mut p = create(json!([{"title": "a", "secret": "s"}]));
    p.scope.readable_fields = Some(vec!["title".into()]);
    let row = db.save(p).await.unwrap().rows.remove(0);
    assert_eq!(row["title"], "a");
    assert!(!row.contains_key("secret"), "not readable for the caller");
    let id = row["id"].as_str().unwrap().to_string();
    let made = db.history(&id).await;
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].data.as_ref().unwrap()["secret"], "s");

    db.save(update(json!({ "id": id }), json!({"title": "b"})))
        .await
        .unwrap();
    let gone = json!({"op": "delete", "collection": "post", "target": {"ids": [id]}});
    let out = db.save(package(gone, actions::ITEM_DELETE, &[])).await;
    assert_eq!(out.unwrap().rows.len(), 1);
    let all = db.history(&id).await;
    assert_eq!(all.len(), 3);
    assert_eq!(all[1].delta, Some(json!({"title": "b"})));
    assert_eq!(all[0].data, None);
    assert!(db.titles().await.is_empty());

    // Nothing matched: no error and nothing in the log.
    let before = db.log_size().await;
    let none = update(json!({ "id": id }), json!({"title": "c"}));
    assert!(db.save(none).await.unwrap().rows.is_empty());
    assert_eq!(db.log_size().await, before);
    db.drop().await;
}

#[tokio::test]
async fn a_refused_save_leaves_nothing_behind() {
    let db = Db::create().await;
    let before = db.log_size().await;

    let mut p = create(json!([{"title": "in", "rank": 1}, {"title": "out", "rank": 9}]));
    p.scope.filter = Some(filter(json!({"rank": {"_lt": 5}})));
    assert!(matches!(db.save(p).await, Err(SaveError::OutsideScope)));

    let mut p = create(json!([{"title": "in", "rank": 1}, {"title": "out", "rank": 9}]));
    p.validation = Some(filter(json!({"rank": {"_lt": 5}})));
    let refused = db.save(p).await;
    assert!(matches!(
        refused,
        Err(SaveError::ValidationFailed { rows: 1 })
    ));

    // One bad row takes the whole batch with it.
    let refused = db
        .save(create(json!([{"title": "ok"}, {"rank": "x"}])))
        .await;
    assert!(matches!(refused, Err(SaveError::Query(e)) if e.code() == "invalid_value"));

    assert!(db.titles().await.is_empty());
    assert_eq!(db.log_size().await, before);
    db.drop().await;
}

#[tokio::test]
async fn a_hidden_reference_looks_like_a_missing_one() {
    let db = Db::create().await;
    let op = json!({"op": "create", "collection": "author", "items": [{"name": "x"}]});
    let out = db.save(package(op, actions::ITEM_CREATE, &[])).await;
    let author = out.unwrap().rows[0]["id"].as_str().unwrap().to_string();
    let with = |id: &str, visible: &str| {
        let mut p = create(json!([{"title": "t", "author_id": id}]));
        p.references = vec![VisibleItems {
            collection: "author".into(),
            ids: vec![id.to_string()],
            filter: filter(json!({"name": visible})),
            field: "author_id".into(),
            relation: "author".into(),
        }];
        p
    };
    let missing = Uuid::new_v4().to_string();
    let hidden = db.save(with(&author, "y")).await.unwrap_err().to_string();
    let absent = db.save(with(&missing, "x")).await.unwrap_err().to_string();
    assert_eq!(hidden, absent);
    assert!(hidden.contains("author_id"), "{hidden}");
    assert!(db.titles().await.is_empty());
    db.save(with(&author, "x")).await.unwrap();
    db.drop().await;
}

#[tokio::test]
async fn a_claim_that_a_retry_took_over_cannot_commit() {
    let db = Db::create().await;
    let req = Keyed {
        principal: "user:1",
        method: "POST",
        path: "/items/post",
        key: "k",
        fingerprint: vec![1],
    };
    let begun = idempotency::begin(&db.pool, &req, Settings::default(), Effect::None).await;
    let Begin::Claimed(claim) = begun.unwrap() else {
        panic!("a new key is claimed")
    };
    let mut p = create(json!([{"title": "kept"}]));
    p.claim = Some(claim.clone());
    db.save(p).await.unwrap();

    sqlx::query("UPDATE ochna_idempotency SET token = gen_random_uuid()")
        .execute(&db.pool)
        .await
        .unwrap();
    let mut p = create(json!([{"title": "late"}]));
    p.claim = Some(claim);
    assert!(matches!(db.save(p).await, Err(SaveError::Superseded)));
    assert_eq!(db.titles().await, [json!("kept")]);
    db.drop().await;
}

#[tokio::test]
async fn reads_keep_to_the_scope_and_ids_to_their_kind() {
    let db = Db::create().await;
    db.save(create(
        json!([{"title": "a"}, {"title": "b"}, {"title": "c"}]),
    ))
    .await
    .unwrap();
    let mut op = ReadOp::new("post");
    op.total_count = true;
    op.limit = 1;
    let scope = Scope {
        filter: Some(filter(json!({"title": {"_neq": "b"}}))),
        ..Scope::default()
    };
    let out = db.read(op, scope).await.unwrap();
    assert_eq!((out.rows.len(), out.total_count), (1, Some(2)));

    for key in [ItemKey::Int(7), ItemKey::Text("sku-7".into())] {
        let refused = db.save(update(json!({ "id": key }), json!({"title": "x"})));
        let e = refused.await.unwrap_err();
        assert!(matches!(e, SaveError::Query(e) if e.code() == "invalid_value"));
    }
    assert!(db.connect.health().await.unwrap().connections > 0);
    db.drop().await;
}

/// A database that declares almost nothing and must never be asked for more.
struct Small(Abilities);

#[async_trait]
impl Connector for Small {
    fn abilities(&self) -> &Abilities {
        &self.0
    }
    async fn health(&self) -> Result<Health, QueryError> {
        unreachable!()
    }
    async fn read(&self, _: &SchemaSnapshot, r: ReadRequest) -> Result<Output, QueryError> {
        assert!(r.op.sort.is_empty(), "sorting was never declared");
        Ok(Output {
            rows: Vec::new(),
            total_count: None,
        })
    }
    async fn save(&self, _: &SchemaSnapshot, _: SavePackage) -> Result<Output, SaveError> {
        unreachable!("saving was never declared")
    }
}

#[tokio::test]
async fn a_connector_is_never_asked_for_more_than_it_declared() {
    let connect = Connect::new(Arc::new(Small(Abilities::default())));
    let schema = SchemaSnapshot::default();
    let mut request = ReadRequest {
        op: ReadOp::new("post"),
        scope: Scope::default(),
        vars: VarContext::anonymous(),
    };
    connect.read(&schema, request.clone()).await.unwrap();
    request.op.sort = vec![SortSpec::asc("title")];
    let e = connect.read(&schema, request).await.unwrap_err();
    assert_eq!(e.code(), "not_supported");
    let e = connect.save(&schema, create(json!([{}]))).await;
    assert!(matches!(e, Err(SaveError::Query(e)) if e.code() == "not_supported"));
}
