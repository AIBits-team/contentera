//! `Idempotency-Key` on writes (ADR-021) against PostgreSQL: one write and
//! the same answer for a repeated key, 422 for a reused key, 409 while the
//! first request is in flight, takeover after a vanished request, fencing,
//! expiry and purge, and the same header on GraphQL, SOAP, flex collections
//! and change sets.

mod common;

use std::time::Duration;

use axum::{
    body::Body,
    http::{Method, StatusCode},
};
use common::*;
use contentera_connect::{
    PostgresConnector,
    idempotency::{self as store, Begin, Effect, Keyed, MarkError, Settings},
};
use serde_json::{Value, json};
use sqlx::PgPool;

const KEY: &str = "idempotency-key";

/// A JSON request with an `Idempotency-Key`.
async fn keyed(c: &Client, method: Method, uri: &str, key: &str, body: Option<Value>) -> Reply {
    match body {
        Some(b) => {
            c.request(
                method,
                uri,
                &[("content-type", "application/json"), (KEY, key)],
                Body::from(b.to_string()),
            )
            .await
        }
        None => c.request(method, uri, &[(KEY, key)], Body::empty()).await,
    }
}

fn replayed(r: &Reply) -> bool {
    r.headers
        .get("idempotent-replayed")
        .is_some_and(|v| v == "true")
}

async fn activities(pool: &PgPool, action: &str, collection: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM ochna_activity WHERE action = $1 AND collection = $2")
        .bind(action)
        .bind(collection)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn admin_principal(env: &Env) -> String {
    let (_, me) = env.admin.get("/users/me").await;
    format!("user:{}", me["data"]["id"].as_str().unwrap())
}

#[tokio::test]
async fn the_same_key_twice_writes_once_and_answers_the_same() {
    let env = Env::new().await;
    env.article_collection().await;
    let pool = env.node.service.pool().clone();
    let body = json!({"title": "once", "views": 1});

    let first = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "k-create",
        Some(body.clone()),
    )
    .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.json());
    assert!(!replayed(&first));
    let second = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "k-create",
        Some(body.clone()),
    )
    .await;
    assert_eq!(second.status, StatusCode::CREATED);
    assert!(replayed(&second));
    assert_eq!(second.body, first.body, "the identical response");
    assert_eq!(
        second.headers.get("content-type"),
        first.headers.get("content-type")
    );
    assert_eq!(env.article_count().await, 1, "one write");
    assert_eq!(
        activities(&pool, "item.create", "article").await,
        1,
        "one audit entry"
    );

    // without a key the same body is a second write
    let (s, _) = env.admin.post("/items/article", body).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(env.article_count().await, 2);

    // PATCH and DELETE: the repeated request is not applied again (a second
    // delete would otherwise answer 404)
    let id = first.json()["data"]["id"].as_str().unwrap().to_string();
    let uri = format!("/items/article/{id}");
    let p1 = keyed(
        &env.admin,
        Method::PATCH,
        &uri,
        "k-patch",
        Some(json!({"views": 2})),
    )
    .await;
    assert_eq!(p1.status, StatusCode::OK, "{}", p1.json());
    // someone else changes the item in between: the replay still answers what
    // the first PATCH answered and does not overwrite the newer value
    let (s, _) = env.admin.patch(&uri, json!({"views": 3})).await;
    assert_eq!(s, StatusCode::OK);
    let p2 = keyed(
        &env.admin,
        Method::PATCH,
        &uri,
        "k-patch",
        Some(json!({"views": 2})),
    )
    .await;
    assert_eq!((p2.status, replayed(&p2)), (StatusCode::OK, true));
    assert_eq!(p2.body, p1.body);
    let (_, item) = env.admin.get(&uri).await;
    assert_eq!(item["data"]["views"], 3);
    assert_eq!(activities(&pool, "item.update", "article").await, 2);

    let d1 = keyed(&env.admin, Method::DELETE, &uri, "k-delete", None).await;
    assert!(d1.status.is_success(), "{}", d1.json());
    let d2 = keyed(&env.admin, Method::DELETE, &uri, "k-delete", None).await;
    assert_eq!((d2.status, replayed(&d2)), (d1.status, true));
    assert_eq!(d2.body, d1.body);
    assert_eq!(activities(&pool, "item.delete", "article").await, 1);

    // reads ignore the header
    let g = keyed(&env.admin, Method::GET, &uri, "k-get", None).await;
    assert_eq!((g.status, replayed(&g)), (StatusCode::NOT_FOUND, false));
    env.cleanup().await;
}

#[tokio::test]
async fn a_key_reused_for_a_different_request_is_422() {
    let env = Env::new().await;
    env.article_collection().await;
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "k1",
        Some(json!({"title": "a"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED);
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "k1",
        Some(json!({"title": "b"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.json()["error"]["code"], "idempotency_key_reused");
    // a different query string is a different request too
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article?fields=id",
        "k1",
        Some(json!({"title": "a"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(env.article_count().await, 1);

    // the scope is caller + method + path: the same key elsewhere is new
    env.collection("note", json!([{"name": "title", "type": "string"}]))
        .await;
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/note",
        "k1",
        Some(json!({"title": "b"})),
    )
    .await;
    assert_eq!((r.status, replayed(&r)), (StatusCode::CREATED, false));
    let role = env.role("writer").await;
    env.permissions(
        &role,
        json!([{"collection": "article", "action": "create", "fields": ["*"]},
               {"collection": "article", "action": "read", "fields": ["*"]}]),
    )
    .await;
    let (_, other) = env.user("w", Some(&role)).await;
    let r = keyed(
        &other,
        Method::POST,
        "/items/article",
        "k1",
        Some(json!({"title": "b"})),
    )
    .await;
    assert_eq!(
        (r.status, replayed(&r)),
        (StatusCode::CREATED, false),
        "{}",
        r.json()
    );
    assert_eq!(env.article_count().await, 2);
    env.cleanup().await;
}

#[tokio::test]
async fn bad_keys_and_routes_that_ignore_the_header() {
    let env = Env::new().await;
    env.article_collection().await;
    let long = "k".repeat(256);
    for bad in [long.as_str(), "with space", "\"\""] {
        let r = keyed(
            &env.admin,
            Method::POST,
            "/items/article",
            bad,
            Some(json!({"title": "a"})),
        )
        .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(r.json()["error"]["code"], "invalid_idempotency_key");
    }
    // the quoted form of the draft is the same key as the bare one
    let a = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "\"q-1\"",
        Some(json!({"title": "a"})),
    )
    .await;
    let b = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "q-1",
        Some(json!({"title": "a"})),
    )
    .await;
    assert_eq!(
        (a.status, b.status, replayed(&b)),
        (StatusCode::CREATED, StatusCode::CREATED, true)
    );
    assert_eq!(env.article_count().await, 1);

    // credential exchanges are never stored: two logins, two tokens
    let login = json!({"email": ADMIN_EMAIL, "password": ADMIN_PASSWORD});
    let l1 = keyed(
        &env.anon,
        Method::POST,
        "/auth/login",
        "login",
        Some(login.clone()),
    )
    .await;
    let l2 = keyed(&env.anon, Method::POST, "/auth/login", "login", Some(login)).await;
    assert_eq!(
        (l1.status, l2.status, replayed(&l2)),
        (StatusCode::OK, StatusCode::OK, false)
    );
    // an unauthenticated keyed request gets the handler's own 401
    let r = keyed(
        &env.admin.with_token("nope"),
        Method::POST,
        "/items/article",
        "x",
        Some(json!({"title": "a"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ochna_idempotency")
        .fetch_one(env.node.service.pool())
        .await
        .unwrap();
    assert_eq!(rows, 1, "only the keyed article create was recorded");
    env.cleanup().await;
}

#[tokio::test]
async fn a_request_in_flight_answers_409_and_a_vanished_one_is_taken_over() {
    let env = Env::new().await;
    env.article_collection().await;
    let pool = env.node.service.pool().clone();
    let db = PostgresConnector::new(pool.clone());
    let principal = admin_principal(&env).await;
    let body = json!({"title": "flight"});
    let request = |key: &'static str| Keyed {
        principal: &principal,
        method: "POST",
        path: "/items/article",
        key,
        fingerprint: store::fingerprint("", "application/json", body.to_string().as_bytes()),
    };

    // another request holds the claim: 409, nothing written
    let held = db
        .begin_keyed(&request("busy"), Settings::default(), Effect::None)
        .await
        .unwrap();
    assert!(matches!(held, Begin::Claimed(_)));
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "busy",
        Some(body.clone()),
    )
    .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.json()["error"]["code"], "idempotency_key_in_use");
    assert_eq!(r.headers.get("retry-after").unwrap(), "1");
    assert_eq!(env.article_count().await, 0);

    // its holder vanished (lease over) before anything committed: a retry
    // takes the claim over and executes
    let short = Settings {
        lease: Duration::from_millis(1),
        ..Settings::default()
    };
    let Begin::Claimed(old) = db
        .begin_keyed(&request("vanished"), short, Effect::None)
        .await
        .unwrap()
    else {
        panic!("not claimed");
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "vanished",
        Some(body.clone()),
    )
    .await;
    assert_eq!(
        (r.status, replayed(&r)),
        (StatusCode::CREATED, false),
        "{}",
        r.json()
    );
    assert_eq!(env.article_count().await, 1);
    // ... and the old holder can no longer commit a write
    let mut tx = pool.begin().await.unwrap();
    let marked = store::mark_committed(&mut tx, &old).await;
    assert!(matches!(marked, Err(MarkError::Superseded)));
    drop(tx);
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "vanished",
        Some(body.clone()),
    )
    .await;
    assert_eq!((r.status, replayed(&r)), (StatusCode::CREATED, true));

    // its holder vanished after its write committed: never executed again
    let Begin::Claimed(c) = db
        .begin_keyed(&request("committed"), short, Effect::None)
        .await
        .unwrap()
    else {
        panic!("not claimed");
    };
    let mut tx = pool.begin().await.unwrap();
    store::mark_committed(&mut tx, &c).await.unwrap();
    tx.commit().await.unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "committed",
        Some(body.clone()),
    )
    .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.json()["error"]["code"], "idempotency_outcome_lost");
    assert_eq!(r.json()["error"]["details"]["applied"], true);
    // a route whose writes do not mark themselves: "unknown", not re-run
    let Begin::Claimed(_) = db
        .begin_keyed(&request("possible"), short, Effect::Possible)
        .await
        .unwrap()
    else {
        panic!("not claimed");
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "possible",
        Some(body),
    )
    .await;
    assert_eq!(r.json()["error"]["details"]["applied"], "unknown");
    assert_eq!(env.article_count().await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn a_failed_write_releases_the_key_and_a_refused_one_is_replayed() {
    let env = Env::new().await;
    env.article_collection().await;
    // 4xx answers are part of the record: the same request gets the same 422
    let r1 = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "bad",
        Some(json!({"views": 1})),
    )
    .await;
    assert_eq!(r1.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", r1.json());
    let r2 = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "bad",
        Some(json!({"views": 1})),
    )
    .await;
    assert_eq!((r2.status, replayed(&r2)), (r1.status, true));

    // a 5xx with nothing committed releases the key: the retry executes
    let pool = env.node.service.pool().clone();
    sqlx::query("ALTER TABLE c_article RENAME TO c_article_away")
        .execute(&pool)
        .await
        .unwrap();
    let f = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "retry-me",
        Some(json!({"title": "t"})),
    )
    .await;
    assert!(f.status.is_server_error(), "{}", f.json());
    sqlx::query("ALTER TABLE c_article_away RENAME TO c_article")
        .execute(&pool)
        .await
        .unwrap();
    let ok = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "retry-me",
        Some(json!({"title": "t"})),
    )
    .await;
    assert_eq!(
        (ok.status, replayed(&ok)),
        (StatusCode::CREATED, false),
        "{}",
        ok.json()
    );
    assert_eq!(env.article_count().await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn graphql_and_soap_carry_the_key_in_the_same_header() {
    let env = Env::new().await;
    env.article_collection().await;
    let pool = env.node.service.pool().clone();

    let gql = json!({"query": r#"mutation { create_article(data: {title: "g"}) { id title } }"#});
    let g1 = keyed(
        &env.admin,
        Method::POST,
        "/graphql",
        "gql-1",
        Some(gql.clone()),
    )
    .await;
    assert_eq!(g1.status, StatusCode::OK);
    assert!(g1.json()["errors"].is_null(), "{}", g1.json());
    let g2 = keyed(&env.admin, Method::POST, "/graphql", "gql-1", Some(gql)).await;
    assert_eq!((g2.status, replayed(&g2)), (StatusCode::OK, true));
    assert_eq!(g2.body, g1.body);
    assert_eq!(env.article_count().await, 1);

    let envelope = r#"<?xml version="1.0" encoding="UTF-8"?><e:Envelope xmlns:e="http://schemas.xmlsoap.org/soap/envelope/" xmlns:o="urn:contentera:soap:v1"><e:Body><o:create_article><o:item><o:title>s</o:title></o:item></o:create_article></e:Body></e:Envelope>"#;
    let soap = |key: &'static str| {
        let admin = env.admin.clone();
        async move {
            admin
                .request(
                    Method::POST,
                    "/soap",
                    &[("content-type", "text/xml; charset=utf-8"), (KEY, key)],
                    Body::from(envelope),
                )
                .await
        }
    };
    let s1 = soap("soap-1").await;
    assert_eq!(
        s1.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&s1.body)
    );
    let s2 = soap("soap-1").await;
    assert_eq!((s2.status, replayed(&s2)), (StatusCode::OK, true));
    assert_eq!(s2.body, s1.body);
    assert_eq!(env.article_count().await, 2);
    assert_eq!(activities(&pool, "item.create", "article").await, 2);
    env.cleanup().await;
}

#[tokio::test]
async fn flex_collections_and_change_sets() {
    let env = Env::with_flex().await;
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "loose", "mode": "flex", "fields": [{"name": "title", "type": "string"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let pool = env.node.service.pool().clone();
    let f1 = keyed(
        &env.admin,
        Method::POST,
        "/items/loose",
        "flex-1",
        Some(json!({"title": "f"})),
    )
    .await;
    assert_eq!(f1.status, StatusCode::CREATED, "{}", f1.json());
    let f2 = keyed(
        &env.admin,
        Method::POST,
        "/items/loose",
        "flex-1",
        Some(json!({"title": "f"})),
    )
    .await;
    assert_eq!((f2.status, replayed(&f2)), (StatusCode::CREATED, true));
    assert_eq!(f2.body, f1.body);
    let (_, list) = env.admin.get("/items/loose?meta=total_count").await;
    assert_eq!(list["meta"]["total_count"], 1);
    assert_eq!(activities(&pool, "item.create", "loose").await, 1);
    let effect: String =
        sqlx::query_scalar("SELECT effect FROM ochna_idempotency WHERE key = 'flex-1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        effect, "committed",
        "the log commit after the flex commit confirms it"
    );

    // a change set (and the schema change it applies) once
    let proposal = json!({"title": "t", "reason": "r", "ops": [
        {"kind": "schema", "action": "create_collection", "name": "tagged",
         "fields": [{"name": "t", "type": "string"}]}
    ]});
    let c1 = keyed(
        &env.admin,
        Method::POST,
        "/change-sets",
        "cs-1",
        Some(proposal.clone()),
    )
    .await;
    assert_eq!(c1.status, StatusCode::CREATED, "{}", c1.json());
    let c2 = keyed(
        &env.admin,
        Method::POST,
        "/change-sets",
        "cs-1",
        Some(proposal),
    )
    .await;
    assert_eq!((c2.status, replayed(&c2)), (StatusCode::CREATED, true));
    assert_eq!(c2.body, c1.body);
    let sets: i64 = sqlx::query_scalar("SELECT count(*) FROM ochna_change_sets")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sets, 1);
    assert_eq!(
        activities(&pool, "change_set.propose", "$change_sets").await,
        1
    );
    env.cleanup().await;
}

#[tokio::test]
async fn records_expire_and_are_purged() {
    let mut opts = test_options();
    opts.idempotency.ttl = Duration::from_secs(1);
    let env = Env::with_options(opts).await;
    env.article_collection().await;
    let pool = env.node.service.pool().clone();
    let body = json!({"title": "e"});
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "exp",
        Some(body.clone()),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    // expired: the key is new again
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "exp",
        Some(body),
    )
    .await;
    assert_eq!((r.status, replayed(&r)), (StatusCode::CREATED, false));
    assert_eq!(env.article_count().await, 2);
    let _ = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "other",
        Some(json!({"title": "o"})),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let purged = contentera_server::idempotency::purge(&PostgresConnector::new(pool.clone()))
        .await
        .unwrap();
    assert_eq!(purged, 2);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM ochna_idempotency")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn keyed_bodies_are_buffered_up_to_the_limit_of_their_route() {
    // JSON routes are limited by CONTENTERA_BODY_LIMIT_BYTES, SOAP by its own
    // CONTENTERA_SOAP_MAX_BODY_BYTES (1 MiB): a keyed SOAP request above the
    // JSON limit is executed, a keyed JSON one is 413 as without a key.
    let mut opts = test_options();
    opts.body_limit = 1500;
    let env = Env::with_options(opts).await;
    env.article_collection().await;
    let long = "x".repeat(3000);

    let json_body = json!({"title": "big", "body": long});
    let r = keyed(
        &env.admin,
        Method::POST,
        "/items/article",
        "big-json",
        Some(json_body),
    )
    .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(env.article_count().await, 0);

    let envelope = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><e:Envelope xmlns:e="http://schemas.xmlsoap.org/soap/envelope/" xmlns:o="urn:contentera:soap:v1"><e:Body><o:create_article><o:item><o:title>big</o:title><o:body>{long}</o:body></o:item></o:create_article></e:Body></e:Envelope>"#
    );
    let soap = || {
        env.admin.request(
            Method::POST,
            "/soap",
            &[
                ("content-type", "text/xml; charset=utf-8"),
                (KEY, "big-soap"),
            ],
            Body::from(envelope.clone()),
        )
    };
    let s1 = soap().await;
    assert_eq!(
        s1.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&s1.body)
    );
    let s2 = soap().await;
    assert_eq!((s2.status, replayed(&s2)), (StatusCode::OK, true));
    assert_eq!(env.article_count().await, 1);
    env.cleanup().await;
}
