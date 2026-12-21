//! Change sets on flex and hybrid collections (ADR-012, ADR-023) against a
//! real PostgreSQL with a second database for the flex store: the dry run
//! (plan) on both stores, apply with the change set's main transaction as
//! the commit point, undo (including the restore of a deleted item with its
//! system columns), the content workflow and versions, the activity log and
//! change events once per write, and a flex commit lost after the main
//! commit, replayed.

mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};

/// `product` (hybrid): `title`, `price` typed; `color`, `sku` (unique) flex.
async fn hybrid(env: &Env, name: &str, workflow: bool) {
    let mut body = json!({"name": name, "mode": "hybrid", "fields": [
        {"name": "title", "type": "string", "nullable": false},
        {"name": "price", "type": "decimal"},
        {"name": "color", "type": "string", "storage": "flex"},
        {"name": "sku", "type": "string", "storage": "flex", "unique": true},
    ]});
    if workflow {
        body["workflow"] = json!("draft_publish");
    }
    let (s, b) = env.admin.post("/schema/collections", body).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
}

/// `note` (flex): `title`, `color`, `sku` (unique).
async fn flex(env: &Env, name: &str, workflow: bool) {
    let mut body = json!({"name": name, "mode": "flex", "fields": [
        {"name": "title", "type": "string", "nullable": false},
        {"name": "color", "type": "string"},
        {"name": "sku", "type": "string", "unique": true},
    ]});
    if workflow {
        body["workflow"] = json!("draft_publish");
    }
    let (s, b) = env.admin.post("/schema/collections", body).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
}

async fn create(env: &Env, collection: &str, data: Value) -> String {
    let (s, b) = env.admin.post(&format!("/items/{collection}"), data).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    b["data"]["id"].as_str().unwrap().to_string()
}

async fn get(env: &Env, collection: &str, id: &str) -> (StatusCode, Value) {
    let (s, b) = env.admin.get(&format!("/items/{collection}/{id}")).await;
    (s, b["data"].clone())
}

async fn propose(env: &Env, ops: Value) -> Value {
    let (s, b) = env
        .admin
        .post(
            "/change-sets",
            json!({"title": "t", "reason": "test", "ops": ops}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    b["data"].clone()
}

fn set_id(d: &Value) -> String {
    d["change_set"]["id"].as_str().unwrap().to_string()
}

async fn approve(env: &Env, id: &str) -> Value {
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{id}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["status"], "applied", "{b}");
    b["data"].clone()
}

/// Undo as an administrator (applied at once); returns the undo set.
async fn undo(env: &Env, id: &str) -> Value {
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{id}/undo"), json!({}))
        .await;
    assert!(s.is_success(), "{b}");
    assert_eq!(b["data"]["applied"], true, "{b}");
    b["data"].clone()
}

async fn flex_doc(env: &Env, id: &str) -> Option<Value> {
    let pool = env.flex_pool().await;
    sqlx::query_scalar("SELECT doc FROM flex_entities WHERE id = $1::uuid")
        .bind(id)
        .fetch_optional(&pool)
        .await
        .unwrap()
}

async fn redo_rows(env: &Env) -> i64 {
    let pool = env.db.pool(2).await;
    sqlx::query_scalar("SELECT count(*) FROM ochna_hybrid_redo")
        .fetch_one(&pool)
        .await
        .unwrap()
}

/// Activity entries of `set` with an `item.*` action, as (action, key).
async fn item_activity(env: &Env, set: &str) -> Vec<(String, String)> {
    let pool = env.db.pool(2).await;
    sqlx::query_as(
        "SELECT action, item_key FROM ochna_activity \
         WHERE change_set_id = $1::uuid AND action LIKE 'item.%' ORDER BY id",
    )
    .bind(set)
    .fetch_all(&pool)
    .await
    .unwrap()
}

/// Change events of `set` in the outbox, as subjects.
async fn events(env: &Env, set: &str) -> Vec<String> {
    let pool = env.db.pool(2).await;
    sqlx::query_scalar(
        "SELECT subject FROM ochna_event_outbox \
         WHERE payload->>'change_set_id' = $1 ORDER BY id",
    )
    .bind(set)
    .fetch_all(&pool)
    .await
    .unwrap()
}

async fn enable_events(env: &Env) {
    let pool = env.db.pool(2).await;
    sqlx::query("UPDATE ochna_event_settings SET enabled = true")
        .execute(&pool)
        .await
        .unwrap();
}

/// Create, update and delete in one set, planned (nothing changes), applied
/// (both stores), then undone (both stores back, the deleted item with its
/// id, timestamps and flex values).
async fn apply_and_undo(env: &Env, collection: &str) {
    enable_events(env).await;
    let keep = create(
        env,
        collection,
        json!({"title": "keep", "color": "red", "sku": "K-1"}),
    )
    .await;
    let gone = create(
        env,
        collection,
        json!({"title": "gone", "color": "black", "sku": "G-1"}),
    )
    .await;
    let (_, gone_before) = get(env, collection, &gone).await;

    let d = propose(
        env,
        json!([
            {"kind": "item_create", "collection": collection,
             "data": {"title": "new", "color": "teal", "sku": "N-1"}},
            {"kind": "item_update", "collection": collection, "key": keep,
             "data": {"title": "kept", "color": "blue"}},
            {"kind": "item_delete", "collection": collection, "key": gone},
        ]),
    )
    .await;
    // The plan ran every operation on both stores and changed nothing.
    let ops = d["plan"]["ops"].as_array().unwrap();
    assert!(ops.iter().all(|o| o["error"].is_null()), "{d}");
    assert!(ops.iter().all(|o| o["reversible"] == true), "{d}");
    let rows: Vec<u64> = ops
        .iter()
        .map(|o| o["affected_rows"].as_u64().unwrap())
        .collect();
    assert_eq!(rows, [1, 1, 1]);
    assert_eq!(d["plan"]["risk"], "destructive");
    assert_eq!(d["applied"], false);
    assert_eq!(get(env, collection, &keep).await.1["color"], "red");
    assert_eq!(flex_doc(env, &keep).await.unwrap()["color"], "red");
    assert!(flex_doc(env, &gone).await.is_some());
    let (_, b) = env.admin.get(&format!("/items/{collection}")).await;
    assert_eq!(b["data"].as_array().unwrap().len(), 2, "{b}");

    let id = set_id(&d);
    approve(env, &id).await;
    let (_, kept) = get(env, collection, &keep).await;
    assert_eq!(
        (&kept["title"], &kept["color"]),
        (&json!("kept"), &json!("blue"))
    );
    assert_eq!(flex_doc(env, &keep).await.unwrap()["color"], "blue");
    assert_eq!(get(env, collection, &gone).await.0, StatusCode::NOT_FOUND);
    assert!(flex_doc(env, &gone).await.is_none());
    let (_, b) = env
        .admin
        .get(&list_uri(collection, &json!({"sku": "N-1"}), ""))
        .await;
    assert_eq!(b["data"][0]["color"], "teal", "{b}");
    let new = b["data"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(redo_rows(env).await, 0, "the flex side committed");
    // One activity entry and one change event per write.
    let acts = item_activity(env, &id).await;
    let actions: Vec<&str> = acts.iter().map(|(a, _)| a.as_str()).collect();
    assert_eq!(actions, ["item.create", "item.update", "item.delete"]);
    assert_eq!(
        events(env, &id).await,
        [
            format!("item.{collection}.create"),
            format!("item.{collection}.update"),
            format!("item.{collection}.delete"),
        ]
    );

    let u = undo(env, &id).await;
    let undo_id = set_id(&u);
    assert_eq!(get(env, collection, &new).await.0, StatusCode::NOT_FOUND);
    assert!(flex_doc(env, &new).await.is_none());
    let (_, kept) = get(env, collection, &keep).await;
    assert_eq!(
        (&kept["title"], &kept["color"]),
        (&json!("keep"), &json!("red"))
    );
    let (s, back) = get(env, collection, &gone).await;
    assert_eq!(s, StatusCode::OK, "{back}");
    assert_eq!(
        back, gone_before,
        "restored with its id, timestamps and values"
    );
    assert_eq!(flex_doc(env, &gone).await.unwrap()["sku"], "G-1");
    assert_eq!(redo_rows(env).await, 0);
    let actions: Vec<String> = item_activity(env, &undo_id)
        .await
        .into_iter()
        .map(|(a, _)| a)
        .collect();
    assert_eq!(actions, ["item.create", "item.update", "item.delete"]);
    assert_eq!(events(env, &undo_id).await.len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn hybrid_items_apply_and_undo_in_a_change_set() {
    let env = Env::with_flex().await;
    hybrid(&env, "product", false).await;
    apply_and_undo(&env, "product").await;
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn flex_items_apply_and_undo_in_a_change_set() {
    let env = Env::with_flex().await;
    flex(&env, "note", false).await;
    apply_and_undo(&env, "note").await;
    env.cleanup().await;
}

/// A failure in the flex part of one operation is reported in the plan; the
/// operations around it are planned normally (the savepoints are mirrored
/// on the flex side), and applying the set writes nothing at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_failing_flex_operation_is_planned_and_rolls_everything_back() {
    let env = Env::with_flex().await;
    hybrid(&env, "product", false).await;
    flex(&env, "note", false).await;
    create(&env, "product", json!({"title": "a", "sku": "TAKEN"})).await;
    let d = propose(
        &env,
        json!([
            {"kind": "item_create", "collection": "product", "data": {"title": "b", "sku": "B"}},
            {"kind": "item_create", "collection": "product", "data": {"title": "c", "sku": "TAKEN"}},
            {"kind": "item_create", "collection": "note", "data": {"title": "d", "sku": "D"}},
        ]),
    )
    .await;
    let ops = d["plan"]["ops"].as_array().unwrap();
    assert!(ops[0]["error"].is_null(), "{d}");
    assert!(
        ops[1]["error"].as_str().unwrap().starts_with("conflict"),
        "{d}"
    );
    assert!(ops[2]["error"].is_null(), "{d}");
    assert_eq!(d["plan"]["valid"], false, "{d}");
    // Nothing of the dry run is left in either database.
    let (_, b) = env.admin.get("/items/product").await;
    assert_eq!(b["data"].as_array().unwrap().len(), 1, "{b}");
    let (_, b) = env.admin.get("/items/note").await;
    assert_eq!(b["data"].as_array().unwrap().len(), 0, "{b}");
    let pool = env.flex_pool().await;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM flex_entities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);

    // Approving it fails as a whole.
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{}/approve", set_id(&d)), json!({}))
        .await;
    assert!(!s.is_success(), "{b}");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM flex_entities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(redo_rows(&env).await, 0);
    env.cleanup().await;
}

/// The change set's main transaction commits, the flex commit is lost: the
/// set is applied, a hybrid read shows the new values at once, and the
/// repair (or the next write of the collection) brings the flex database in
/// line, for a hybrid and for a flex collection.
#[tokio::test(flavor = "multi_thread")]
async fn a_flex_commit_lost_after_the_change_set_commit_is_replayed() {
    let mut opts = test_options();
    opts.hybrid_repair_interval = None;
    let env = Env::with_flex_options(opts).await;
    // own collection names: the failpoint is global to the test binary
    hybrid(&env, "lost_h", false).await;
    flex(&env, "lost_f", false).await;
    let h = create(&env, "lost_h", json!({"title": "h", "color": "red"})).await;
    let f = create(&env, "lost_f", json!({"title": "f", "color": "red"})).await;
    let fdel = create(&env, "lost_f", json!({"title": "x", "color": "red"})).await;
    let (_, f_before) = get(&env, "lost_f", &f).await;

    contentera_server::enforce::hybrid_testing::fail_next_flex_commit("lost_h");
    let d = propose(
        &env,
        json!([
            {"kind": "item_update", "collection": "lost_h", "key": h, "data": {"title": "h2", "color": "blue"}},
            {"kind": "item_create", "collection": "lost_h", "data": {"title": "new", "color": "teal"}},
            {"kind": "item_update", "collection": "lost_f", "key": f, "data": {"color": "blue"}},
            {"kind": "item_delete", "collection": "lost_f", "key": fdel},
        ]),
    )
    .await;
    let set = approve(&env, &set_id(&d)).await;
    assert_eq!(set["status"], "applied");
    // One flex transaction for the whole set: all four are pending.
    assert_eq!(redo_rows(&env).await, 4);
    assert_eq!(flex_doc(&env, &h).await.unwrap()["color"], "red");
    assert_eq!(flex_doc(&env, &f).await.unwrap()["color"], "red");
    assert!(flex_doc(&env, &fdel).await.is_some());
    // A hybrid read shows the committed write.
    let (_, b) = get(&env, "lost_h", &h).await;
    assert_eq!((&b["title"], &b["color"]), (&json!("h2"), &json!("blue")));
    let (_, b) = env.admin.get("/items/lost_h?sort=title").await;
    let new = b["data"][1]["id"].as_str().unwrap().to_string();
    assert_eq!(b["data"][1]["color"], "teal", "{b}");

    // The next write of the flex collection replays its rows first.
    let (s, b) = env
        .admin
        .post("/items/lost_f", json!({"title": "after"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert_eq!(
        redo_rows(&env).await,
        2,
        "the hybrid rows are still pending"
    );
    let (_, b) = get(&env, "lost_f", &f).await;
    assert_eq!(b["color"], "blue");
    assert_eq!(b["created_at"], f_before["created_at"], "{b}");
    assert!(flex_doc(&env, &fdel).await.is_none());

    // The periodic repair does the rest.
    let n = env.node.enforcer.repair_hybrid().await.unwrap();
    assert_eq!(n, 2);
    assert_eq!(redo_rows(&env).await, 0);
    assert_eq!(flex_doc(&env, &h).await.unwrap()["color"], "blue");
    assert_eq!(flex_doc(&env, &new).await.unwrap()["color"], "teal");
    let (_, b) = env
        .admin
        .get(&list_uri("lost_h", &json!({"color": "blue"}), ""))
        .await;
    assert_eq!(b["data"][0]["title"], "h2", "{b}");

    // Undo after the repair puts both stores back.
    undo(&env, &set_id(&d)).await;
    assert_eq!(flex_doc(&env, &h).await.unwrap()["color"], "red");
    assert!(flex_doc(&env, &new).await.is_none());
    assert_eq!(flex_doc(&env, &fdel).await.unwrap()["color"], "red");
    assert_eq!(redo_rows(&env).await, 0);
    env.cleanup().await;
}

/// A redo row whose flex transaction did commit (only deleting the row
/// failed) is not replayed over a later write.
#[tokio::test(flavor = "multi_thread")]
async fn a_committed_flex_write_is_not_replayed() {
    let mut opts = test_options();
    opts.hybrid_repair_interval = None;
    let env = Env::with_flex_options(opts).await;
    hybrid(&env, "product", false).await;
    let id = create(&env, "product", json!({"title": "a", "color": "red"})).await;
    let d = propose(
        &env,
        json!([{"kind": "item_update", "collection": "product", "key": id, "data": {"color": "blue"}}]),
    )
    .await;
    approve(&env, &set_id(&d)).await;
    // Put a stale redo row back, as if its delete had failed, naming a flex
    // transaction that committed.
    let flex = env.flex_pool().await;
    let xid: String =
        sqlx::query_scalar("SELECT xmin::text FROM flex_entities WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&flex)
            .await
            .unwrap();
    let main = env.db.pool(2).await;
    sqlx::query(
        "INSERT INTO ochna_hybrid_redo (collection, item_key, token, state, flex_xid) \
         VALUES ('product', $1::uuid, gen_random_uuid(), '{\"color\": \"stale\"}', $2)",
    )
    .bind(&id)
    .bind(&xid)
    .execute(&main)
    .await
    .unwrap();
    let n = env.node.enforcer.repair_hybrid().await.unwrap();
    assert_eq!(n, 1);
    assert_eq!(redo_rows(&env).await, 0);
    assert_eq!(flex_doc(&env, &id).await.unwrap()["color"], "blue");
    env.cleanup().await;
}

/// The content workflow and versions on flex and hybrid collections in
/// change sets: a created item is a draft; publish; an update of the
/// published item becomes its pending version; publishing applies it; undo
/// of a publish unpublishes.
async fn workflow_in_change_sets(env: &Env, collection: &str) {
    let d = propose(
        env,
        json!([{"kind": "item_create", "collection": collection,
                "data": {"title": "draft", "color": "red"}}]),
    )
    .await;
    approve(env, &set_id(&d)).await;
    let (_, b) = env.admin.get(&format!("/items/{collection}")).await;
    let id = b["data"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(b["data"][0]["status"], "draft", "{b}");

    let d = propose(
        env,
        json!([{"kind": "publish", "collection": collection, "key": id}]),
    )
    .await;
    let publish = set_id(&d);
    approve(env, &publish).await;
    assert_eq!(get(env, collection, &id).await.1["status"], "published");

    // An update of a published item is saved as its pending version.
    let d = propose(
        env,
        json!([{"kind": "item_update", "collection": collection, "key": id,
                "data": {"color": "blue"}}]),
    )
    .await;
    approve(env, &set_id(&d)).await;
    assert_eq!(get(env, collection, &id).await.1["color"], "red");
    let (s, b) = env
        .admin
        .get(&format!("/items/{collection}/{id}?version=draft"))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["color"], "blue", "{b}");
    // Publishing applies it.
    let d = propose(
        env,
        json!([{"kind": "publish", "collection": collection, "key": id}]),
    )
    .await;
    approve(env, &set_id(&d)).await;
    assert_eq!(get(env, collection, &id).await.1["color"], "blue");
    assert_eq!(flex_doc(env, &id).await.unwrap()["color"], "blue");

    // Undo of the first publish unpublishes the item.
    undo(env, &publish).await;
    assert_eq!(get(env, collection, &id).await.1["status"], "draft");
    assert_eq!(redo_rows(env).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn hybrid_workflow_and_versions_in_change_sets() {
    let env = Env::with_flex().await;
    hybrid(&env, "page", true).await;
    workflow_in_change_sets(&env, "page").await;
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn flex_workflow_and_versions_in_change_sets() {
    let env = Env::with_flex().await;
    flex(&env, "memo", true).await;
    workflow_in_change_sets(&env, "memo").await;
    env.cleanup().await;
}

/// A typed collection and a hybrid one in one set, the typed collection
/// created by the same set: one main transaction, one flex transaction.
#[tokio::test(flavor = "multi_thread")]
async fn typed_schema_and_hybrid_items_in_one_set() {
    let env = Env::with_flex().await;
    hybrid(&env, "product", false).await;
    let d = propose(
        &env,
        json!([
            {"kind": "schema", "action": "create_collection", "name": "brand",
             "fields": [{"name": "name", "type": "string"}]},
            {"kind": "item_create", "collection": "brand", "data": {"name": "Acme"}},
            {"kind": "item_create", "collection": "product", "data": {"title": "anvil", "color": "black"}},
        ]),
    )
    .await;
    assert!(
        d["plan"]["ops"]
            .as_array()
            .unwrap()
            .iter()
            .all(|o| o["error"].is_null()),
        "{d}"
    );
    approve(&env, &set_id(&d)).await;
    let (_, b) = env.admin.get("/items/brand").await;
    assert_eq!(b["data"][0]["name"], "Acme", "{b}");
    let (_, b) = env.admin.get("/items/product").await;
    assert_eq!(b["data"][0]["color"], "black", "{b}");
    undo(&env, &set_id(&d)).await;
    let (_, b) = env.admin.get("/items/product").await;
    assert_eq!(b["data"].as_array().unwrap().len(), 0, "{b}");
    env.cleanup().await;
}
