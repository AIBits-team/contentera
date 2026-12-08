//! The `indexed` field flag (non-unique btree index) and the index
//! suggestions that come from observed filters and sorts.

mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};

fn code(b: &Value) -> &str {
    b["error"]["code"].as_str().unwrap_or("<none>")
}

#[tokio::test(flavor = "multi_thread")]
async fn indexed_fields_create_the_index_with_the_collection() {
    let env = Env::new().await;
    let pool = env.db.pool(2).await;
    env.collection(
        "ev",
        json!([
            {"name": "kind", "type": "string", "indexed": true},
            {"name": "n", "type": "integer"},
        ]),
    )
    .await;
    assert!(index_exists(&pool, "c_ev_kind_key").await);
    assert!(!index_exists(&pool, "c_ev_n_key").await);

    // the registry reports it
    let (_, b) = env.admin.get("/schema").await;
    let fields = &b["collections"][0];
    let kind = fields["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "kind")
        .unwrap();
    assert_eq!(kind["indexed"], true, "{kind}");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn toggling_indexed_needs_confirmation_to_add_but_not_to_drop() {
    let env = Env::new().await;
    let pool = env.db.pool(2).await;
    env.collection("ev", json!([{"name": "n", "type": "integer"}]))
        .await;
    sqlx::query("INSERT INTO c_ev (n) VALUES (1), (2)")
        .execute(&pool)
        .await
        .unwrap();
    let c = &env.admin;

    // adding an index to existing data: a rewrite-class change
    let (s, b) = c
        .patch("/schema/collections/ev/fields/n", json!({"indexed": true}))
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert_eq!(code(&b), "confirmation_required");
    assert_eq!(b["class"], "rewrite");
    assert!(
        b["operations"][0]["sql"][0]
            .as_str()
            .unwrap()
            .contains("CREATE INDEX"),
        "{b}"
    );
    assert!(!index_exists(&pool, "c_ev_n_key").await);

    // dry run does nothing
    let (s, _) = c
        .patch(
            "/schema/collections/ev/fields/n?dry_run=true",
            json!({"indexed": true, "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(!index_exists(&pool, "c_ev_n_key").await);

    let (s, b) = c
        .patch(
            "/schema/collections/ev/fields/n",
            json!({"indexed": true, "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(index_exists(&pool, "c_ev_n_key").await);

    // a rename carries the index along
    let (s, b) = c
        .patch("/schema/collections/ev/fields/n", json!({"name": "count"}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(index_exists(&pool, "c_ev_count_key").await);
    assert!(!index_exists(&pool, "c_ev_n_key").await);

    // dropping an index is instant
    let (s, b) = c
        .patch(
            "/schema/collections/ev/fields/count",
            json!({"indexed": false}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(!index_exists(&pool, "c_ev_count_key").await);

    // adding a new indexed column to a collection with data needs confirmation
    let (s, b) = c
        .post(
            "/schema/collections/ev/fields",
            json!({"name": "tag", "type": "string", "indexed": true}),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert_eq!(code(&b), "confirmation_required");
    let (s, b) = c
        .post(
            "/schema/collections/ev/fields",
            json!({"name": "tag", "type": "string", "indexed": true, "confirm": true}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert!(index_exists(&pool, "c_ev_tag_key").await);

    // dropping the column drops its index
    let (s, _) = c
        .delete("/schema/collections/ev/fields/tag?confirm=true")
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(!index_exists(&pool, "c_ev_tag_key").await);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn indexed_is_refused_where_it_makes_no_sense() {
    let env = Env::with_flex().await;
    let c = &env.admin;
    for (field, why) in [
        (
            json!({"name": "a", "type": "string", "unique": true, "indexed": true}),
            "unique already has an index",
        ),
        (
            json!({"name": "a", "type": "text", "indexed": true}),
            "text",
        ),
        (
            json!({"name": "a", "type": "json", "indexed": true}),
            "json",
        ),
    ] {
        let (s, b) = c
            .post(
                "/schema/collections",
                json!({"name": "bad", "fields": [field]}),
            )
            .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{why}: {b}");
    }
    let (s, b) = c
        .post(
            "/schema/collections",
            json!({"name": "fx", "mode": "flex",
                   "fields": [{"name": "a", "type": "string", "indexed": true}]}),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "flex: {b}");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn index_suggestions_follow_usage_and_skip_indexed_fields() {
    let env = Env::new().await;
    env.collection("author", json!([{"name": "name", "type": "string"}]))
        .await;
    env.collection(
        "post",
        json!([
            {"name": "title", "type": "string"},
            {"name": "views", "type": "integer"},
            {"name": "cat", "type": "string", "indexed": true},
            {"name": "note", "type": "text"},
            {"name": "author_id", "type": "uuid"},
        ]),
    )
    .await;
    env.admin
        .post("/items/post", json!({"title": "a", "views": 1}))
        .await;
    // use `views` as a filter and `title` as a sort; `cat` is already indexed
    for _ in 0..3 {
        let f = enc(&json!({"views": {"_gt": 0}}).to_string());
        let (s, _) = env
            .admin
            .get(&format!("/items/post?filter={f}&sort=title"))
            .await;
        assert_eq!(s, StatusCode::OK);
        let f = enc(&json!({"cat": "x"}).to_string());
        env.admin.get(&format!("/items/post?filter={f}")).await;
        let f = enc(&json!({"note": {"_contains": "x"}}).to_string());
        env.admin.get(&format!("/items/post?filter={f}")).await;
    }
    let (s, b) = env
        .admin
        .get("/schema/index-suggestions?min_uses=3&min_rows=0")
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let found: Vec<(String, String)> = b["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["collection"].as_str().unwrap().to_string(),
                s["field"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert!(
        found.contains(&("post".into(), "views".into())),
        "{found:?}"
    );
    assert!(
        found.contains(&("post".into(), "title".into())),
        "{found:?}"
    );
    assert!(
        found.contains(&("post".into(), "author_id".into())),
        "relation key even when unused: {found:?}"
    );
    assert!(
        !found.contains(&("post".into(), "cat".into())),
        "already indexed"
    );
    assert!(
        !found.contains(&("post".into(), "note".into())),
        "text is not indexable"
    );
    let views = b["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["field"] == "views")
        .unwrap();
    assert_eq!(views["change"]["body"], json!({"indexed": true}));
    assert!(views["filter_uses"].as_u64().unwrap() >= 3);

    // thresholds
    let (_, b) = env
        .admin
        .get("/schema/index-suggestions?min_uses=1000&min_rows=0")
        .await;
    let only_relations: Vec<&str> = b["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["field"].as_str().unwrap())
        .collect();
    assert_eq!(only_relations, ["author_id"]);
    let (_, b) = env
        .admin
        .get("/schema/index-suggestions?min_uses=1&min_rows=1000000")
        .await;
    assert_eq!(b["data"], json!([]), "small tables get no suggestions");

    // administrators only
    let role = env.role("viewer").await;
    let (_, user) = env.user("viewer", Some(&role)).await;
    let (s, _) = user.get("/schema/index-suggestions").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = env.anon.get("/schema/index-suggestions").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    env.cleanup().await;
}
