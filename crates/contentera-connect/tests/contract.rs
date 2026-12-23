//! The contract, tested through [`Connect`] on a real PostgreSQL. A new
//! connector or transport has to pass the same tests (ADR-036).

use contentera_connect::LogError;
use std::{collections::HashMap, str::FromStr, sync::Arc};

use async_trait::async_trait;
use chrono::{Duration, Utc};
use contentera_audit::{Actor, Page, actions, versions::DraftVersion};
use contentera_connect::idempotency::{Begin, Claim, Effect, Keyed, Settings};
use contentera_connect::{
    Abilities, Author, Connect, Connector, Database, Health, PostgresConnector, ReadRequest,
    SaveError, SavePackage, Saved, SchemaService, VisibleItems, Write,
    change_sets::{AppliedOp, ChangeSetQuery, NewChangeSet, PlanRow},
};
use contentera_flex::{AttributeSpec, CollectionOptions, FlexStore};
use contentera_query::{
    Filter, ItemKey, Operation, Output, QueryError, ReadOp, Record, Scope, SortSpec, Target,
    VarContext,
};
use contentera_schema::{
    ApplyOptions, Change, CollectionDef, CollectionMode, FieldDef, FieldStorage, FieldType,
    RelationDef, SchemaSnapshot, WorkflowMode,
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
    schema: Arc<SchemaSnapshot>,
    connect: Connect,
    /// The flex database, in the tests that need one.
    flex: Option<FlexStore>,
    names: Vec<String>,
}

/// A new, empty database.
async fn database(admin: &PgPool, base: &PgConnectOptions) -> (String, PgPool) {
    // Hex only, generated here: safe to interpolate.
    let name = format!("contentera_c_{}", Uuid::new_v4().simple());
    sqlx::query(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
        .execute(admin)
        .await
        .unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(4)
        .connect_with(base.clone().database(&name))
        .await
        .unwrap();
    (name, pool)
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
        let (name, pool) = database(&admin, &base).await;
        contentera_db::run_migrations(&pool).await.unwrap();
        contentera_connect::log::migrate(&pool).await.unwrap();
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
            connect: Connect::new(Arc::new(Database::new(pool.clone()))),
            admin,
            pool,
            schema: schema.snapshot(),
            flex: None,
            names: vec![name],
        }
    }

    /// The titles of the pages are kept where `mode` keeps them.
    async fn with_pages(mode: CollectionMode) -> Db {
        let mut db = Db::create().await;
        if mode == CollectionMode::Typed {
            return db;
        }
        let base = db.pool.connect_options();
        let (name, pool) = database(&db.admin, &base).await;
        db.names.push(name);
        contentera_flex::migrate(&pool).await.unwrap();
        let store = FlexStore::new(pool, std::time::Duration::from_secs(1));
        // What the schema service does for a real one.
        let mut schema = SchemaSnapshot::clone(&db.schema);
        let page = schema.collections.get_mut("page").unwrap();
        page.mode = mode;
        if mode == CollectionMode::Hybrid {
            let title = page.fields.iter_mut().find(|f| f.name == "title");
            title.unwrap().storage = FieldStorage::Flex;
        }
        let options = CollectionOptions::default();
        store.create_collection("page", options).await.unwrap();
        for f in page.flex_fields() {
            let spec = AttributeSpec::new(&f.name, f.field_type);
            store.define_attribute("page", spec).await.unwrap();
        }
        db.schema = Arc::new(schema);
        let main = Database::new(db.pool.clone()).with_flex(Some(store.clone()));
        db.connect = Connect::new(Arc::new(main));
        db.flex = Some(store);
        db
    }

    async fn save(&self, p: SavePackage) -> Result<Saved, SaveError> {
        self.connect.save(&self.schema, p).await
    }

    async fn read(&self, op: ReadOp, scope: Scope) -> Result<Output, QueryError> {
        let request = ReadRequest {
            op,
            scope,
            vars: VarContext::anonymous(),
        };
        self.connect.read(&self.schema, request).await
    }

    async fn titles(&self) -> Vec<Value> {
        let mut op = ReadOp::new("post");
        op.sort = vec![SortSpec::asc("title")];
        let out = self.read(op, Scope::default()).await.unwrap();
        out.rows.iter().map(|r| r["title"].clone()).collect()
    }

    async fn history(&self, collection: &str, key: &str) -> Vec<contentera_audit::Revision> {
        let page = Page::default();
        let audit = contentera_connect::ActivityLog::new(self.pool.clone());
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

    /// The claim of a request with an idempotency key.
    async fn claim(&self) -> Claim {
        self.claim_key("k").await
    }

    async fn claim_key(&self, key: &str) -> Claim {
        let req = Keyed {
            principal: "user:1",
            method: "POST",
            path: "/items/post",
            key,
            fingerprint: vec![1],
        };
        let begun = Database::new(self.pool.clone())
            .begin_keyed(&req, Settings::default(), Effect::None)
            .await;
        let Begin::Claimed(claim) = begun.unwrap() else {
            panic!("a new key is claimed")
        };
        claim
    }

    /// What the store knows of the one keyed request.
    async fn effect(&self) -> String {
        sqlx::query_scalar("SELECT effect FROM ochna_idempotency")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// A retry takes every claim over.
    async fn take_over(&self) {
        sqlx::query("UPDATE ochna_idempotency SET token = gen_random_uuid()")
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn log_size(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM ochna_activity")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn drop(self) {
        self.pool.close().await;
        for name in self.names {
            let sql = format!("DROP DATABASE \"{name}\" WITH (FORCE)");
            sqlx::query(AssertSqlSafe(sql))
                .execute(&self.admin)
                .await
                .unwrap();
        }
    }
}

const MODES: [CollectionMode; 3] = [
    CollectionMode::Typed,
    CollectionMode::Flex,
    CollectionMode::Hybrid,
];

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
    let claim = db.claim().await;
    let mut p = create(json!([{"title": "kept"}]));
    p.claim = Some(claim.clone());
    db.save(p).await.unwrap();

    db.take_over().await;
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
    for mode in MODES {
        let db = Db::with_pages(mode).await;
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
}

#[tokio::test]
async fn a_refused_draft_leaves_nothing_behind() {
    for mode in MODES {
        let db = Db::with_pages(mode).await;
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
}

#[tokio::test]
async fn a_draft_can_be_discarded_or_folded_into_an_unpublished_item() {
    for mode in MODES {
        let db = Db::with_pages(mode).await;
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
}

#[tokio::test]
async fn due_items_are_published_and_unpublished_once() {
    for mode in MODES {
        let db = Db::with_pages(mode).await;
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
}

/// The commit that removes a draft is held up, so that the one of the flex
/// database is long done when the next in line looks at the draft.
#[tokio::test]
async fn a_draft_is_published_once_however_many_try() {
    for mode in MODES {
        let db = Db::with_pages(mode).await;
        sqlx::raw_sql(
            "CREATE FUNCTION slow() RETURNS trigger LANGUAGE plpgsql AS \
               'BEGIN PERFORM pg_sleep(0.3); RETURN NULL; END'; \
             CREATE CONSTRAINT TRIGGER slow AFTER DELETE ON ochna_item_drafts \
               DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION slow()",
        )
        .execute(&db.pool)
        .await
        .unwrap();
        let id = db.page("one").await;
        db.save(edit(id, json!({"title": "two"}), None))
            .await
            .unwrap();
        let (a, b, c, d) = tokio::join!(
            db.save(publish(id, None)),
            db.save(publish(id, None)),
            db.save(publish(id, None)),
            db.save(publish(id, None)),
        );
        let changed: usize = [a, b, c, d].map(|r| r.unwrap().rows.len()).iter().sum();
        assert_eq!(changed, 1, "{mode:?}");
        assert_eq!(db.live(id).await["title"], "two");
        db.drop().await;
    }
}

#[tokio::test]
async fn a_collection_with_a_flex_part_needs_the_flex_database() {
    for mode in [CollectionMode::Flex, CollectionMode::Hybrid] {
        let mut db = Db::with_pages(mode).await;
        let id = db.page("one").await;
        let down = |e: QueryError| assert!(matches!(e, QueryError::Unavailable(_)), "{e}");
        let refused = async |db: &Db| {
            let read = db.read(ReadOp::new("page"), Scope::default()).await;
            down(read.unwrap_err());
            let Err(SaveError::Query(e)) = db.save(publish(id, None)).await else {
                panic!("a save without the flex database")
            };
            down(e);
            // The others do not notice.
            assert!(db.titles().await.is_empty());
        };
        let flex = db.flex.take().unwrap();
        flex.set_available(false);
        refused(&db).await;
        flex.set_available(true);
        assert_eq!(db.live(id).await["title"], "one");
        // Not a `Database`: a service has the schema that is stored, where the
        // page is still a typed one.
        db.connect = Connect::new(Arc::new(PostgresConnector::new(db.pool.clone())));
        refused(&db).await;
        db.drop().await;
    }
}

#[tokio::test]
async fn a_flex_save_marks_its_claim_before_it_commits() {
    // Without drafts everything but the log is in the flex database.
    let mut db = Db::with_pages(CollectionMode::Flex).await;
    let mut schema = SchemaSnapshot::clone(&db.schema);
    schema.collections.get_mut("page").unwrap().workflow = WorkflowMode::None;
    db.schema = Arc::new(schema);
    let claim = db.claim().await;
    let make = |title: &str| {
        let op = json!({"op": "create", "collection": "page", "items": [{"title": title}]});
        let mut p = package(op);
        p.claim = Some(claim.clone());
        p
    };
    db.save(make("kept")).await.unwrap();
    db.take_over().await;
    let late = db.save(make("late")).await;
    assert!(matches!(late, Err(SaveError::Superseded)));
    let out = db.read(ReadOp::new("page"), Scope::default()).await;
    let rows = out.unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["title"], "kept");
    assert_eq!(
        db.log_size().await,
        1,
        "only the save that happened is logged"
    );
    db.drop().await;
}

/// More of them than the pool has connections: one that needed a second
/// connection would wait for those that wait for its item.
#[tokio::test]
async fn many_keyed_saves_of_one_item_do_not_block_each_other() {
    for mode in MODES {
        let db = Db::with_pages(mode).await;
        let id = db.page("one").await;
        let mut saves = Vec::new();
        for n in 0..12 {
            let mut p = edit(id, json!({ "title": n.to_string() }), None);
            p.claim = Some(db.claim_key(&n.to_string()).await);
            let (connect, schema) = (db.connect.clone(), db.schema.clone());
            saves.push(tokio::spawn(async move {
                connect.save(&schema, p).await.map(drop)
            }));
        }
        let all = async {
            for s in saves {
                s.await.unwrap().unwrap();
            }
        };
        let done = tokio::time::timeout(std::time::Duration::from_secs(20), all).await;
        assert!(done.is_ok(), "{mode:?}: the saves wait for each other");
        db.drop().await;
    }
}

/// Both kinds of flex saves need a connection of each database. If they took
/// them in different orders, each kind could hold all of one pool.
#[tokio::test(flavor = "multi_thread")]
async fn flex_saves_with_and_without_drafts_do_not_block_each_other() {
    let db = Db::with_pages(CollectionMode::Flex).await;
    let mut plain = SchemaSnapshot::clone(&db.schema);
    plain.collections.get_mut("page").unwrap().workflow = WorkflowMode::None;
    let schemas = [db.schema.clone(), Arc::new(plain)];
    let mut saves = Vec::new();
    for n in 0..200 {
        let make = json!({"op": "create", "collection": "page", "items": [{"title": "x"}]});
        let (connect, schema) = (db.connect.clone(), schemas[n % 2].clone());
        saves.push(tokio::spawn(async move {
            connect.save(&schema, package(make)).await.map(drop)
        }));
    }
    let all = async {
        for s in saves {
            s.await.unwrap().unwrap();
        }
    };
    let done = tokio::time::timeout(std::time::Duration::from_secs(20), all).await;
    assert!(done.is_ok(), "the saves wait for each other");
    db.drop().await;
}

#[tokio::test]
async fn a_refused_save_gives_its_key_back() {
    for mode in MODES {
        let db = Db::with_pages(mode).await;
        let id = db.page("one").await;
        let title = json!({"title": "two"});
        db.save(edit(id, title, None)).await.unwrap();
        let claim = db.claim().await;
        let with = |mut p: SavePackage| {
            p.claim = Some(claim.clone());
            p
        };
        let stale = db.save(with(publish(id, Some(99)))).await;
        assert!(matches!(stale, Err(SaveError::VersionConflict { .. })));
        assert_eq!(db.effect().await, "none", "{mode:?}");

        // Not when an earlier save of the same request did something.
        let make = json!({"op": "create", "collection": "page", "items": [{"title": "a"}]});
        db.save(with(package(make))).await.unwrap();
        let stale = db.save(with(publish(id, Some(99)))).await;
        assert!(matches!(stale, Err(SaveError::VersionConflict { .. })));
        assert_eq!(db.effect().await, "committed", "{mode:?}");
        db.drop().await;
    }
}

#[tokio::test]
async fn a_session_commits_all_of_its_writes_or_none() {
    for mode in MODES {
        let db = Db::with_pages(mode).await;
        let main = Database::new(db.pool.clone()).with_flex(db.flex.clone());
        let id = db.page("one").await;
        let logged = db.log_size().await;
        let delete =
            || package(json!({"op": "delete", "collection": "page", "target": {"id": id}}));
        let make = |title: &str| {
            package(json!({"op": "create", "collection": "page", "items": [{"title": title}]}))
        };
        let pages = async || {
            let out = db.read(ReadOp::new("page"), Scope::default()).await;
            let mut titles: Vec<String> = Vec::new();
            for row in out.unwrap().rows {
                titles.push(row["title"].as_str().unwrap().to_string());
            }
            titles.sort();
            titles
        };

        // Dropped: nothing happened.
        let mut session = main.session().await.unwrap();
        session.save(&db.schema, &make("two")).await.unwrap();
        session.save(&db.schema, &delete()).await.unwrap();
        drop(session);
        assert_eq!(pages().await, ["one"], "{mode:?}");

        // What a trial and a taken back step wrote is gone, the rest is there.
        let mut session = main.session().await.unwrap();
        session.lock_schema().await.unwrap();
        session.begin_trial().await.unwrap();
        session.save(&db.schema, &make("trial")).await.unwrap();
        session.end_trial().await.unwrap();
        session.savepoint("SAVEPOINT", "step").await.unwrap();
        session.save(&db.schema, &make("step")).await.unwrap();
        session
            .savepoint("ROLLBACK TO SAVEPOINT", "step")
            .await
            .unwrap();
        session.save(&db.schema, &make("two")).await.unwrap();
        let before = session.read_item(&db.schema, "page", id, None).await;
        let before = before.unwrap().unwrap();
        assert_eq!(before["title"], "one");
        session.save(&db.schema, &delete()).await.unwrap();
        session.prepare().await.unwrap();
        session.commit().await.unwrap();
        assert_eq!(pages().await, ["two"], "{mode:?}");
        assert_eq!(db.log_size().await, logged + 2, "{mode:?}");

        // The deleted item comes back as it was.
        let by = make("x").by;
        let mut session = main.session().await.unwrap();
        session
            .restore(&db.schema, "page", &before, by, None)
            .await
            .unwrap();
        session.prepare().await.unwrap();
        session.commit().await.unwrap();
        assert_eq!(db.live(id).await, before, "{mode:?}");
        let redo: i64 = sqlx::query_scalar("SELECT count(*) FROM ochna_hybrid_redo")
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(redo, 0, "{mode:?}: nothing is left to repeat");
        db.drop().await;
    }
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
    async fn pending(&self, _: &str, _: &[Uuid]) -> Result<HashMap<Uuid, DraftVersion>, LogError> {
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

/// A set is decided once, whoever comes first, and its id is used once.
#[tokio::test]
async fn a_stored_change_set_is_decided_once() {
    let db = Db::create().await;
    contentera_connect::change_sets::migrate(&db.pool)
        .await
        .unwrap();
    let main = Database::new(db.pool.clone());
    let (id, by) = (Uuid::new_v4(), Uuid::new_v4());
    let set = || NewChangeSet {
        id,
        title: "one",
        reason: "",
        status: "proposed",
        author_kind: "user",
        author_id: by,
        on_behalf_of: None,
        autonomy: None,
        undo_of: None,
        plan: PlanRow {
            base_schema_version: 1,
            risk: "instant",
            plan: json!({"ops": 2}),
            decision: json!({}),
            error: None,
            classes: vec!["instant", "rewrite"],
        },
        ops: vec![
            ("item_create", json!({"n": 1})),
            ("schema", json!({"n": 2})),
        ],
    };
    let mut session = main.session().await.unwrap();
    assert!(session.add_change_set(set()).await.unwrap());
    session.commit().await.unwrap();
    let mut session = main.session().await.unwrap();
    assert!(!session.add_change_set(set()).await.unwrap());
    session.rollback().await.unwrap();

    let stored = main.change_set(id).await.unwrap().unwrap();
    let ops: Vec<_> = stored.ops.iter().map(|o| (o.seq, &*o.class)).collect();
    assert_eq!(ops, [(0, "instant"), (1, "rewrite")]);

    let mut session = main.session().await.unwrap();
    let locked = session.lock_change_set(id).await.unwrap().unwrap();
    assert_eq!(locked.status, "proposed");
    let done = vec![AppliedOp {
        seq: 0,
        class: "instant",
        inverse: Some(json!([])),
    }];
    session
        .change_set_applied(id, Some(by), 2, "rewrite", done)
        .await
        .unwrap();
    session.commit().await.unwrap();

    // Too late to reject it or to call it failed; undone only once.
    main.change_set_failed(id, "late", None).await.unwrap();
    let mut session = main.session().await.unwrap();
    assert!(!session.reject_change_set(id, by, None).await.unwrap());
    let stored = main.change_set(id).await.unwrap().unwrap();
    assert_eq!((&*stored.status, stored.error), ("applied", None));
    assert_eq!(stored.ops[0].inverse, Some(json!([])));
    assert!(session.change_set_undone(id).await.unwrap());
    assert!(!session.change_set_undone(id).await.unwrap());
    session.commit().await.unwrap();

    // The agents of a person count as theirs.
    let mine = |people| ChangeSetQuery {
        people,
        limit: 10,
        ..ChangeSetQuery::default()
    };
    let count = async |q| main.change_sets(q).await.unwrap().len();
    assert_eq!(count(mine([Some(by), None])).await, 1);
    assert_eq!(count(mine([None, Some(Uuid::new_v4())])).await, 0);
    db.drop().await;
}
