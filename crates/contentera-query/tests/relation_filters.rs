//! Filters across typed relations (ADR-019, B2) against a real PostgreSQL:
//! dotted paths through a many-to-one, a many-to-many (any linked item
//! matches), the inverse of both, `_contains` / `_empty` on a many-to-many
//! list, and the caller's scope on the related collections (row filter and
//! readable fields), which a path can never get around.

mod common;

use std::collections::BTreeMap;

use common::*;
use contentera_query::{Scope, VarContext};
use contentera_schema::{ApplyOptions, Change, CollectionDef, FieldDef, FieldType, RelationDef};
use serde_json::{Value, json};

/// org <- person.org (inverse `members`); person <- article.author (inverse
/// `articles`); article -> tag (many-to-many `tags`, inverse `articles`).
async fn blog(db: &TestDb) {
    db.collection("org", vec![FieldDef::new("name", FieldType::String)])
        .await;
    db.collection("tag", vec![FieldDef::new("label", FieldType::String)])
        .await;
    let person = CollectionDef::new(
        "person",
        vec![
            FieldDef::new("name", FieldType::String),
            FieldDef::new("secret", FieldType::String),
            FieldDef::new("hidden", FieldType::Boolean),
        ],
    )
    .with_relation(RelationDef::many_to_one("org", "org").with_inverse("members"));
    let article = CollectionDef::new("article", vec![FieldDef::new("title", FieldType::String)])
        .with_relation(RelationDef::many_to_one("author", "person").with_inverse("articles"))
        .with_relation(RelationDef::many_to_many("tags", "tag").with_inverse("articles"))
        .with_relation(RelationDef::many_to_one("reviewer", "person"));
    for c in [person, article] {
        db.service
            .apply(
                Change::CreateCollection(c),
                ApplyOptions {
                    dry_run: false,
                    confirm: true,
                },
            )
            .await
            .unwrap();
    }
}

async fn create(db: &TestDb, collection: &str, item: Value) -> String {
    let out = db
        .ok(json!({"op": "create", "collection": collection, "items": [item]}))
        .await;
    out.rows[0]["id"].as_str().unwrap().to_string()
}

fn read(collection: &str, filter: Value) -> Value {
    json!({"op": "read", "collection": collection, "filter": filter,
           "sort": [{"field": "created_at"}]})
}

struct Data {
    t_rust: String,
    t_go: String,
}

/// Orgs acme, init; people ada (acme), bob (init, hidden), cy (no org);
/// articles a1 by ada tagged rust+go, a2 by bob tagged go, a3 by nobody.
async fn data(db: &TestDb) -> Data {
    let acme = create(db, "org", json!({"name": "acme"})).await;
    let init = create(db, "org", json!({"name": "init"})).await;
    let ada = create(
        db,
        "person",
        json!({"name": "Ada", "secret": "s-ada", "hidden": false, "org_id": acme}),
    )
    .await;
    let bob = create(
        db,
        "person",
        json!({"name": "Bob", "secret": "s-bob", "hidden": true, "org_id": init}),
    )
    .await;
    let cy = create(db, "person", json!({"name": "Cy", "hidden": false})).await;
    let t_rust = create(db, "tag", json!({"label": "rust"})).await;
    let t_go = create(db, "tag", json!({"label": "go"})).await;
    create(
        db,
        "article",
        json!({"title": "a1", "author_id": ada, "tags": [t_rust, t_go], "reviewer_id": cy}),
    )
    .await;
    create(
        db,
        "article",
        json!({"title": "a2", "author_id": bob, "tags": [t_go]}),
    )
    .await;
    create(db, "article", json!({"title": "a3"})).await;
    Data { t_rust, t_go }
}

fn titles(out: &contentera_query::Output) -> Vec<String> {
    col(out, "title")
}

#[tokio::test]
async fn paths_through_every_kind_of_relation() {
    let db = TestDb::create().await;
    blog(&db).await;
    let d = data(&db).await;

    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        // many-to-one, nested object and dotted forms
        (
            "article",
            json!({"author.name": {"_eq": "Ada"}}),
            vec!["a1"],
        ),
        (
            "article",
            json!({"author": {"name": {"_eq": "Ada"}}}),
            vec!["a1"],
        ),
        // two hops
        ("article", json!({"author.org.name": "init"}), vec!["a2"]),
        // many-to-many: any linked tag matches
        ("article", json!({"tags.label": "go"}), vec!["a1", "a2"]),
        (
            "article",
            json!({"tags.label": {"_in": ["rust"]}}),
            vec!["a1"],
        ),
        // `_not` of a path: no linked item matches (a3 has none at all)
        (
            "article",
            json!({"_not": {"tags.label": "rust"}}),
            vec!["a2", "a3"],
        ),
        // the list itself
        (
            "article",
            json!({"tags": {"_contains": d.t_rust}}),
            vec!["a1"],
        ),
        (
            "article",
            json!({"tags": {"_contains": d.t_go}}),
            vec!["a1", "a2"],
        ),
        ("article", json!({"tags": {"_empty": true}}), vec!["a3"]),
        (
            "article",
            json!({"tags": {"_empty": false}}),
            vec!["a1", "a2"],
        ),
        // the inverse of a many-to-one (one-to-many) and of a many-to-many
        ("person", json!({"articles.title": "a2"}), vec!["Bob"]),
        ("tag", json!({"articles.title": "a2"}), vec!["go"]),
        (
            "tag",
            json!({"articles.author.name": "Ada"}),
            vec!["rust", "go"],
        ),
        (
            "org",
            json!({"members.articles.tags.label": "rust"}),
            vec!["acme"],
        ),
        // an inverse without a declared name: `<source>_by_<key>`
        (
            "person",
            json!({"article_by_reviewer_id.title": "a1"}),
            vec!["Cy"],
        ),
        // a logical group inside a relation object
        (
            "article",
            json!({"author": {"_or": [{"name": "Bob"}, {"org": {"name": "acme"}}]}}),
            vec!["a1", "a2"],
        ),
        // combined with plain conditions and `_or`
        (
            "article",
            json!({"_or": [{"author.name": "Bob"}, {"title": "a3"}]}),
            vec!["a2", "a3"],
        ),
    ];
    for (collection, filter, want) in cases {
        let out = db
            .run(read(collection, filter.clone()))
            .await
            .unwrap_or_else(|e| panic!("{collection} {filter}: {e}"));
        let got = match collection {
            "article" => titles(&out),
            "tag" => col(&out, "label"),
            _ => col(&out, "name"),
        };
        assert_eq!(got, want, "{collection} {filter}");
    }

    // errors
    for (filter, code) in [
        (json!({"author.nope": "x"}), "unknown_field"),
        (json!({"nope.name": "x"}), "unknown_field"),
        (json!({"tags": {"_eq": d.t_go}}), "invalid_operator"),
        (
            json!({"tags": {"_contains": "not-a-uuid"}}),
            "invalid_value",
        ),
        (json!({"author.name": {"_gt": true}}), "invalid_value"),
        // four relations: over the path limit
        (
            json!({"author.articles.author.articles.title": "a1"}),
            "invalid_filter",
        ),
    ] {
        let e = db.run(read("article", filter.clone())).await.unwrap_err();
        assert_eq!(e.code(), code, "{filter}: {e}");
    }
    db.cleanup().await;
}

#[tokio::test]
async fn paths_also_select_writes_and_counts() {
    let db = TestDb::create().await;
    blog(&db).await;
    data(&db).await;
    let out = db
        .ok(json!({"op": "update", "collection": "article",
                   "target": {"filter": {"tags.label": "go"}}, "patch": {"title": "go!"}}))
        .await;
    assert_eq!(out.rows.len(), 2);
    let out = db
        .ok(
            json!({"op": "read", "collection": "article", "total_count": true, "limit": 1,
                   "filter": {"title": "go!", "author.name": "Bob"}}),
        )
        .await;
    assert_eq!(out.total_count, Some(1));
    db.cleanup().await;
}

fn related(entries: &[(&str, Value)]) -> Scope {
    let mut m = BTreeMap::new();
    for (c, s) in entries {
        m.insert(c.to_string(), scope(s.clone()));
    }
    Scope {
        related: Some(m),
        ..Scope::default()
    }
}

#[tokio::test]
async fn the_callers_scope_applies_inside_every_path() {
    let db = TestDb::create().await;
    blog(&db).await;
    data(&db).await;
    let vars = VarContext::anonymous;

    // The caller may read people that are not hidden, without `secret`.
    let person = json!({"filter": {"hidden": false}, "readable_fields": ["name", "org_id"]});
    let s = related(&[
        ("person", person.clone()),
        ("org", json!({})),
        ("tag", json!({})),
    ]);

    // a hidden row never matches: Bob's article is not found through him
    let out = db
        .run_as(
            read("article", json!({"author.name": "Bob"})),
            s.clone(),
            vars(),
        )
        .await
        .unwrap();
    assert!(titles(&out).is_empty(), "a hidden author cannot be matched");
    let out = db
        .run_as(
            read("article", json!({"_not": {"author.name": "Bob"}})),
            s.clone(),
            vars(),
        )
        .await
        .unwrap();
    assert_eq!(titles(&out), ["a1", "a2", "a3"]);
    // through two hops as well
    let out = db
        .run_as(
            read("article", json!({"author.org.name": "init"})),
            s.clone(),
            vars(),
        )
        .await
        .unwrap();
    assert!(titles(&out).is_empty());
    let out = db
        .run_as(
            read("org", json!({"members.name": "Bob"})),
            s.clone(),
            vars(),
        )
        .await
        .unwrap();
    assert!(col(&out, "name").is_empty());

    // a field the caller may not read cannot be filtered on through a path
    for f in [
        json!({"author.secret": "s-ada"}),
        json!({"author": {"secret": {"_null": false}}}),
        json!({"author.hidden": false}),
    ] {
        let e = db
            .run_as(read("article", f.clone()), s.clone(), vars())
            .await
            .unwrap_err();
        assert_eq!(e.code(), "field_not_allowed", "{f}: {e}");
    }
    // a related collection the caller may not read at all
    let no_tags = related(&[("person", person.clone())]);
    let e = db
        .run_as(
            read("article", json!({"tags.label": "go"})),
            no_tags.clone(),
            vars(),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code(), "field_not_allowed", "{e}");
    // ... but the id list itself is the caller's own data
    let mut own = no_tags.clone();
    own.readable_fields = Some(vec!["title".into(), "tags".into()]);
    let out = db
        .run_as(
            read("article", json!({"tags": {"_empty": false}})),
            own,
            vars(),
        )
        .await
        .unwrap();
    assert_eq!(titles(&out), ["a1", "a2"]);

    // the link must be readable: without `author_id` there is no `author.*`
    let mut no_key = s.clone();
    no_key.readable_fields = Some(vec!["title".into()]);
    let e = db
        .run_as(
            read("article", json!({"author.name": "Ada"})),
            no_key,
            vars(),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code(), "field_not_allowed", "{e}");
    // an inverse needs the key on the other side
    let s2 = related(&[
        ("article", json!({"readable_fields": ["title"]})),
        ("person", json!({})),
    ]);
    let e = db
        .run_as(read("person", json!({"articles.title": "a1"})), s2, vars())
        .await
        .unwrap_err();
    assert_eq!(e.code(), "field_not_allowed", "{e}");

    // the operation's own (trusted) scope filter may use paths, unrestricted
    let mut trusted = s.clone();
    trusted.filter =
        Some(contentera_query::Filter::from_json(&json!({"author.secret": "s-bob"})).unwrap());
    let out = db
        .run_as(read("article", json!({})), trusted, vars())
        .await
        .unwrap();
    assert_eq!(titles(&out), ["a2"]);
    db.cleanup().await;
}
