//! One SQL statement per expansion level, whatever the number of rows
//! (ADR-019 B2): nested REST `expand` / dotted `fields` and nested GraphQL
//! relation fields read each relation of each level with one batched
//! statement, never one per parent row (no N+1).
//!
//! Statements are counted with a tracing layer on `sqlx::query` events (the
//! statement text sqlx logs for every query it runs). Only statements that
//! read the content tables (`"c_..."`) count, so the server's own queries
//! (sessions, schema sync) do not disturb the numbers. The layer is global,
//! so this file holds a single test.

mod common;

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context, prelude::*};

#[derive(Clone, Default)]
struct Statements(Arc<Mutex<Vec<String>>>);

struct Sql(Option<String>);

impl Visit for Sql {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "db.statement" {
            self.0 = Some(value.to_string());
        }
    }
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "db.statement" && self.0.is_none() {
            self.0 = Some(format!("{value:?}"));
        }
    }
}

impl<S: Subscriber> Layer<S> for Statements {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        if event.metadata().target() != "sqlx::query" {
            return;
        }
        let mut v = Sql(None);
        event.record(&mut v);
        if let Some(sql) = v.0
            && sql.contains("\"c_")
        {
            self.0.lock().unwrap().push(sql);
        }
    }
}

impl Statements {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

async fn add(env: &Env, coll: &str, body: Value) -> String {
    let (s, b) = env.admin.post(&format!("/items/{coll}"), body).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    b["data"]["id"].as_str().unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn one_statement_per_expansion_level() {
    let statements = Statements::default();
    tracing_subscriber::registry()
        .with(statements.clone())
        .init();

    let env = Env::new().await;
    env.collection("org", json!([{"name": "name", "type": "string"}]))
        .await;
    env.collection("tag", json!([{"name": "label", "type": "string"}]))
        .await;
    for body in [
        json!({"name": "person", "fields": [{"name": "name", "type": "string"}],
               "relations": [{"name": "org", "kind": "many_to_one", "target": "org", "inverse": "members"}]}),
        json!({"name": "article", "fields": [{"name": "title", "type": "string"}],
               "relations": [
                   {"name": "author", "kind": "many_to_one", "target": "person", "inverse": "articles"},
                   {"name": "tags", "kind": "many_to_many", "target": "tag", "inverse": "articles"}]}),
    ] {
        let (s, b) = env.admin.post("/schema/collections", body).await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
    }
    // A reader with a row filter on every related collection, so the
    // permission checks are part of what is counted.
    let role = env.role("reader").await;
    env.permissions(
        &role,
        json!([
            {"collection": "org", "action": "read", "filter": {"name": {"_nnull": true}}},
            {"collection": "person", "action": "read", "filter": {"name": {"_nnull": true}}},
            {"collection": "article", "action": "read", "filter": {"title": {"_nnull": true}}},
            {"collection": "tag", "action": "read", "filter": {"label": {"_nnull": true}}},
        ]),
    )
    .await;
    let (_, reader) = env.user("reader", Some(&role)).await;

    // Requests and their expected statement count: one for the list, plus
    // one per expanded relation per level.
    let rest = [
        ("/items/org?expand=members", 2),
        ("/items/org?expand=members.articles.tags", 4),
        (
            "/items/article?expand=author.org,tags.articles&fields=title,author.name,author.org.name,tags.label,tags.articles.title",
            5,
        ),
        (
            "/items/tag?fields=label,articles.title,articles.author.name",
            3,
        ),
    ];
    let graphql = [
        (
            "{ org_list(limit: 20) { items { name members(limit: 20) { items { name articles(limit: 20) { items { title tags { label } } } } } } } }",
            4,
        ),
        (
            "{ tag_list(limit: 20) { items { label articles(limit: 20) { items { title author { name org { name } } } } } } }",
            4,
        ),
    ];

    // Grow the data between rounds: the counts must not change.
    let mut tags = Vec::new();
    for round in 0..3 {
        let org = add(&env, "org", json!({"name": format!("org{round}")})).await;
        tags.push(add(&env, "tag", json!({"label": format!("t{round}")})).await);
        for p in 0..3 {
            let person = add(
                &env,
                "person",
                json!({"name": format!("p{round}-{p}"), "org_id": org}),
            )
            .await;
            for a in 0..3 {
                add(
                    &env,
                    "article",
                    json!({"title": format!("a{round}-{p}-{a}"), "author_id": person, "tags": tags}),
                )
                .await;
            }
        }
        for client in [&env.admin, &reader] {
            for (uri, want) in rest {
                statements.take();
                let (s, b) = client.get(uri).await;
                assert_eq!(s, StatusCode::OK, "{uri}: {b}");
                assert!(!b["data"].as_array().unwrap().is_empty());
                let got = statements.take();
                assert_eq!(got.len(), want, "round {round}, {uri}: {got:#?}");
            }
            for (q, want) in graphql {
                statements.take();
                let (s, b) = client.post("/graphql", json!({"query": q})).await;
                assert_eq!(s, StatusCode::OK, "{b}");
                assert!(b.get("errors").is_none(), "{q}: {b}");
                let got = statements.take();
                assert_eq!(got.len(), want, "round {round}, {q}: {got:#?}");
            }
        }
    }
    // The nested data really is there.
    let (_, b) = env
        .admin
        .get("/items/org?sort=name&limit=1&expand=members.articles.tags")
        .await;
    let first = &b["data"][0]["members"][0]["articles"][0];
    assert_eq!(first["title"], "a0-0-0");
    assert_eq!(first["tags"].as_array().unwrap().len(), 1);
    env.cleanup().await;
}
