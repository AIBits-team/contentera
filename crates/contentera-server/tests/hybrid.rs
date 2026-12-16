//! Hybrid collections (ADR-023) over HTTP against a real PostgreSQL with a
//! second database for the flex part: the schema API (mode, field storage,
//! what lands in which database), items CRUD with writes split by field,
//! filters and sorts on both parts and their limits, permissions spanning
//! both parts, inference into the flex part, promotion of a flex field to a
//! column, and the consistency model between the two stores (a failure
//! before the main commit writes nothing; a flex commit lost after it is
//! replayed).
//!
//! GraphQL and SOAP agreement is in the conformance catalog (`hybrid`).

mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};

fn code(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap_or("<no error code>")
}

fn titles(body: &Value) -> Vec<String> {
    body["data"]
        .as_array()
        .unwrap_or_else(|| panic!("no data array in {body}"))
        .iter()
        .map(|r| r["title"].as_str().unwrap_or("<none>").to_string())
        .collect()
}

/// `product`: `title`, `price` (typed, columns), `color`, `weight`, `tags`
/// (flex), `sku` unique in the flex part.
async fn product(env: &Env, extra: Value) {
    product_named(env, "product", extra).await;
}

async fn product_named(env: &Env, name: &str, extra: Value) {
    let mut body = json!({"name": name, "mode": "hybrid", "fields": [
        {"name": "title", "type": "string", "nullable": false},
        {"name": "price", "type": "decimal"},
        {"name": "color", "type": "string", "storage": "flex"},
        {"name": "weight", "type": "integer", "storage": "flex"},
        {"name": "sku", "type": "string", "storage": "flex", "unique": true},
        {"name": "tags", "type": "json", "storage": "flex"},
    ]});
    if let Value::Object(m) = extra {
        for (k, v) in m {
            body[k] = v;
        }
    }
    let (s, b) = env.admin.post("/schema/collections", body).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
}

async fn seed(env: &Env) -> Vec<String> {
    seed_named(env, "product").await
}

async fn seed_named(env: &Env, name: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for (title, price, color, weight) in [
        ("anvil", "100", "black", 50),
        ("bell", "12.50", "gold", 2),
        ("candle", "3", "white", 1),
        ("drum", "80", "red", 7),
        ("easel", "45", "white", 9),
    ] {
        let (s, b) = env
            .admin
            .post(
                &format!("/items/{name}"),
                json!({"title": title, "price": price, "color": color, "weight": weight,
                       "sku": format!("SKU-{title}")}),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
        ids.push(b["data"]["id"].as_str().unwrap().to_string());
    }
    ids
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

// ------------------------------------------------------------- schema

#[tokio::test(flavor = "multi_thread")]
async fn the_schema_declares_which_fields_are_flex() {
    let env = Env::with_flex().await;
    product(&env, json!({})).await;

    let (s, b) = env.admin.get("/schema").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let c = b["collections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "product")
        .unwrap()
        .clone();
    assert_eq!(c["mode"], "hybrid");
    assert_eq!(c["infer_attributes"], false);
    let storage = |name: &str| {
        c["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .map(|f| f.get("storage").cloned().unwrap_or(json!("typed")))
            .unwrap()
    };
    assert_eq!(storage("title"), "typed");
    assert_eq!(storage("color"), "flex");

    // the table has the typed fields only; the flex part the flex ones
    let pool = env.db.pool(2).await;
    let cols = columns(&pool, "c_product").await;
    let names: Vec<&str> = cols.keys().map(String::as_str).collect();
    assert!(
        names.contains(&"title") && names.contains(&"price"),
        "{names:?}"
    );
    assert!(
        !names.contains(&"color") && !names.contains(&"sku"),
        "{names:?}"
    );
    let flex = env.flex_pool().await;
    let mut attrs: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM flex_attributes WHERE collection = 'product' AND retired_at IS NULL",
    )
    .fetch_all(&flex)
    .await
    .unwrap();
    attrs.sort();
    assert_eq!(attrs, ["color", "sku", "tags", "weight"]);

    // adding a field: typed is a column, flex an attribute
    let (s, b) = env
        .admin
        .post(
            "/schema/collections/product/fields",
            json!({"name": "stock", "type": "integer"}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let (s, b) = env
        .admin
        .post(
            "/schema/collections/product/fields",
            json!({"name": "origin", "type": "string", "storage": "flex"}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert!(
        b["operations"].to_string().contains("flex"),
        "a flex field needs no DDL: {b}"
    );
    let cols = columns(&pool, "c_product").await;
    assert!(cols.contains_key("stock"));
    assert!(!cols.contains_key("origin"));
    // dropping a flex field retires the attribute, the table is untouched
    let (s, b) = env
        .admin
        .delete("/schema/collections/product/fields/origin?confirm=true")
        .await;
    assert!(s.is_success(), "{b}");

    // `storage: flex` belongs to hybrid collections only
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "plain", "fields": [{"name": "x", "type": "string", "storage": "flex"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");
    // moving a typed field to the flex part is refused
    let (s, b) = env
        .admin
        .patch(
            "/schema/collections/product/fields/title?confirm=true",
            json!({"storage": "flex"}),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");

    // the OpenAPI document says where each field is
    let (s, b) = env.admin.get("/openapi.json").await;
    assert_eq!(s, StatusCode::OK);
    let item = &b["components"]["schemas"]["product"];
    assert_eq!(item["x-contentera-mode"], "hybrid", "{item}");
    assert_eq!(item["properties"]["color"]["x-contentera-storage"], "flex");
    assert!(
        item["properties"]["title"]
            .get("x-contentera-storage")
            .is_none()
    );

    // dropping the collection drops both parts
    let (s, b) = env
        .admin
        .delete("/schema/collections/product?confirm=true")
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(!table_exists(&pool, "c_product").await);
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM flex_collections WHERE name = 'product'")
            .fetch_one(&flex)
            .await
            .unwrap();
    assert_eq!(left, 0);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hybrid_collection_needs_the_flex_database() {
    let env = Env::new().await;
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "product", "mode": "hybrid", "fields": [{"name": "t", "type": "string"}]}),
        )
        .await;
    assert_eq!(
        (s, code(&b)),
        (StatusCode::UNPROCESSABLE_ENTITY, "flex_not_configured")
    );
    env.cleanup().await;
}

// -------------------------------------------------------------- items

#[tokio::test(flavor = "multi_thread")]
async fn writes_split_by_field_and_reads_merge_both_parts() {
    let env = Env::with_flex().await;
    product(&env, json!({})).await;
    let ids = seed(&env).await;
    let id = &ids[0];
    let uri = format!("/items/product/{id}");

    let (s, b) = env.admin.get(&uri).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let d = &b["data"];
    assert_eq!(
        (&d["title"], &d["price"], &d["color"], &d["weight"]),
        (&json!("anvil"), &json!("100"), &json!("black"), &json!(50))
    );
    assert!(d["tags"].is_null() && d["created_at"].is_string());

    // where the values are
    let pool = env.db.pool(2).await;
    let title: String = sqlx::query_scalar("SELECT title FROM c_product WHERE id = $1::uuid")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(title, "anvil");
    let doc = flex_doc(&env, id).await.unwrap();
    assert_eq!(
        (&doc["color"], &doc["weight"]),
        (&json!("black"), &json!(50))
    );
    assert!(doc.get("title").is_none(), "{doc}");

    // an update of both parts, of the flex part only, of the typed part only
    let (s, b) = env
        .admin
        .patch(&uri, json!({"title": "anvil 2", "color": "grey"}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(
        (&b["data"]["title"], &b["data"]["color"]),
        (&json!("anvil 2"), &json!("grey"))
    );
    let before = b["data"]["updated_at"].clone();
    let (s, b) = env.admin.patch(&uri, json!({"tags": ["heavy"]})).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["tags"], json!(["heavy"]));
    assert_ne!(
        b["data"]["updated_at"], before,
        "a flex-only update moves updated_at"
    );
    let (s, b) = env.admin.patch(&uri, json!({"price": "99.90"})).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(
        (&b["data"]["price"], &b["data"]["color"]),
        (&json!("99.90"), &json!("grey"))
    );
    // null removes a flex value
    let (s, b) = env.admin.patch(&uri, json!({"color": null})).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(b["data"]["color"].is_null());

    // field selection across both parts, with and without id
    let (s, b) = env.admin.get(&format!("{uri}?fields=title,weight")).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"], json!({"title": "anvil 2", "weight": 50}));

    // bulk update by a filter on the flex part
    let (s, b) = env
        .admin
        .patch(
            "/items/product",
            json!({"filter": {"color": {"_eq": "white"}}, "data": {"price": "1"}}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"].as_array().unwrap().len(), 2, "{b}");

    // a create with values for one part only
    let (s, b) = env
        .admin
        .post("/items/product", json!({"title": "flag"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let flag = b["data"]["id"].as_str().unwrap().to_string();
    assert!(b["data"]["color"].is_null());
    assert!(
        flex_doc(&env, &flag).await.is_some(),
        "every item has a flex part"
    );
    // batch create
    let (s, b) = env
        .admin
        .post(
            "/items/product",
            json!([{"title": "gong", "color": "gold"}, {"title": "harp", "weight": 4}]),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert_eq!(b["data"][0]["color"], "gold");
    assert_eq!(b["data"][1]["weight"], 4);

    // delete removes both parts
    let (s, b) = env.admin.delete(&uri).await;
    assert!(s.is_success(), "{b}");
    assert!(flex_doc(&env, id).await.is_none());
    let (s, _) = env.admin.get(&uri).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // validation errors of either part are the usual ones
    let (s, b) = env
        .admin
        .post("/items/product", json!({"title": "x", "weight": "heavy"}))
        .await;
    assert_eq!(
        (s, code(&b)),
        (StatusCode::BAD_REQUEST, "invalid_value"),
        "{b}"
    );
    let (s, b) = env
        .admin
        .post("/items/product", json!({"title": "x", "nope": 1}))
        .await;
    assert_eq!(s.as_u16() / 100, 4, "{b}");
    assert_eq!(code(&b), "unknown_field", "{b}");
    let (s, b) = env
        .admin
        .post("/items/product", json!({"color": "x"}))
        .await;
    assert_eq!(
        (s, code(&b)),
        (StatusCode::UNPROCESSABLE_ENTITY, "missing_field"),
        "{b}"
    );
    assert_eq!(
        redo_rows(&env).await,
        0,
        "completed writes leave no redo rows"
    );
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn filters_and_sorts_run_on_both_parts() {
    let env = Env::with_flex().await;
    product(&env, json!({})).await;
    seed(&env).await;

    // typed filter, flex sort
    let uri = list_uri(
        "product",
        &json!({"price": {"_gte": "10"}}),
        "&sort=-weight",
    );
    let (s, b) = env.admin.get(&uri).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(titles(&b), ["anvil", "easel", "drum", "bell"]);
    // flex filter, typed sort, paging and count
    let uri = list_uri(
        "product",
        &json!({"weight": {"_lt": 10}}),
        "&sort=title&limit=2&offset=1&meta=total_count",
    );
    let (s, b) = env.admin.get(&uri).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(titles(&b), ["candle", "drum"]);
    assert_eq!(b["meta"]["total_count"], 4);
    // conditions on both parts (AND), sort on the flex part
    let uri = list_uri(
        "product",
        &json!({"color": "white", "price": {"_gt": "4"}}),
        "&sort=color,-weight",
    );
    let (s, b) = env.admin.get(&uri).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(titles(&b), ["easel"]);
    // _or within one part
    let uri = list_uri(
        "product",
        &json!({"_or": [{"color": "red"}, {"color": "gold"}]}),
        "&sort=title",
    );
    let (_, b) = env.admin.get(&uri).await;
    assert_eq!(titles(&b), ["bell", "drum"]);
    // nothing matches on the flex side
    let uri = list_uri("product", &json!({"color": "blue"}), "&meta=total_count");
    let (s, b) = env.admin.get(&uri).await;
    assert_eq!((s, &b["meta"]["total_count"]), (StatusCode::OK, &json!(0)));

    // documented limits: _or across the parts, a sort mixing them
    let uri = list_uri(
        "product",
        &json!({"_or": [{"color": "red"}, {"title": "bell"}]}),
        "",
    );
    let (s, b) = env.admin.get(&uri).await;
    assert_eq!(
        (s, code(&b)),
        (StatusCode::NOT_IMPLEMENTED, "not_supported"),
        "{b}"
    );
    let (s, b) = env.admin.get("/items/product?sort=title,weight").await;
    assert_eq!(
        (s, code(&b)),
        (StatusCode::NOT_IMPLEMENTED, "not_supported"),
        "{b}"
    );
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_id_set_larger_than_the_limit_is_refused() {
    let env = Env::with_flex().await;
    product(&env, json!({})).await;
    let n = contentera_server::enforce::HYBRID_MAX_ID_SET + 1;
    let mut left = n;
    while left > 0 {
        let batch = left.min(500);
        let items: Vec<Value> = (0..batch)
            .map(|i| json!({"title": format!("p{left}-{i}"), "color": "same", "price": "1"}))
            .collect();
        let (s, b) = env.admin.post("/items/product", Value::Array(items)).await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
        left -= batch;
    }
    // a flex filter matching more than the id set allows, with a typed sort
    let uri = list_uri("product", &json!({"color": "same"}), "&sort=title");
    let (s, b) = env.admin.get(&uri).await;
    assert_eq!(
        (s, code(&b)),
        (StatusCode::BAD_REQUEST, "limit_exceeded"),
        "{b}"
    );
    // a typed filter matching too many, with a flex sort
    let uri = list_uri("product", &json!({"price": "1"}), "&sort=color");
    let (s, b) = env.admin.get(&uri).await;
    assert_eq!(
        (s, code(&b)),
        (StatusCode::BAD_REQUEST, "limit_exceeded"),
        "{b}"
    );
    // either alone pages through everything
    let (s, b) = env
        .admin
        .get("/items/product?sort=color&limit=5&meta=total_count")
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["meta"]["total_count"], n as u64);
    let uri = list_uri(
        "product",
        &json!({"price": "1"}),
        "&limit=1&meta=total_count",
    );
    let (s, b) = env.admin.get(&uri).await;
    assert_eq!(
        (s, &b["meta"]["total_count"]),
        (StatusCode::OK, &json!(n as u64))
    );
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn permissions_apply_to_both_parts() {
    let env = Env::with_flex().await;
    product(&env, json!({})).await;
    seed(&env).await;
    let role = env.role("clerk").await;
    env.permissions(
        &role,
        json!([
            {"collection": "product", "action": "read", "fields": ["title", "color"],
             "filter": {"color": {"_eq": "white"}, "price": {"_lt": "10"}}},
            {"collection": "product", "action": "update", "fields": ["color", "price"],
             "filter": {"color": {"_eq": "white"}}},
        ]),
    )
    .await;
    let (_, clerk) = env.user("clerk", Some(&role)).await;
    // the row filter spans both parts, the field list both parts
    let (s, b) = clerk.get("/items/product").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(titles(&b), ["candle"]);
    let row = &b["data"][0];
    assert!(
        row.get("weight").is_none() && row.get("price").is_none(),
        "{row}"
    );
    assert_eq!(row["color"], "white");
    let id = row["id"].as_str().unwrap().to_string();
    // a field outside the write list, in either part
    let (s, b) = clerk
        .patch(&format!("/items/product/{id}"), json!({"weight": 3}))
        .await;
    assert_eq!(
        (s, code(&b)),
        (StatusCode::FORBIDDEN, "field_not_allowed"),
        "{b}"
    );
    let (s, b) = clerk
        .patch(&format!("/items/product/{id}"), json!({"title": "c"}))
        .await;
    assert_eq!(
        (s, code(&b)),
        (StatusCode::FORBIDDEN, "field_not_allowed"),
        "{b}"
    );
    // writing a row out of the permission's filter is rolled back in both parts
    let (s, b) = clerk
        .patch(
            &format!("/items/product/{id}"),
            json!({"color": "black", "price": "5"}),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{b}");
    let (_, b) = env.admin.get(&format!("/items/product/{id}")).await;
    assert_eq!(
        (&b["data"]["color"], &b["data"]["price"]),
        (&json!("white"), &json!("3"))
    );
    // within it
    let (s, b) = clerk
        .patch(&format!("/items/product/{id}"), json!({"price": "4"}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn inferred_attributes_go_to_the_flex_part() {
    let env = Env::with_flex().await;
    product(&env, json!({"infer_attributes": true})).await;
    let (s, b) = env
        .admin
        .post("/items/product", json!({"title": "kite", "wingspan": 120}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let id = b["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(b["data"]["wingspan"], 120);
    let doc = flex_doc(&env, &id).await.unwrap();
    assert_eq!(doc["wingspan"], 120);
    let uri = list_uri("product", &json!({"wingspan": {"_gt": 100}}), "");
    let (s, b) = env.admin.get(&uri).await;
    assert_eq!((s, titles(&b)), (StatusCode::OK, vec!["kite".to_string()]));
    env.cleanup().await;
}

// ---------------------------------------------------------- promotion

#[tokio::test(flavor = "multi_thread")]
async fn a_flex_field_is_promoted_to_a_column() {
    let env = Env::with_flex().await;
    product(&env, json!({})).await;
    let ids = seed(&env).await;
    let uri = "/schema/collections/product/fields/sku";

    // a rewrite: it needs confirm, and a dry run shows the plan
    let (s, b) = env.admin.patch(uri, json!({"storage": "typed"})).await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert_eq!(code(&b), "confirmation_required", "{b}");
    let (s, b) = env
        .admin
        .patch(&format!("{uri}?dry_run=true"), json!({"storage": "typed"}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(b["operations"].to_string().contains("promote_field"), "{b}");
    // only on its own
    let (s, b) = env
        .admin
        .patch(
            &format!("{uri}?confirm=true"),
            json!({"storage": "typed", "nullable": false}),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");

    let (s, b) = env
        .admin
        .patch(&format!("{uri}?confirm=true"), json!({"storage": "typed"}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    // the values are in the column, the unique index came with them
    let pool = env.db.pool(2).await;
    let sku: String = sqlx::query_scalar("SELECT sku FROM c_product WHERE id = $1::uuid")
        .bind(&ids[1])
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sku, "SKU-bell");
    assert!(index_exists(&pool, "c_product_sku_key").await);
    // and no longer in the flex part
    let doc = flex_doc(&env, &ids[1]).await.unwrap();
    assert!(doc.get("sku").is_none(), "{doc}");
    assert_eq!(doc["color"], "gold");
    let flex = env.flex_pool().await;
    let live: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flex_attributes WHERE collection = 'product' AND name = 'sku' AND retired_at IS NULL",
    )
    .fetch_one(&flex)
    .await
    .unwrap();
    assert_eq!(live, 0);
    // reads and writes are the same as before
    let (s, b) = env.admin.get(&format!("/items/product/{}", ids[1])).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(
        (&b["data"]["sku"], &b["data"]["color"]),
        (&json!("SKU-bell"), &json!("gold"))
    );
    let (s, b) = env
        .admin
        .post("/items/product", json!({"title": "z", "sku": "SKU-bell"}))
        .await;
    assert_eq!((s, code(&b)), (StatusCode::CONFLICT, "conflict"), "{b}");
    let (s, b) = env
        .admin
        .get(&list_uri("product", &json!({"sku": "SKU-drum"}), ""))
        .await;
    assert_eq!((s, titles(&b)), (StatusCode::OK, vec!["drum".to_string()]));
    // the field is typed in the registry now
    let (_, b) = env.admin.get("/schema").await;
    let f = b["collections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "product")
        .unwrap()["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "sku")
        .unwrap()
        .clone();
    assert!(f.get("storage").is_none(), "{f}");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_promotion_that_does_not_fit_changes_nothing() {
    let env = Env::with_flex().await;
    product(&env, json!({})).await;
    seed(&env).await;
    // The flex part disagrees with the registry about the type (a mirror
    // that went wrong): the promotion is refused and nothing changes.
    let flex = env.flex_pool().await;
    sqlx::query(
        "UPDATE flex_attributes SET value_type = 'text' WHERE collection = 'product' AND name = 'weight'",
    )
    .execute(&flex)
    .await
    .unwrap();
    let (s, b) = env
        .admin
        .patch(
            "/schema/collections/product/fields/weight?confirm=true",
            json!({"storage": "typed"}),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    let pool = env.db.pool(2).await;
    let cols = columns(&pool, "c_product").await;
    assert!(!cols.contains_key("weight"), "the column was rolled back");
    let (_, b) = env.admin.get("/schema").await;
    assert!(b.to_string().contains("\"storage\":\"flex\""), "{b}");
    env.cleanup().await;
}

// -------------------------------------------------------- consistency

#[tokio::test(flavor = "multi_thread")]
async fn a_failure_before_the_main_commit_writes_nothing() {
    let env = Env::with_flex().await;
    product(&env, json!({})).await;
    let ids = seed(&env).await;
    let pool = env.db.pool(2).await;
    let rows = || {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM c_product")
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    // the flex part refuses (unique sku) after the typed row was written
    let (s, b) = env
        .admin
        .post("/items/product", json!({"title": "dup", "sku": "SKU-bell"}))
        .await;
    assert_eq!((s, code(&b)), (StatusCode::CONFLICT, "conflict"), "{b}");
    assert_eq!(rows().await, 5, "the typed row was rolled back");
    // an update of both parts refused by the flex part leaves the typed part
    let (s, b) = env
        .admin
        .patch(
            &format!("/items/product/{}", ids[0]),
            json!({"title": "changed", "sku": "SKU-bell"}),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    let (_, b) = env.admin.get(&format!("/items/product/{}", ids[0])).await;
    assert_eq!(b["data"]["title"], "anvil");
    assert_eq!(redo_rows(&env).await, 0);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_flex_commit_is_seen_by_readers_and_replayed() {
    // no periodic repair: the test drives it
    let mut opts = test_options();
    opts.hybrid_repair_interval = None;
    let env = Env::with_flex_options(opts).await;
    // its own collection: the failpoint is global to the test binary
    product_named(&env, "gadget", json!({})).await;
    let ids = seed_named(&env, "gadget").await;
    let uri = format!("/items/gadget/{}", ids[0]);

    // the main database commits, the flex commit is lost
    contentera_server::enforce::hybrid_testing::fail_next_flex_commit("gadget");
    let (s, b) = env
        .admin
        .patch(&uri, json!({"title": "anvil 2", "color": "blue"}))
        .await;
    assert_eq!(s, StatusCode::OK, "the write is acknowledged: {b}");
    assert_eq!(redo_rows(&env).await, 1);
    assert_eq!(flex_doc(&env, &ids[0]).await.unwrap()["color"], "black");
    // readers see the committed write
    let (_, b) = env.admin.get(&uri).await;
    assert_eq!(
        (&b["data"]["title"], &b["data"]["color"]),
        (&json!("anvil 2"), &json!("blue"))
    );

    // the next write of the collection replays it first
    let (s, b) = env
        .admin
        .patch(&format!("/items/gadget/{}", ids[1]), json!({"weight": 3}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(redo_rows(&env).await, 0);
    assert_eq!(flex_doc(&env, &ids[0]).await.unwrap()["color"], "blue");

    // a lost create (repaired by the next write) and a lost delete (repaired
    // by the periodic repair)
    contentera_server::enforce::hybrid_testing::fail_next_flex_commit("gadget");
    let (s, b) = env
        .admin
        .post("/items/gadget", json!({"title": "new", "color": "teal"}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let new = b["data"]["id"].as_str().unwrap().to_string();
    assert!(flex_doc(&env, &new).await.is_none());
    let (_, b) = env.admin.get(&format!("/items/gadget/{new}")).await;
    assert_eq!(b["data"]["color"], "teal", "{b}");
    assert_eq!(redo_rows(&env).await, 1);
    contentera_server::enforce::hybrid_testing::fail_next_flex_commit("gadget");
    let (s, b) = env.admin.delete(&format!("/items/gadget/{}", ids[2])).await;
    assert!(s.is_success(), "{b}");
    assert!(flex_doc(&env, &ids[2]).await.is_some());
    assert_eq!(redo_rows(&env).await, 1, "only the delete is pending");
    assert_eq!(flex_doc(&env, &new).await.unwrap()["color"], "teal");
    // a flex sort never shows the deleted item even before the repair
    let (_, b) = env.admin.get("/items/gadget?sort=color").await;
    assert!(!titles(&b).contains(&"candle".to_string()), "{b}");

    let n = env.node.enforcer.repair_hybrid().await.unwrap();
    assert_eq!(n, 1);
    assert_eq!(redo_rows(&env).await, 0);
    assert_eq!(flex_doc(&env, &new).await.unwrap()["color"], "teal");
    assert!(flex_doc(&env, &ids[2]).await.is_none());
    let uri = list_uri("gadget", &json!({"color": "teal"}), "");
    let (_, b) = env.admin.get(&uri).await;
    assert_eq!(titles(&b), ["new"]);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_flex_database_refuses_hybrid_writes_cleanly() {
    let proxy = Proxy::start(&pg_addr(), 0).await;
    let port = proxy.port;
    let real = pg_addr();
    let env =
        Env::with_flex_url(move |flex| flex.url().replacen(&real, &format!("127.0.0.1:{port}"), 1))
            .await;
    product(&env, json!({})).await;
    let ids = seed(&env).await;
    env.collection("plain", json!([{"name": "t", "type": "string"}]))
        .await;
    let main = env.db.pool(2).await;

    proxy.cut();
    let (s, b) = env
        .admin
        .post("/items/product", json!({"title": "x", "color": "y"}))
        .await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE, "{b}");
    let (s, b) = env
        .admin
        .patch(
            &format!("/items/product/{}", ids[0]),
            json!({"title": "typed only"}),
        )
        .await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE, "{b}");
    assert_eq!(count(&main, "c_product").await, 5, "nothing was written");
    let title: String = sqlx::query_scalar("SELECT title FROM c_product WHERE id = $1::uuid")
        .bind(&ids[0])
        .fetch_one(&main)
        .await
        .unwrap();
    assert_eq!(title, "anvil");
    let (s, b) = env.admin.get("/items/product").await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE, "{b}");
    // typed collections do not care
    let (s, b) = env.admin.post("/items/plain", json!({"t": "ok"})).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");

    // back: it recovers by itself
    let _proxy = Proxy::start(&pg_addr(), port).await;
    let back = wait_until(std::time::Duration::from_secs(20), || {
        let c = env.admin.clone();
        async move { c.get("/items/product").await.0 == StatusCode::OK }
    })
    .await;
    assert!(back.is_some(), "flex never recovered");
    env.cleanup().await;
}

/// `host:port` of the test server.
fn pg_addr() -> String {
    let url = test_url();
    let after = url.split_once('@').map_or(url.as_str(), |(_, r)| r);
    after.split('/').next().unwrap().to_string()
}

/// A TCP forwarder in front of PostgreSQL that a test can cut (the flex
/// database becomes unreachable) and restore.
struct Proxy {
    port: u16,
    target: String,
    tasks: std::sync::Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl Proxy {
    async fn start(target: &str, port: u16) -> std::sync::Arc<Proxy> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .expect("bind the proxy");
        let port = listener.local_addr().unwrap().port();
        let proxy = std::sync::Arc::new(Proxy {
            port,
            target: target.to_string(),
            tasks: Default::default(),
        });
        let me = proxy.clone();
        let accept = tokio::spawn(async move {
            while let Ok((mut client, _)) = listener.accept().await {
                let target = me.target.clone();
                let conn = tokio::spawn(async move {
                    if let Ok(mut server) = tokio::net::TcpStream::connect(&target).await {
                        let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
                    }
                });
                me.tasks.lock().unwrap().push(conn);
            }
        });
        proxy.tasks.lock().unwrap().push(accept);
        proxy
    }

    fn cut(&self) {
        for t in self.tasks.lock().unwrap().drain(..) {
            t.abort();
        }
    }
}
