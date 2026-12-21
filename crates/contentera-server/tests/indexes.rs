//! Indexes declared in the schema (ADR-027) against a real PostgreSQL: the
//! schema API, the concurrent build and its clean-up, change sets with undo,
//! and EXPLAIN of a filtered, sorted list with and without the index.

mod common;

use axum::http::StatusCode;
use common::{Env, index_exists};
use contentera_query::{Filter, Operation, ReadOp, Scope, SortSpec, VarContext, bind_all, compile};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn index_valid(pool: &PgPool, name: &str) -> Option<bool> {
    sqlx::query_scalar(
        "SELECT i.indisvalid FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid \
         WHERE c.relname = $1",
    )
    .bind(name)
    .fetch_optional(pool)
    .await
    .unwrap()
}

async fn invalid_indexes(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM pg_index WHERE NOT indisvalid")
        .fetch_one(pool)
        .await
        .unwrap()
}

fn indexes_of(schema: &Value, collection: &str) -> Value {
    schema["collections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == collection)
        .unwrap()
        .get("indexes")
        .cloned()
        .unwrap_or(Value::Null)
}

#[tokio::test(flavor = "multi_thread")]
async fn indexes_through_the_schema_api() {
    let env = Env::new().await;
    let pool = env.node.service.pool().clone();
    let c = &env.admin;

    // Declared with the collection: built with the table, instant.
    let (s, b) = c
        .post(
            "/schema/collections",
            json!({
                "name": "post",
                "fields": [
                    {"name": "title", "type": "string"},
                    {"name": "score", "type": "integer"},
                    {"name": "body", "type": "text"}
                ],
                "indexes": [{"name": "by_title", "fields": ["title"]}]
            }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert_eq!(b["class"], "instant");
    assert!(index_exists(&pool, "c_post_by_title_ix").await);
    let (_, schema) = c.get("/schema").await;
    assert_eq!(
        indexes_of(&schema, "post"),
        json!([{"id": indexes_of(&schema, "post")[0]["id"], "name": "by_title", "fields": ["title"]}])
    );

    // On an existing table: rewrite, so it needs confirm; built concurrently.
    let top = json!({"name": "top", "fields": ["-score"]});
    let (s, b) = c
        .post("/schema/collections/post/indexes?dry_run=true", top.clone())
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["operations"][0]["concurrently"], true, "{b}");
    assert_eq!(
        b["operations"][0]["sql"][0],
        r#"CREATE INDEX CONCURRENTLY "c_post_top_ix" ON "c_post" ("score" DESC, "id" ASC)"#
    );
    let (s, b) = c
        .post("/schema/collections/post/indexes", top.clone())
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert_eq!(b["error"]["code"], "confirmation_required");
    assert!(!index_exists(&pool, "c_post_top_ix").await);
    let (s, b) = c
        .post(
            "/schema/collections/post/indexes",
            json!({"name": "top", "fields": ["-score"], "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert_eq!(b["class"], "rewrite");
    assert_eq!(index_valid(&pool, "c_post_top_ix").await, Some(true));
    // journaled like any DDL
    let journaled: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ochna_migrations WHERE operation = 'create_index' \
         AND sql_text LIKE 'CREATE INDEX CONCURRENTLY%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(journaled, 1);

    // Refusals.
    for (body, status) in [
        (
            json!({"name": "top", "fields": ["title"], "confirm": true}),
            StatusCode::CONFLICT,
        ),
        (
            json!({"name": "x", "fields": ["nope"], "confirm": true}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"name": "x", "fields": ["body"], "confirm": true}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"name": "x", "fields": [], "confirm": true}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"name": "X", "fields": ["title"], "confirm": true}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let (s, b) = c
            .post("/schema/collections/post/indexes", body.clone())
            .await;
        assert_eq!(s, status, "{body}: {b}");
    }
    let (s, _) = c
        .post(
            "/schema/collections/nope/indexes",
            json!({"name": "x", "fields": ["title"], "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The shortcut on a field, then a rename that the indexes follow.
    let (s, b) = c
        .patch(
            "/schema/collections/post/fields/score",
            json!({"indexed": true, "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["operations"][0]["concurrently"], true, "{b}");
    assert_eq!(index_valid(&pool, "c_post_score_idx").await, Some(true));
    let (s, b) = c
        .patch(
            "/schema/collections/post/fields/score",
            json!({"name": "points"}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(index_exists(&pool, "c_post_points_idx").await);
    assert!(index_exists(&pool, "c_post_top_ix").await);
    let (_, schema) = c.get("/schema").await;
    assert_eq!(indexes_of(&schema, "post")[1]["fields"], json!(["-points"]));
    let points = schema["collections"][0]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "points")
        .unwrap()
        .clone();
    assert_eq!(points["indexed"], true);
    // A field in a declared index cannot be dropped.
    let (s, b) = c
        .delete("/schema/collections/post/fields/points?confirm=true")
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");
    assert!(
        b["error"]["message"]
            .as_str()
            .unwrap()
            .contains("index 'top'")
    );

    // Dropping is instant.
    let (s, b) = c.delete("/schema/collections/post/indexes/top").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["class"], "instant");
    assert!(!index_exists(&pool, "c_post_top_ix").await);
    let (s, _) = c.delete("/schema/collections/post/indexes/top").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, b) = c
        .patch(
            "/schema/collections/post/fields/points",
            json!({"indexed": false}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(!index_exists(&pool, "c_post_points_idx").await);

    // A unique index over duplicates fails in the concurrent build: nothing
    // is left behind, the registry is unchanged, and the next try works.
    for t in ["same", "same"] {
        let (s, _) = c.post("/items/post", json!({"title": t})).await;
        assert_eq!(s, StatusCode::CREATED);
    }
    let version = env.node.service.snapshot().version;
    let (s, b) = c
        .post(
            "/schema/collections/post/indexes",
            json!({"name": "one_title", "fields": ["title"], "unique": true, "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert_eq!(b["error"]["code"], "migration_failed", "{b}");
    assert_eq!(index_valid(&pool, "c_post_one_title_ix").await, None);
    assert_eq!(invalid_indexes(&pool).await, 0);
    assert_eq!(env.node.service.snapshot().version, version);
    sqlx::query("DELETE FROM c_post")
        .execute(&pool)
        .await
        .unwrap();
    let (s, b) = c
        .post(
            "/schema/collections/post/indexes",
            json!({"name": "one_title", "fields": ["title"], "unique": true, "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let (s, b) = c.post("/items/post", json!({"title": "a"})).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let (s, _) = c.post("/items/post", json!({"title": "a"})).await;
    assert_eq!(s, StatusCode::CONFLICT);

    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn leftovers_of_interrupted_builds_are_dropped() {
    let env = Env::new().await;
    let pool = env.node.service.pool().clone();
    env.collection("post", json!([{"name": "title", "type": "string"}]))
        .await;
    for _ in 0..2 {
        env.admin.post("/items/post", json!({"title": "x"})).await;
    }
    // What a failed (or killed) concurrent build leaves: an INVALID index.
    let e = sqlx::query("CREATE UNIQUE INDEX CONCURRENTLY c_post_left_ix ON c_post (title)")
        .execute(&pool)
        .await;
    assert!(e.is_err());
    assert_eq!(index_valid(&pool, "c_post_left_ix").await, Some(false));
    assert_eq!(
        env.node.service.drop_invalid_indexes().await.unwrap(),
        Some(1)
    );
    assert_eq!(index_valid(&pool, "c_post_left_ix").await, None);

    // A finished index that never reached the registry (the request was cut
    // off between the build and the registry commit) is rebuilt in place.
    sqlx::query("CREATE INDEX c_post_top_ix ON c_post (title)")
        .execute(&pool)
        .await
        .unwrap();
    let (s, b) = env
        .admin
        .post(
            "/schema/collections/post/indexes",
            json!({"name": "top", "fields": ["-title"], "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let def: String =
        sqlx::query_scalar("SELECT indexdef FROM pg_indexes WHERE indexname = 'c_post_top_ix'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(def.contains("title DESC"), "{def}");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn indexes_through_change_sets_with_undo() {
    let env = Env::new().await;
    let pool = env.node.service.pool().clone();
    let c = &env.admin;
    env.collection(
        "post",
        json!([{"name": "title", "type": "string"}, {"name": "score", "type": "integer"}]),
    )
    .await;
    let run = |ops: Value| async move {
        let (s, b) = c
            .post(
                "/change-sets",
                json!({"title": "t", "reason": "r", "ops": ops}),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
        let id = b["data"]["change_set"]["id"].as_str().unwrap().to_string();
        let plan = b["data"].clone();
        let (s, b) = c
            .post(&format!("/change-sets/{id}/approve"), json!({}))
            .await;
        assert_eq!(s, StatusCode::OK, "{b}");
        (id, plan)
    };
    let (id, plan) = run(json!([
        {"kind": "schema", "action": "add_index", "collection": "post",
         "index": {"name": "top", "fields": ["-score", "title"]}},
        {"kind": "schema", "action": "update_field", "collection": "post", "field": "title",
         "patch": {"indexed": true}}
    ]))
    .await;
    assert!(plan.to_string().contains("rewrite"), "{plan}");
    assert!(index_exists(&pool, "c_post_top_ix").await);
    assert!(index_exists(&pool, "c_post_title_idx").await);
    // built in the change set's transaction, not concurrently
    assert!(!plan.to_string().contains("CONCURRENTLY"), "{plan}");

    let (s, b) = c.post(&format!("/change-sets/{id}/undo"), json!({})).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    // an administrator's undo applies at once
    assert_eq!(b["data"]["applied"], true, "{b}");
    assert!(!index_exists(&pool, "c_post_top_ix").await);
    assert!(!index_exists(&pool, "c_post_title_idx").await);
    let post = env
        .node
        .service
        .snapshot()
        .collection("post")
        .cloned()
        .unwrap();
    assert!(post.indexes.is_empty() && post.fields.iter().all(|f| !f.indexed));

    // Dropping an index is undone by building it again.
    let (_, _) = run(
        json!([{"kind": "schema", "action": "add_index", "collection": "post",
        "index": {"name": "top", "fields": ["-score"]}}]),
    )
    .await;
    let (id, _) = run(
        json!([{"kind": "schema", "action": "drop_index", "collection": "post",
        "index": "top"}]),
    )
    .await;
    assert!(!index_exists(&pool, "c_post_top_ix").await);
    let (s, b) = c.post(&format!("/change-sets/{id}/undo"), json!({})).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    // an administrator's undo applies at once
    assert_eq!(b["data"]["applied"], true, "{b}");
    assert!(index_exists(&pool, "c_post_top_ix").await);
    env.cleanup().await;
}

/// The plan of the list the B7 benchmark runs, compiled as the server
/// compiles it for an administrator.
async fn explain(env: &Env, sort: &[(&str, bool)]) -> String {
    let snapshot = env.node.service.snapshot();
    let mut read = ReadOp::new("post");
    read.filter = Some(Filter::from_json(&json!({"score": {"_gte": 80}})).unwrap());
    read.sort = sort
        .iter()
        .map(|(f, desc)| SortSpec {
            field: f.to_string(),
            desc: *desc,
        })
        .collect();
    read.limit = 20;
    let c = compile(
        &snapshot,
        &Operation::Read(read),
        &Scope::unrestricted(),
        &VarContext::anonymous(),
    )
    .unwrap();
    let sql = format!("EXPLAIN (FORMAT JSON) {}", c.sql);
    let plan: Value = bind_all(&sql, &c.binds)
        .fetch_one(env.node.service.pool())
        .await
        .map(|row| sqlx::Row::get::<Value, _>(&row, 0))
        .unwrap();
    plan.to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_declared_index_serves_the_filtered_sorted_list() {
    let env = Env::new().await;
    let pool = env.node.service.pool().clone();
    env.collection(
        "post",
        json!([{"name": "title", "type": "string"}, {"name": "score", "type": "integer"}]),
    )
    .await;
    // 50,000 posts, scores 0..99 like the B7 seed: 10,000 match score >= 80.
    sqlx::query(
        "INSERT INTO c_post (title, score) \
         SELECT 'Post ' || g, g % 100 FROM generate_series(1, 50000) g",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("ANALYZE c_post").execute(&pool).await.unwrap();

    let before = explain(&env, &[("score", true)]).await;
    assert!(before.contains("Seq Scan"), "{before}");
    assert!(before.contains("\"Sort\""), "{before}");

    // An index in the list's order: score DESC, then the id ASC tie-breaker.
    let (s, b) = env
        .admin
        .post(
            "/schema/collections/post/indexes",
            json!({"name": "top", "fields": ["-score"], "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    sqlx::query("ANALYZE c_post").execute(&pool).await.unwrap();
    let after = explain(&env, &[("score", true)]).await;
    assert!(
        after.contains("\"Index Name\":\"c_post_top_ix\""),
        "{after}"
    );
    assert!(!after.contains("\"Sort\""), "read in index order: {after}");
    assert!(!after.contains("Seq Scan"), "{after}");

    // The field shortcut, (score ASC, id ASC), serves the ascending sort.
    let (s, b) = env
        .admin
        .patch(
            "/schema/collections/post/fields/score",
            json!({"indexed": true, "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    sqlx::query("ANALYZE c_post").execute(&pool).await.unwrap();
    let asc = explain(&env, &[("score", false)]).await;
    assert!(asc.contains("\"Index Name\":\"c_post_score_idx\""), "{asc}");
    assert!(!asc.contains("\"Sort\""), "{asc}");

    // And the list itself answers in that order.
    let (s, b) = env
        .admin
        .get(&common::list_uri(
            "post",
            &json!({"score": {"_gte": 80}}),
            "limit=3&sort=-score",
        ))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let rows = b["data"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r["score"] == 99));
    let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted, "ties by id ascending");
    env.cleanup().await;
}
