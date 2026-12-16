//! Typed relations (ADR-019) through the schema API and change sets, against
//! a real PostgreSQL.

mod common;

use axum::http::StatusCode;
use common::{Env, table_exists};
use serde_json::{Value, json};

fn op_kinds(body: &Value) -> Vec<String> {
    body["operations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["kind"].as_str().unwrap().to_string())
        .collect()
}

fn relation<'a>(schema: &'a Value, collection: &str, name: &str) -> Option<&'a Value> {
    schema["collections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == collection)?
        .get("relations")?
        .as_array()?
        .iter()
        .find(|r| r["name"] == name)
}

fn field<'a>(schema: &'a Value, collection: &str, name: &str) -> Option<&'a Value> {
    schema["collections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == collection)?["fields"]
        .as_array()?
        .iter()
        .find(|f| f["name"] == name)
}

#[tokio::test(flavor = "multi_thread")]
async fn relations_through_the_schema_api() {
    let env = Env::new().await;
    let pool = env.node.service.pool().clone();
    let c = &env.admin;
    env.collection("person", json!([{"name": "name", "type": "string"}]))
        .await;
    env.collection("tag", json!([{"name": "label", "type": "string"}]))
        .await;

    // A collection declared with its relations; a junction name sent by the
    // client is ignored.
    let (s, b) = c
        .post(
            "/schema/collections",
            json!({
                "name": "article",
                "fields": [{"name": "title", "type": "string", "nullable": false}],
                "relations": [
                    {"name": "author", "kind": "many_to_one", "target": "person",
                     "on_delete": "set_null", "inverse": "articles"},
                    {"name": "tags", "kind": "many_to_many", "target": "tag",
                     "junction": "j_elsewhere"},
                    {"name": "parent", "kind": "many_to_one", "target": "article",
                     "on_delete": "cascade", "inverse": "children"}
                ]
            }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert_eq!(b["class"], "instant");
    assert!(op_kinds(&b).contains(&"create_junction_table".to_string()));
    assert!(table_exists(&pool, "j_article__tags").await);
    assert!(!table_exists(&pool, "j_elsewhere").await);

    let (_, schema) = c.get("/schema").await;
    let author = relation(&schema, "article", "author").unwrap();
    assert!(author["id"].is_string());
    assert_eq!(author["kind"], "many_to_one");
    assert_eq!(author["on_delete"], "set_null");
    assert_eq!(author["required"], false);
    assert_eq!(author["inverse"], "articles");
    assert!(author.get("junction").is_none());
    let tags = relation(&schema, "article", "tags").unwrap();
    assert_eq!(tags["on_delete"], "cascade");
    assert_eq!(tags["junction"], "j_article__tags");
    let fk = field(&schema, "article", "author_id").unwrap();
    assert_eq!(fk["type"], "uuid");
    assert_eq!(fk["nullable"], true);
    assert!(field(&schema, "article", "parent_id").is_some());
    // no `relations` key where there are none
    let person = schema["collections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "person")
        .unwrap();
    assert!(person.get("relations").is_none());

    // Refusals.
    let url = "/schema/collections/article/relations";
    for (body, status, code) in [
        (
            json!({"name": "x", "kind": "one_to_many", "target": "person"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
        ),
        (
            json!({"name": "x", "kind": "many_to_one", "target": "person", "bogus": 1}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
        ),
        (
            json!({"name": "x", "kind": "many_to_one", "target": "nowhere"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
        ),
        (
            json!({"name": "title", "kind": "many_to_one", "target": "person"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
        ),
        (
            json!({"name": "x", "kind": "many_to_one", "target": "person",
                   "required": true, "on_delete": "set_null"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
        ),
        (
            json!({"name": "x", "kind": "many_to_many", "target": "person", "on_delete": "set_null"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
        ),
        (
            json!({"name": "x", "kind": "many_to_one", "target": "person", "inverse": "name"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
        ),
        (
            json!({"name": "author", "kind": "many_to_one", "target": "person"}),
            StatusCode::CONFLICT,
            "conflict",
        ),
    ] {
        let (s, b) = c.post(url, body.clone()).await;
        assert_eq!(
            (s, b["error"]["code"].as_str()),
            (status, Some(code)),
            "{body}: {b}"
        );
    }
    let (s, _) = c
        .post(
            "/schema/collections/nowhere/relations",
            json!({"name": "x", "kind": "many_to_one", "target": "person"}),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // A required many-to-one is a rewrite: confirmation first.
    let reviewer =
        json!({"name": "reviewer", "kind": "many_to_one", "target": "person", "required": true});
    let (s, b) = c.post(url, reviewer.clone()).await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert_eq!(b["error"]["code"], "confirmation_required");
    assert_eq!(b["class"], "rewrite");
    let (s, b) = c.post(&format!("{url}?confirm=true"), reviewer).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let (_, schema) = c.get("/schema").await;
    assert_eq!(
        field(&schema, "article", "reviewer_id").unwrap()["nullable"],
        false
    );

    // PATCH: the delete rule, metadata, refusals.
    let (s, b) = c
        .patch(&format!("{url}/author"), json!({"on_delete": "cascade"}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(op_kinds(&b), ["alter_foreign_key"]);
    let (s, b) = c
        .patch(
            &format!("{url}/author"),
            json!({"inverse": null, "description": "Who wrote it"}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(op_kinds(&b), ["set_relation_meta"]);
    let (_, schema) = c.get("/schema").await;
    let author = relation(&schema, "article", "author").unwrap();
    assert_eq!(author["on_delete"], "cascade");
    assert!(author.get("inverse").is_none());
    assert_eq!(author["description"], "Who wrote it");
    for (path, body, status) in [
        ("author", json!({}), StatusCode::UNPROCESSABLE_ENTITY),
        (
            "author",
            json!({"kind": "many_to_many"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "author",
            json!({"target": "tag"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "nobody",
            json!({"on_delete": "cascade"}),
            StatusCode::NOT_FOUND,
        ),
    ] {
        let (s, b) = c.patch(&format!("{url}/{path}"), body.clone()).await;
        assert_eq!(s, status, "{path} {body}: {b}");
    }

    // The key field is managed by its relation; its annotations are not.
    let (s, b) = c
        .patch(
            "/schema/collections/article/fields/author_id",
            json!({"type": "string"}),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");
    let (s, _) = c
        .delete("/schema/collections/article/fields/author_id?confirm=true")
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, b) = c
        .patch(
            "/schema/collections/article/fields/author_id",
            json!({"agent_hint": "the writer"}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");

    // Names on the target: an inverse owns its name there.
    let (s, b) = c
        .post(
            "/schema/collections/article/fields",
            json!({"name": "children", "type": "string"}),
        )
        .await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("conflict")),
        "{b}"
    );

    // A collection that others point to cannot be dropped.
    let (s, b) = c.delete("/schema/collections/person?confirm=true").await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert!(
        b["error"]["message"]
            .as_str()
            .unwrap()
            .contains("article.author"),
        "{b}"
    );

    // Dropping a many-to-many loses links: destructive.
    let (s, b) = c.delete(&format!("{url}/tags")).await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert_eq!(b["class"], "destructive");
    assert!(table_exists(&pool, "j_article__tags").await);
    let (s, b) = c
        .delete(&format!("{url}/tags?dry_run=true&confirm=true"))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["applied"], false);
    assert!(table_exists(&pool, "j_article__tags").await);
    let (s, b) = c.delete(&format!("{url}/tags?confirm=true")).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(op_kinds(&b), ["drop_junction_table"]);
    assert!(!table_exists(&pool, "j_article__tags").await);

    // Dropping a many-to-one keeps its column as an ordinary field.
    let (s, b) = c.delete(&format!("{url}/author")).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["class"], "instant");
    let (_, schema) = c.get("/schema").await;
    assert!(relation(&schema, "article", "author").is_none());
    assert_eq!(
        field(&schema, "article", "author_id").unwrap()["type"],
        "uuid"
    );
    let (s, _) = c.delete(&format!("{url}/author")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, b) = c
        .delete("/schema/collections/article/fields/author_id?confirm=true")
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");

    // Only the reviewer still points at person.
    let (s, _) = c.delete(&format!("{url}/reviewer")).await;
    assert_eq!(s, StatusCode::OK);
    let (s, b) = c.delete("/schema/collections/person?confirm=true").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    // A collection with a relation to itself can be dropped.
    let (s, b) = c.delete("/schema/collections/article?confirm=true").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn relation_actions_in_change_sets_and_their_undo() {
    let env = Env::new().await;
    let pool = env.node.service.pool().clone();
    env.collection("person", json!([{"name": "name", "type": "string"}]))
        .await;
    env.collection("article", json!([{"name": "title", "type": "string"}]))
        .await;

    let (s, b) = env
        .admin
        .post(
            "/change-sets",
            json!({"title": "t", "reason": "test", "ops": [
                {"kind": "schema", "action": "add_relation", "collection": "article",
                 "relation": {"name": "author", "kind": "many_to_one", "target": "person"}},
                {"kind": "schema", "action": "update_relation", "collection": "article",
                 "relation": "author", "patch": {"on_delete": "cascade"}},
                {"kind": "schema", "action": "create_collection", "name": "note",
                 "fields": [{"name": "body", "type": "text"}],
                 "relations": [{"name": "about", "kind": "many_to_many", "target": "article"}]},
            ]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let id = b["data"]["change_set"]["id"].as_str().unwrap().to_string();
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{id}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let snap = env.node.service.snapshot();
    let article = snap.collection("article").unwrap();
    assert_eq!(
        article.relation("author").unwrap().delete_rule(),
        contentera_schema::OnDelete::Cascade
    );
    assert!(article.field("author_id").is_some());
    assert!(table_exists(&pool, "j_note__about").await);

    // Undo: the note collection goes, the rule comes back, the relation and
    // the key field it created go.
    let (s, u) = env
        .admin
        .post(&format!("/change-sets/{id}/undo"), json!({}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{u}");
    let snap = env.node.service.snapshot();
    let article = snap.collection("article").unwrap();
    assert!(article.relations.is_empty());
    assert!(article.field("author_id").is_none());
    assert!(snap.collection("note").is_none());
    assert!(!table_exists(&pool, "j_note__about").await);

    // Dropping a many-to-one through a change set and undoing it adopts the
    // column again.
    let add = json!([{"kind": "schema", "action": "add_relation", "collection": "article",
                     "relation": {"name": "author", "kind": "many_to_one", "target": "person"}}]);
    let (_, b) = env
        .admin
        .post(
            "/change-sets",
            json!({"title": "t", "reason": "r", "ops": add}),
        )
        .await;
    let id = b["data"]["change_set"]["id"].as_str().unwrap().to_string();
    assert_eq!(
        env.admin
            .post(&format!("/change-sets/{id}/approve"), json!({}))
            .await
            .0,
        StatusCode::OK
    );
    let drop = json!([{"kind": "schema", "action": "drop_relation", "collection": "article",
                      "relation": "author"}]);
    let (_, b) = env
        .admin
        .post(
            "/change-sets",
            json!({"title": "t", "reason": "r", "ops": drop}),
        )
        .await;
    let id = b["data"]["change_set"]["id"].as_str().unwrap().to_string();
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{id}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(
        env.node
            .service
            .snapshot()
            .collection("article")
            .unwrap()
            .relations
            .is_empty()
    );
    let (s, u) = env
        .admin
        .post(&format!("/change-sets/{id}/undo"), json!({}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{u}");
    let snap = env.node.service.snapshot();
    assert!(
        snap.collection("article")
            .unwrap()
            .relation("author")
            .is_some()
    );
    env.cleanup().await;
}
