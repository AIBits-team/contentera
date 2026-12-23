//! Typed relations (ADR-019) at the schema level, against a real PostgreSQL:
//! the registry round trip, the generated constraints and tables, and the
//! refusals that need the rest of the schema.

mod common;

use common::*;
use contentera_core::Error;
use contentera_schema::{
    ApplyOptions, Change, CollectionDef, FieldDef, FieldType, OnDelete, OpClass, RelationDef,
    RelationPatch,
};
use sqlx::AssertSqlSafe;
use uuid::Uuid;

const CONFIRM: ApplyOptions = ApplyOptions {
    dry_run: false,
    confirm: true,
};

async fn apply(db: &TestDb, change: Change) -> contentera_schema::ChangeReport {
    db.service
        .apply(change, CONFIRM)
        .await
        .unwrap_or_else(|e| panic!("{e}"))
}

async fn apply_err(db: &TestDb, change: Change) -> Error {
    db.service.apply(change, CONFIRM).await.unwrap_err()
}

async fn exec(db: &TestDb, sql: &str) -> Result<u64, sqlx::Error> {
    sqlx::query(AssertSqlSafe(sql.to_string()))
        .execute(&db.pool)
        .await
        .map(|r| r.rows_affected())
}

async fn constraint_names(db: &TestDb, table: &str) -> Vec<String> {
    let mut v: Vec<String> = sqlx::query_scalar(
        "SELECT conname::text FROM pg_constraint WHERE conrelid = $1::regclass AND contype = 'f'",
    )
    .bind(table)
    .fetch_all(&db.pool)
    .await
    .unwrap();
    v.sort();
    v
}

/// person <- article.author (many-to-one), article <-> tag (many-to-many).
async fn blog(db: &TestDb) {
    db.collection("person", vec![FieldDef::new("name", FieldType::String)])
        .await;
    db.collection("tag", vec![FieldDef::new("label", FieldType::String)])
        .await;
    let article = CollectionDef::new("article", vec![FieldDef::new("title", FieldType::String)])
        .with_relation(
            RelationDef::many_to_one("author", "person")
                .on_delete(OnDelete::SetNull)
                .with_inverse("articles"),
        )
        .with_relation(RelationDef::many_to_many("tags", "tag").with_inverse("articles"));
    let report = apply(db, Change::CreateCollection(article)).await;
    assert_eq!(report.class, OpClass::Instant);
}

#[tokio::test]
async fn relations_create_constraints_and_survive_a_reload() {
    let db = TestDb::create().await;
    blog(&db).await;

    let snap = db.snapshot();
    let a = snap.collection("article").unwrap();
    assert_eq!(a.relations.len(), 2);
    assert_eq!(a.field("author_id").unwrap().field_type, FieldType::Uuid);
    assert!(a.field("author_id").unwrap().nullable);
    assert_eq!(a.relations[1].junction.as_deref(), Some("j_article__tags"));
    // the registry gives back exactly what was applied
    let reloaded = contentera_connect::SchemaService::start(db.pool.clone(), "again")
        .await
        .unwrap()
        .snapshot();
    assert_eq!(reloaded.collection("article"), Some(a));
    let json = serde_json::to_value(a).unwrap();
    assert_eq!(json["relations"][0]["on_delete"], "set_null");
    assert_eq!(json["relations"][0]["kind"], "many_to_one");
    assert_eq!(json["relations"][1]["junction"], "j_article__tags");
    // collections without relations do not show the key
    assert!(
        serde_json::to_value(snap.collection("tag").unwrap())
            .unwrap()
            .get("relations")
            .is_none()
    );

    assert_eq!(
        constraint_names(&db, "c_article").await,
        vec!["c_article_author_id_fkey"]
    );
    assert_eq!(
        constraint_names(&db, "j_article__tags").await,
        vec![
            "j_article__tags_source_id_fkey",
            "j_article__tags_target_id_fkey"
        ]
    );

    // the database enforces them
    let ghost = Uuid::new_v4();
    let err = exec(
        &db,
        &format!("INSERT INTO c_article (title, author_id) VALUES ('x', '{ghost}')"),
    )
    .await
    .unwrap_err();
    assert_eq!(
        err.as_database_error().unwrap().code().as_deref(),
        Some("23503")
    );
    db.cleanup().await;
}

#[tokio::test]
async fn delete_rules_behave_as_declared() {
    let db = TestDb::create().await;
    blog(&db).await;
    let (p, t, a) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    exec(
        &db,
        &format!("INSERT INTO c_person (id, name) VALUES ('{p}', 'p')"),
    )
    .await
    .unwrap();
    exec(
        &db,
        &format!("INSERT INTO c_tag (id, label) VALUES ('{t}', 't')"),
    )
    .await
    .unwrap();
    exec(
        &db,
        &format!("INSERT INTO c_article (id, title, author_id) VALUES ('{a}', 'a', '{p}')"),
    )
    .await
    .unwrap();
    exec(
        &db,
        &format!("INSERT INTO j_article__tags (source_id, target_id) VALUES ('{a}', '{t}')"),
    )
    .await
    .unwrap();

    // set_null on the author, cascade on the links
    exec(&db, &format!("DELETE FROM c_person WHERE id = '{p}'"))
        .await
        .unwrap();
    let author: Option<Uuid> = sqlx::query_scalar("SELECT author_id FROM c_article")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(author, None);
    exec(&db, &format!("DELETE FROM c_tag WHERE id = '{t}'"))
        .await
        .unwrap();
    assert_eq!(
        exec(&db, "DELETE FROM j_article__tags").await.unwrap(),
        0,
        "the link went with the tag"
    );

    // switch both to restrict: deleting a referenced item is refused
    for (rel, rule) in [("author", OnDelete::Restrict), ("tags", OnDelete::Restrict)] {
        let r = apply(
            &db,
            Change::UpdateRelation {
                collection: "article".into(),
                relation: rel.into(),
                patch: RelationPatch {
                    on_delete: Some(rule),
                    ..Default::default()
                },
            },
        )
        .await;
        assert_eq!(r.class, OpClass::Instant);
    }
    let t2 = Uuid::new_v4();
    exec(
        &db,
        &format!("INSERT INTO c_person (id, name) VALUES ('{p}', 'p')"),
    )
    .await
    .unwrap();
    exec(
        &db,
        &format!("INSERT INTO c_tag (id, label) VALUES ('{t2}', 't')"),
    )
    .await
    .unwrap();
    exec(&db, &format!("UPDATE c_article SET author_id = '{p}'"))
        .await
        .unwrap();
    exec(
        &db,
        &format!("INSERT INTO j_article__tags (source_id, target_id) VALUES ('{a}', '{t2}')"),
    )
    .await
    .unwrap();
    for sql in [
        format!("DELETE FROM c_person WHERE id = '{p}'"),
        format!("DELETE FROM c_tag WHERE id = '{t2}'"),
    ] {
        let e = exec(&db, &sql).await.unwrap_err();
        assert_eq!(
            e.as_database_error().unwrap().code().as_deref(),
            Some("23503"),
            "{sql}"
        );
    }
    // cascade on the source side of the junction, always
    exec(&db, &format!("DELETE FROM c_article WHERE id = '{a}'"))
        .await
        .unwrap();
    assert_eq!(exec(&db, "DELETE FROM j_article__tags").await.unwrap(), 0);
    db.cleanup().await;
}

#[tokio::test]
async fn the_schema_around_a_relation_is_checked() {
    let db = TestDb::create().await;
    blog(&db).await;

    // the target of a relation cannot be dropped
    let e = apply_err(
        &db,
        Change::DropCollection {
            collection: "person".into(),
        },
    )
    .await;
    assert!(
        matches!(e, Error::Conflict(ref m) if m.contains("article.author")),
        "{e}"
    );
    // nor can a relation point nowhere
    let e = apply_err(
        &db,
        Change::AddRelation {
            collection: "article".into(),
            relation: RelationDef::many_to_one("editor", "nobody"),
        },
    )
    .await;
    assert!(matches!(e, Error::Validation(_)), "{e}");
    // a field named like an inverse on the target is a conflict
    let e = apply_err(
        &db,
        Change::AddField {
            collection: "person".into(),
            field: FieldDef::new("articles", FieldType::Text),
        },
    )
    .await;
    assert!(matches!(e, Error::Conflict(_)), "{e}");
    // the foreign key field is managed by its relation
    let e = apply_err(
        &db,
        Change::DropField {
            collection: "article".into(),
            field: "author_id".into(),
        },
    )
    .await;
    assert!(matches!(e, Error::Validation(_)), "{e}");
    // ... but its annotations can change
    apply(
        &db,
        Change::UpdateField {
            collection: "article".into(),
            field: "author_id".into(),
            patch: contentera_schema::FieldPatch {
                description: Some(Some("who wrote it".into())),
                ..Default::default()
            },
        },
    )
    .await;
    // duplicate relation
    let e = apply_err(
        &db,
        Change::AddRelation {
            collection: "article".into(),
            relation: RelationDef::many_to_one("author", "person"),
        },
    )
    .await;
    assert!(matches!(e, Error::Conflict(_)), "{e}");
    // flex collections have no typed relations (validated before any flex hook)
    let e = apply_err(
        &db,
        Change::CreateCollection(
            CollectionDef::new_flex("note", vec![], Default::default())
                .with_relation(RelationDef::many_to_one("author", "person")),
        ),
    )
    .await;
    assert!(matches!(e, Error::Validation(_)), "{e}");

    // dropping the source drops its junction tables and frees the target
    let r = db
        .service
        .apply(
            Change::DropCollection {
                collection: "article".into(),
            },
            ApplyOptions::default(),
        )
        .await
        .unwrap();
    assert!(r.confirmation_required && r.class == OpClass::Destructive);
    apply(
        &db,
        Change::DropCollection {
            collection: "article".into(),
        },
    )
    .await;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM ochna_relations")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    assert!(exec(&db, "SELECT 1 FROM j_article__tags").await.is_err());
    apply(
        &db,
        Change::DropCollection {
            collection: "person".into(),
        },
    )
    .await;
    db.cleanup().await;
}

#[tokio::test]
async fn adopting_a_field_checks_existing_values_and_dropping_keeps_them() {
    let db = TestDb::create().await;
    db.collection("person", vec![]).await;
    db.collection(
        "article",
        vec![
            FieldDef::new("title", FieldType::String),
            FieldDef::new("author_id", FieldType::Uuid),
        ],
    )
    .await;
    let ghost = Uuid::new_v4();
    exec(
        &db,
        &format!("INSERT INTO c_article (title, author_id) VALUES ('x', '{ghost}')"),
    )
    .await
    .unwrap();
    let add = || Change::AddRelation {
        collection: "article".into(),
        relation: RelationDef::many_to_one("author", "person"),
    };
    // adoption is a rewrite: it needs confirm
    let r = db
        .service
        .apply(add(), ApplyOptions::default())
        .await
        .unwrap();
    assert!(r.confirmation_required && r.class == OpClass::Rewrite);
    // and fails on the dangling id, leaving everything as it was
    let e = apply_err(&db, add()).await;
    assert!(matches!(e, Error::MigrationFailed { .. }), "{e}");
    assert!(
        db.snapshot()
            .collection("article")
            .unwrap()
            .relations
            .is_empty()
    );

    exec(&db, "UPDATE c_article SET author_id = NULL")
        .await
        .unwrap();
    apply(&db, add()).await;
    let a = db.snapshot().collection("article").unwrap().clone();
    assert_eq!(a.fields.iter().filter(|f| f.name == "author_id").count(), 1);

    // a self relation; the collection can still be dropped later
    apply(
        &db,
        Change::AddRelation {
            collection: "person".into(),
            relation: RelationDef::many_to_one("mentor", "person").with_inverse("mentees"),
        },
    )
    .await;

    // dropping a many-to-one keeps the column and its values
    let p = Uuid::new_v4();
    exec(&db, &format!("INSERT INTO c_person (id) VALUES ('{p}')"))
        .await
        .unwrap();
    exec(&db, &format!("UPDATE c_article SET author_id = '{p}'"))
        .await
        .unwrap();
    let r = apply(
        &db,
        Change::DropRelation {
            collection: "article".into(),
            relation: "author".into(),
        },
    )
    .await;
    assert_eq!(r.class, OpClass::Instant);
    assert!(constraint_names(&db, "c_article").await.is_empty());
    let kept: Option<Uuid> = sqlx::query_scalar("SELECT author_id FROM c_article")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(kept, Some(p));
    // now an ordinary field: it can be dropped
    apply(
        &db,
        Change::DropField {
            collection: "article".into(),
            field: "author_id".into(),
        },
    )
    .await;
    // required: adding it to a populated table fails, on an empty one it works
    let req = || Change::AddRelation {
        collection: "article".into(),
        relation: RelationDef::many_to_one("owner", "person").required(),
    };
    assert!(matches!(
        apply_err(&db, req()).await,
        Error::MigrationFailed { .. }
    ));
    exec(&db, "DELETE FROM c_article").await.unwrap();
    apply(&db, req()).await;
    assert!(
        !db.snapshot()
            .collection("article")
            .unwrap()
            .field("owner_id")
            .unwrap()
            .nullable
    );
    // person is a target: refused until article is gone; its self relation
    // does not hold it back
    let drop = |c: &str| Change::DropCollection {
        collection: c.into(),
    };
    assert!(matches!(
        apply_err(&db, drop("person")).await,
        Error::Conflict(_)
    ));
    apply(&db, drop("article")).await;
    assert!(apply(&db, drop("person")).await.collection.is_none());
    db.cleanup().await;
}
