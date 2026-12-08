//! Counting without reading rows (`limit=0` + `meta=total_count`, which is also
//! how the post-write checks of a permission count): no row statement runs,
//! and the answers and the checks stay the same on typed and flex collections.

mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};

async fn setup(env: &Env, name: &str, mode: &str) -> Client {
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": name, "mode": mode, "fields": [
                {"name": "title", "type": "string"},
                {"name": "views", "type": "integer"},
                {"name": "vis", "type": "string"},
            ]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    for i in 0..12 {
        let (s, b) = env
            .admin
            .post(
                &format!("/items/{name}"),
                json!({"title": format!("t{i}"), "views": i, "vis": if i % 3 == 0 { "private" } else { "public" }}),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
    }
    let role = env.role(&format!("r_{name}")).await;
    env.permissions(
        &role,
        json!([
            {"collection": name, "action": "read", "fields": null,
             "filter": {"vis": {"_eq": "public"}}},
            {"collection": name, "action": "create", "fields": null, "filter": null,
             "validation": {"views": {"_gte": 0}}, "presets": {"vis": "public"}},
            {"collection": name, "action": "update", "fields": ["title", "views", "vis"],
             "filter": {"vis": {"_eq": "public"}}, "validation": {"views": {"_lt": 100}}},
        ]),
    )
    .await;
    env.user(&format!("u_{name}"), Some(&role)).await.1
}

async fn total(c: &Client, uri: &str) -> (Value, u64) {
    let (s, b) = c.get(uri).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let n = b["meta"]["total_count"].as_u64().unwrap();
    (b["data"].clone(), n)
}

#[tokio::test(flavor = "multi_thread")]
async fn limit_zero_counts_and_the_write_checks_still_hold() {
    let env = Env::with_flex().await;
    for (name, mode) in [("ct", "typed"), ("cf", "flex")] {
        let user = setup(&env, name, mode).await;

        // administrator: every row; the role: only its rows; no rows are returned
        let (data, n) = total(
            &env.admin,
            &format!("/items/{name}?limit=0&meta=total_count"),
        )
        .await;
        assert_eq!((data, n), (json!([]), 12), "{mode}");
        let (data, n) = total(&user, &format!("/items/{name}?limit=0&meta=total_count")).await;
        assert_eq!(
            (data, n),
            (json!([]), 8),
            "{mode}: the row filter applies to the count"
        );
        // a filter and an offset do not change what is counted
        let uri = list_uri(
            name,
            &json!({"views": {"_gte": 6}}),
            "limit=0&offset=3&meta=total_count",
        );
        let (_, n) = total(&user, &uri).await;
        assert_eq!(n, 4, "{mode}"); // 6..12 are 7 rows, the public ones: 7, 8, 10, 11

        // GraphQL: the count without items
        let q = format!("{{ {name}_list(limit: 0) {{ items {{ id }} total_count }} }}");
        let (s, b) = user.post("/graphql", json!({"query": q})).await;
        assert_eq!(s, StatusCode::OK, "{b}");
        assert_eq!(
            b["data"][format!("{name}_list")]["total_count"],
            8,
            "{mode}: {b}"
        );
        assert_eq!(
            b["data"][format!("{name}_list")]["items"],
            json!([]),
            "{mode}"
        );

        // post-write checks (they count with limit 0): validation, then row scope
        let (s, b) = user
            .post(
                &format!("/items/{name}"),
                json!({"title": "neg", "views": -1}),
            )
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{mode}: {b}");
        assert_eq!(b["error"]["code"], "validation_failed", "{mode}: {b}");
        let (s, b) = user
            .post(
                &format!("/items/{name}"),
                json!({"title": "ok", "views": 1}),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{mode}: {b}");
        let id = b["data"]["id"].as_str().unwrap().to_string();
        // moving the row out of the role's rows is refused and rolled back
        let (s, b) = user
            .patch(&format!("/items/{name}/{id}"), json!({"vis": "private"}))
            .await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{mode}: {b}");
        let (s, b) = user
            .patch(&format!("/items/{name}/{id}"), json!({"views": 100}))
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{mode}: {b}");
        let (s, b) = env.admin.get(&format!("/items/{name}/{id}")).await;
        assert_eq!(s, StatusCode::OK, "{mode}: {b}");
        assert_eq!(
            (b["data"]["vis"].clone(), b["data"]["views"].clone()),
            (json!("public"), json!(1))
        );
        let (s, _) = user
            .patch(&format!("/items/{name}/{id}"), json!({"views": 50}))
            .await;
        assert_eq!(s, StatusCode::OK, "{mode}");
    }
    env.cleanup().await;
}
