//! The contract, tested through [`Connect`] on a real PostgreSQL. A new
//! connector or transport has to pass the same tests (ADR-036).

use std::{collections::HashMap, str::FromStr, sync::Arc};

use async_trait::async_trait;
use chrono::{Duration, Utc};
use contentera_audit::{Actor, AuditError, AuditService, Page, actions, versions::DraftVersion};
use contentera_connect::{
    Abilities, Author, Connect, Connector, Health, PostgresConnector, ReadRequest, SaveError,
    SavePackage, Saved, VisibleItems, Write,
};
use contentera_db::idempotency::{self, Begin, Effect, Keyed, Settings};
use contentera_query::{
    Filter, ItemKey, Operation, Output, QueryError, ReadOp, Record, Scope, SortSpec, Target,
    VarContext,
};
use contentera_schema::{
    ApplyOptions, Change, CollectionDef, FieldDef, FieldType, RelationDef, SchemaService,
    SchemaSnapshot, WorkflowMode,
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
        let mut page = CollectionDef::new("page", vec![field("title", FieldType::String)]);
        page.workflow = WorkflowMode::DraftPublish;
        for c in [author, post, page] {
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

    async fn save(&self, p: SavePackage) -> Result<Saved, SaveError> {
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

    async fn history(&self, collection: &str, key: &str) -> Vec<contentera_audit::Revision> {
        let page = Page::default();
        let audit = AuditService::new(self.pool.clone());
        audit.list_revisions(collection, key, page).await.unwrap().0
    }

    /// A new page, published.
    async fn page(&self, title: &str) -> Uuid {
        let op = json!({"op": "create", "collection": "page", "items": [{"title": title, "status": "draft"}]});
        let made = self.save(package(op)).await.unwrap().rows.remove(0);
        let id = made["id"].as_str().unwrap().parse().unwrap();
        self.save(publish(id, None)).await.unwrap();
        id
    }

    /// The page as visitors see it.
    async fn live(&self, id: Uuid) -> Record {
        let mut op = ReadOp::new("page");
        op.filter = Some(filter(json!({ "id": id })));
        self.read(op, Scope::default())
            .await
            .unwrap()
            .rows
            .remove(0)
    }

    async fn pending(&self, id: Uuid) -> Option<DraftVersion> {
        let mut found = self.connect.pending("page", &[id]).await.unwrap();
        found.remove(&id)
    }

    async fn actions(&self, id: Uuid) -> Vec<String> {
        sqlx::query_scalar("SELECT action FROM ochna_activity WHERE item_key = $1 ORDER BY id")
            .bind(id.to_string())
            .fetch_all(&self.pool)
            .await
            .unwrap()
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

fn write(collection: &str, write: Write) -> SavePackage {
    SavePackage {
        collection: collection.into(),
        write,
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

fn package(op: Value) -> SavePackage {
    let op: Operation = serde_json::from_value(op).unwrap();
    let collection = op.collection().to_string();
    write(&collection, Write::Items { op, expected: None })
}

fn create(items: Value) -> SavePackage {
    package(json!({"op": "create", "collection": "post", "items": items}))
}

fn update(target: Value, patch: Value) -> SavePackage {
    package(json!({"op": "update", "collection": "post", "target": target, "patch": patch}))
}

/// An edit of a page that expects the pending version `expected`.
fn edit(id: Uuid, patch: Value, expected: Option<i64>) -> SavePackage {
    let op = json!({"op": "update", "collection": "page", "target": {"id": id}, "patch": patch});
    let op = serde_json::from_value(op).unwrap();
    write("page", Write::Items { op, expected })
}

fn publish(id: Uuid, expected: Option<i64>) -> SavePackage {
    let target = Target::Id(id.into());
    write("page", Write::Publish { target, expected })
}

fn schedule(id: Uuid, patch: Value) -> SavePackage {
    let target = Target::Id(id.into());
    let patch = patch.as_object().cloned().unwrap();
    write("page", Write::Schedule { target, patch })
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
    let made = db.history("post", &id).await;
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].data.as_ref().unwrap()["secret"], "s");

    db.save(update(json!({ "id": id }), json!({"title": "b"})))
        .await
        .unwrap();
    let gone = json!({"op": "delete", "collection": "post", "target": {"ids": [id]}});
    let out = db.save(package(gone)).await;
    assert_eq!(out.unwrap().rows.len(), 1);
    let all = db.history("post", &id).await;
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
    let out = db.save(package(op)).await;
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

#[tokio::test]
async fn an_edit_of_a_published_item_waits_for_publishing() {
    let db = Db::create().await;
    let id = db.page("one").await;

    let saved = db.save(edit(id, json!({"title": "two"}), Some(0))).await;
    let saved = saved.unwrap();
    assert_eq!(saved.rows[0]["title"], "two", "the editor sees the draft");
    let first = saved.draft_version.unwrap();
    assert_eq!(db.live(id).await["title"], "one");
    assert_eq!(db.pending(id).await.unwrap().version, first);

    // Somebody who saw no draft, or an older one, does not overwrite it.
    for stale in [0, first + 1] {
        for p in [
            edit(id, json!({"title": "x"}), Some(stale)),
            publish(id, Some(stale)),
        ] {
            let e = db.save(p).await.unwrap_err();
            assert!(
                matches!(e, SaveError::VersionConflict { expected, current }
                    if expected == stale && current == first),
                "{e}"
            );
        }
    }

    db.save(publish(id, Some(first))).await.unwrap();
    assert_eq!(db.live(id).await["title"], "two");
    assert!(db.pending(id).await.is_none());
    // Publishing again changes nothing and logs nothing.
    assert!(db.save(publish(id, None)).await.unwrap().rows.is_empty());
    assert_eq!(
        db.actions(id).await,
        [
            actions::ITEM_CREATE,
            actions::ITEM_PUBLISH,
            actions::ITEM_DRAFT,
            actions::ITEM_PUBLISH
        ]
    );
    let last = db.history("page", &id.to_string()).await.remove(0);
    let delta = last.delta.unwrap();
    assert_eq!(delta["title"], "two", "compared with the published item");
    db.drop().await;
}

#[tokio::test]
async fn a_refused_draft_leaves_nothing_behind() {
    let db = Db::create().await;
    let id = db.page("one").await;
    let before = db.log_size().await;

    let mut p = edit(id, json!({"title": "two"}), None);
    p.validation = Some(filter(json!({"title": "one"})));
    let e = db.save(p).await.unwrap_err();
    assert!(matches!(e, SaveError::ValidationFailed { rows: 1 }));
    let mut p = edit(id, json!({"title": "two"}), None);
    p.scope.filter = Some(filter(json!({"title": "one"})));
    assert!(matches!(db.save(p).await, Err(SaveError::OutsideScope)));

    assert!(db.pending(id).await.is_none());
    assert_eq!(db.log_size().await, before);
    db.drop().await;
}

#[tokio::test]
async fn a_draft_can_be_discarded_or_folded_into_an_unpublished_item() {
    let db = Db::create().await;
    let id = db.page("one").await;
    let discard = |key: Uuid| {
        let key = key.into();
        write(
            "page",
            Write::Discard {
                key,
                expected: None,
            },
        )
    };
    let draft = db.save(edit(id, json!({"title": "two"}), None)).await;
    let version = draft.unwrap().draft_version;
    let gone = db.save(discard(id)).await.unwrap();
    assert_eq!(gone.draft_version, version);
    assert_eq!(db.save(discard(id)).await.unwrap(), Saved::default());
    let missing = db.save(discard(Uuid::new_v4())).await;
    assert!(matches!(missing, Err(SaveError::NotFound)));
    assert_eq!(db.live(id).await["title"], "one");

    db.save(edit(id, json!({"title": "three"}), None))
        .await
        .unwrap();
    let down = Write::Unpublish {
        target: Target::Id(id.into()),
        archive: true,
    };
    db.save(write("page", down)).await.unwrap();
    let row = db.live(id).await;
    assert_eq!(
        (&row["title"], &row["status"]),
        (&json!("three"), &json!("archived"))
    );
    assert!(db.pending(id).await.is_none());
    db.drop().await;
}

#[tokio::test]
async fn due_items_are_published_and_unpublished_once() {
    let db = Db::create().await;
    let id = db.page("one").await;
    let at = |minutes| (Utc::now() + Duration::minutes(minutes)).to_rfc3339();
    let nothing = db.save(schedule(id, json!({"publish_at": at(5)}))).await;
    assert!(matches!(nothing, Err(SaveError::NothingToPublish)));
    db.save(edit(id, json!({"title": "two"}), None))
        .await
        .unwrap();
    let wrong = json!({"publish_at": at(10), "unpublish_at": at(5)});
    let wrong = db.save(schedule(id, wrong)).await;
    assert!(matches!(wrong, Err(SaveError::ScheduleOrder)));
    let right = json!({"publish_at": at(5), "unpublish_at": at(10)});
    db.save(schedule(id, right)).await.unwrap();

    let run = async |minutes, due: Write| {
        let mut p = write("page", due);
        p.vars.now = Utc::now() + Duration::minutes(minutes);
        db.save(p).await.unwrap().rows.len()
    };
    assert_eq!(run(1, Write::PublishDue { limit: 10 }).await, 0);
    // Every node runs the schedule: one of them gets the item.
    let (a, b) = tokio::join!(
        run(6, Write::PublishDue { limit: 10 }),
        run(6, Write::PublishDue { limit: 10 })
    );
    assert_eq!(a + b, 1);
    assert_eq!(db.live(id).await["title"], "two");
    assert_eq!(run(6, Write::UnpublishDue { limit: 10 }).await, 0);
    assert_eq!(run(11, Write::UnpublishDue { limit: 10 }).await, 1);
    assert_eq!(db.live(id).await["status"], "draft");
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
    async fn pending(
        &self,
        _: &str,
        _: &[Uuid],
    ) -> Result<HashMap<Uuid, DraftVersion>, AuditError> {
        unreachable!("drafts were never declared")
    }
    async fn save(&self, _: &SchemaSnapshot, _: SavePackage) -> Result<Saved, SaveError> {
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
