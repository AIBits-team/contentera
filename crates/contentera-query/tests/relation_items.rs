//! Typed relations (ADR-019) on items, against a real PostgreSQL: relation
//! values in reads and writes, and foreign key violations reported as the
//! relation they belong to.

mod common;

use common::*;
use contentera_query::QueryError;
use contentera_schema::{
    ApplyOptions, Change, CollectionDef, FieldDef, FieldType, OnDelete, RelationDef,
};
use serde_json::{Value, json};
use uuid::Uuid;

/// person <- article.author (set_null), article -> tag (many-to-many,
/// restrict), article.parent -> article (cascade), person <- badge.owner
/// (restrict, required).
async fn blog(db: &TestDb) {
    db.collection("person", vec![FieldDef::new("name", FieldType::String)])
        .await;
    db.collection("tag", vec![FieldDef::new("label", FieldType::String)])
        .await;
    let article = CollectionDef::new("article", vec![FieldDef::new("title", FieldType::String)])
        .with_relation(RelationDef::many_to_one("author", "person").on_delete(OnDelete::SetNull))
        .with_relation(RelationDef::many_to_many("tags", "tag").on_delete(OnDelete::Restrict))
        .with_relation(RelationDef::many_to_one("parent", "article").on_delete(OnDelete::Cascade));
    let badge = CollectionDef::new("badge", vec![])
        .with_relation(RelationDef::many_to_one("owner", "person").required());
    for c in [article, badge] {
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

async fn create(db: &TestDb, collection: &str, item: Value) -> Value {
    let out = db
        .ok(json!({"op": "create", "collection": collection, "items": [item]}))
        .await;
    Value::Object(out.rows[0].clone())
}

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn relation_values_are_read_and_written_as_plain_data() {
    let db = TestDb::create().await;
    blog(&db).await;
    let ada = id(&create(&db, "person", json!({"name": "Ada"})).await);
    let t: Vec<String> = db
        .ok(json!({"op": "create", "collection": "tag", "items": [
            {"label": "a"}, {"label": "b"}, {"label": "c"}]}))
        .await
        .rows
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();

    // create: the key and the ordered id list come back as written
    let a = create(
        &db,
        "article",
        json!({"title": "x", "author_id": ada, "tags": [t[2], t[0]]}),
    )
    .await;
    assert_eq!(a["author_id"], ada.as_str());
    assert_eq!(a["parent_id"], Value::Null);
    assert_eq!(a["tags"], json!([t[2], t[0]]));
    let aid = id(&a);
    // no tags: an empty list, also on a create without relation values
    let b = create(&db, "article", json!({"title": "y", "parent_id": aid})).await;
    assert_eq!(b["tags"], json!([]));

    // reads: the default field set and a selection
    let out = db
        .ok(json!({"op": "read", "collection": "article", "filter": {"id": {"_eq": aid}}}))
        .await;
    assert_eq!(out.rows[0]["tags"], json!([t[2], t[0]]));
    let out = db
        .ok(
            json!({"op": "read", "collection": "article", "fields": ["tags"],
                   "filter": {"author_id": {"_eq": ada}}}),
        )
        .await;
    assert_eq!(out.rows.len(), 1);
    assert_eq!(
        Value::Object(out.rows[0].clone()),
        json!({"tags": [t[2], t[0]]})
    );

    // update replaces the list and its order; [] clears it
    let out = db
        .ok(
            json!({"op": "update", "collection": "article", "target": {"id": aid},
                   "patch": {"tags": [t[1], t[2]]}}),
        )
        .await;
    assert_eq!(out.rows[0]["tags"], json!([t[1], t[2]]));
    let out = db
        .ok(json!({"op": "read", "collection": "article", "filter": {"id": {"_eq": aid}}}))
        .await;
    assert_eq!(out.rows[0]["tags"], json!([t[1], t[2]]));
    let out = db
        .ok(
            json!({"op": "update", "collection": "article", "target": {"id": aid},
                   "patch": {"tags": [], "author_id": null}}),
        )
        .await;
    assert_eq!(out.rows[0]["tags"], json!([]));
    assert_eq!(out.rows[0]["author_id"], Value::Null);

    // a multi-item create with links on every item
    let out = db
        .ok(json!({"op": "create", "collection": "article", "items": [
            {"title": "m1", "tags": [t[0]]}, {"title": "m2", "tags": [t[1], t[0]]}, {"title": "m3"}]}))
        .await;
    let lists: Vec<&Value> = out.rows.iter().map(|r| &r["tags"]).collect();
    assert_eq!(lists, [&json!([t[0]]), &json!([t[1], t[0]]), &json!([])]);
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM j_article__tags")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(total, 3);

    // a many-to-many value is filtered with `_contains` / `_empty` (B2, see
    // relation_filters.rs); `_eq` is no list operator; a list has no sort order
    let e = db
        .run(json!({"op": "read", "collection": "article", "filter": {"tags": {"_eq": t[0]}}}))
        .await
        .unwrap_err();
    assert_eq!(e.code(), "invalid_operator", "{e}");
    let e = db
        .run(json!({"op": "read", "collection": "article", "sort": [{"field": "tags"}]}))
        .await
        .unwrap_err();
    assert_eq!(e.code(), "not_supported", "{e}");
    db.cleanup().await;
}

#[tokio::test]
async fn bad_relation_values_are_refused() {
    let db = TestDb::create().await;
    blog(&db).await;
    let tag = id(&create(&db, "tag", json!({"label": "a"})).await);
    let ghost = Uuid::new_v4().to_string();

    for (item, field) in [
        (json!({"tags": "nope"}), "tags"),
        (json!({"tags": null}), "tags"),
        (json!({"tags": [1]}), "tags"),
        (json!({"tags": ["not-a-uuid"]}), "tags"),
        (json!({"tags": [tag, tag]}), "tags"),
        (json!({"author_id": "not-a-uuid"}), "author_id"),
    ] {
        let e = db
            .run(json!({"op": "create", "collection": "article", "items": [item]}))
            .await
            .unwrap_err();
        match e {
            QueryError::InvalidValue { field: f, .. } => assert_eq!(f, field),
            other => panic!("{item}: {other:?}"),
        }
    }
    let many: Vec<String> = (0..1001).map(|_| Uuid::new_v4().to_string()).collect();
    let e = db
        .run(json!({"op": "create", "collection": "article", "items": [{"tags": many}]}))
        .await
        .unwrap_err();
    assert_eq!(e.code(), "invalid_value");

    // ids that name no item
    for (item, field, relation, target) in [
        (json!({"author_id": ghost}), "author_id", "author", "person"),
        (json!({"tags": [tag, ghost]}), "tags", "tags", "tag"),
    ] {
        let e = db
            .run(json!({"op": "create", "collection": "article", "items": [item]}))
            .await
            .unwrap_err();
        assert_eq!(e.code(), "invalid_reference");
        match e {
            QueryError::InvalidReference {
                field: f,
                relation: r,
                target: t,
            } => assert_eq!(
                (f.as_str(), r.as_str(), t.as_str()),
                (field, relation, target)
            ),
            other => panic!("{other:?}"),
        }
    }
    // atomic: a bad reference in one item writes nothing
    let e = db
        .run(json!({"op": "create", "collection": "article", "items": [
            {"title": "ok", "tags": [tag]}, {"title": "bad", "tags": [ghost]}]}))
        .await
        .unwrap_err();
    assert_eq!(e.code(), "invalid_reference");
    assert_eq!(db.count_rows("article").await, 0);

    // update with a bad reference
    let a = id(&create(&db, "article", json!({"title": "a"})).await);
    let e = db
        .run(
            json!({"op": "update", "collection": "article", "target": {"id": a},
                    "patch": {"parent_id": ghost}}),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code(), "invalid_reference");

    // required key: absent is missing_field, null is invalid_value
    let e = db
        .run(json!({"op": "create", "collection": "badge", "items": [{}]}))
        .await
        .unwrap_err();
    assert_eq!(e.code(), "missing_field");
    let e = db
        .run(json!({"op": "create", "collection": "badge", "items": [{"owner_id": null}]}))
        .await
        .unwrap_err();
    assert_eq!(e.code(), "invalid_value");

    // the caller's writable fields apply to relation values
    let e = db
        .run_as(
            json!({"op": "create", "collection": "article", "items": [{"title": "x", "tags": [tag]}]}),
            scope(json!({"writable_fields": ["title"]})),
            contentera_query::VarContext::anonymous(),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code(), "field_not_allowed");
    db.cleanup().await;
}

#[tokio::test]
async fn deletes_follow_the_relation_rules() {
    let db = TestDb::create().await;
    blog(&db).await;
    let ada = id(&create(&db, "person", json!({"name": "Ada"})).await);
    let bob = id(&create(&db, "person", json!({"name": "Bob"})).await);
    let tag = id(&create(&db, "tag", json!({"label": "a"})).await);
    let root = id(&create(&db, "article", json!({"title": "root", "author_id": ada})).await);
    let child = id(&create(&db, "article", json!({"title": "child", "parent_id": root})).await);
    create(&db, "badge", json!({"owner_id": bob})).await;

    // restrict (many-to-one): refused, nothing deleted, even in a bulk delete
    let e = db
        .run(json!({"op": "delete", "collection": "person", "target": {"ids": [ada, bob]}}))
        .await
        .unwrap_err();
    match &e {
        QueryError::RelationRestricted {
            relation,
            constraint,
        } => {
            assert_eq!(relation, "badge.owner");
            assert_eq!(constraint, "c_badge_owner_id_fkey");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(db.count_rows("person").await, 2);

    // set_null: the key is cleared
    db.ok(json!({"op": "delete", "collection": "person", "target": {"id": ada}}))
        .await;
    let out = db
        .ok(json!({"op": "read", "collection": "article", "filter": {"id": {"_eq": root}}}))
        .await;
    assert_eq!(out.rows[0]["author_id"], Value::Null);

    // restrict (many-to-many): a linked tag cannot be deleted
    db.ok(
        json!({"op": "update", "collection": "article", "target": {"id": child},
                 "patch": {"tags": [tag]}}),
    )
    .await;
    let e = db
        .run(json!({"op": "delete", "collection": "tag", "target": {"id": tag}}))
        .await
        .unwrap_err();
    match &e {
        QueryError::RelationRestricted { relation, .. } => assert_eq!(relation, "article.tags"),
        other => panic!("{other:?}"),
    }

    // cascade: deleting the root deletes the child and its links, which
    // frees the tag
    let out = db
        .ok(json!({"op": "delete", "collection": "article", "target": {"id": root}}))
        .await;
    assert_eq!(out.rows.len(), 1);
    assert_eq!(db.count_rows("article").await, 0);
    db.ok(json!({"op": "delete", "collection": "tag", "target": {"id": tag}}))
        .await;
    db.cleanup().await;
}
