//! Change sets end to end against PostgreSQL: plan, decide, apply in one
//! transaction, conflicts, the author's scope, undo.

mod common;

use axum::http::StatusCode;
use common::{Client, Env, table_exists};
use contentera_changeset::{Author, AutonomyLevel, ChangeOp, Decision, Proposal, Status};
use serde_json::{Value, json};
use uuid::Uuid;

async fn propose(c: &Client, ops: Value) -> (StatusCode, Value) {
    c.post(
        "/change-sets",
        json!({"title": "t", "reason": "test", "ops": ops}),
    )
    .await
}

/// Propose and expect 201; return the body's `data`.
async fn propose_ok(c: &Client, ops: Value) -> Value {
    let (s, b) = propose(c, ops).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    b["data"].clone()
}

fn set_id(d: &Value) -> String {
    d["change_set"]["id"].as_str().unwrap().to_string()
}

async fn approve(c: &Client, id: &str) -> (StatusCode, Value) {
    c.post(&format!("/change-sets/{id}/approve"), json!({}))
        .await
}

async fn undo(c: &Client, id: &str) -> (StatusCode, Value) {
    c.post(&format!("/change-sets/{id}/undo"), json!({})).await
}

async fn item(env: &Env, collection: &str, id: &str) -> (StatusCode, Value) {
    env.admin.get(&format!("/items/{collection}/{id}")).await
}

#[tokio::test]
async fn propose_plans_classes_row_counts_and_changes_nothing() {
    let env = Env::new().await;
    env.article_collection().await;
    let a = env.article(json!({"title": "a", "body": "x"})).await;
    let b = env.article(json!({"title": "b"})).await;
    let version = common::counter(env.node.service.pool()).await;

    let d = propose_ok(
        &env.admin,
        json!([
            {"kind": "schema", "action": "add_field", "collection": "article",
             "field": {"name": "summary", "type": "text"}},
            {"kind": "schema", "action": "update_field", "collection": "article",
             "field": "views", "patch": {"type": "bigint"}},
            {"kind": "item_update", "collection": "article", "key": a, "data": {"summary": "s"}},
            {"kind": "item_create", "collection": "article", "data": {"title": "c", "summary": "new"}},
            {"kind": "item_delete", "collection": "article", "key": b},
        ]),
    )
    .await;
    let plan = &d["plan"];
    let ops = plan["ops"].as_array().unwrap();
    let classes: Vec<&str> = ops.iter().map(|o| o["class"].as_str().unwrap()).collect();
    assert_eq!(
        classes,
        ["instant", "rewrite", "instant", "instant", "destructive"]
    );
    let rows: Vec<u64> = ops
        .iter()
        .map(|o| o["affected_rows"].as_u64().unwrap())
        .collect();
    assert_eq!(rows, [2, 2, 1, 1, 1]);
    assert!(ops.iter().all(|o| o["permission"]["allowed"] == true));
    assert!(ops.iter().all(|o| o["error"].is_null()), "{plan}");
    assert!(ops.iter().all(|o| o["reversible"] == true));
    assert_eq!(ops[0]["steps"][0]["kind"], "add_column");
    assert!(
        ops[0]["steps"][0]["sql"][0]
            .as_str()
            .unwrap()
            .contains("ADD COLUMN")
    );
    assert_eq!(plan["risk"], "destructive");
    assert_eq!(plan["valid"], true);
    assert_eq!(plan["requires_human"], true);
    assert_eq!(plan["base_schema_version"], version);
    assert_eq!(d["decision"]["outcome"], "needs_approval");
    assert_eq!(d["applied"], false);
    assert_eq!(d["change_set"]["status"], "proposed");
    assert_eq!(d["change_set"]["risk"], "destructive");
    assert_eq!(d["change_set"]["author"]["kind"], "user");

    // The dry run left no trace.
    assert_eq!(common::counter(env.node.service.pool()).await, version);
    assert!(
        env.node
            .service
            .snapshot()
            .collection("article")
            .unwrap()
            .field("summary")
            .is_none()
    );
    assert_eq!(env.article_count().await, 2);
    assert_eq!(item(&env, "article", &b).await.0, StatusCode::OK);

    // A failing operation is reported, not raised, and the set is refused.
    let d = propose_ok(
        &env.admin,
        json!([
            {"kind": "item_create", "collection": "article", "data": {"title": "ok"}},
            {"kind": "item_create", "collection": "article", "data": {"body": "no title"}},
            {"kind": "schema", "action": "drop_field", "collection": "article", "field": "nope"},
        ]),
    )
    .await;
    let ops = d["plan"]["ops"].as_array().unwrap();
    assert!(ops[0]["error"].is_null());
    assert!(
        ops[1]["error"].as_str().unwrap().contains("title"),
        "{}",
        ops[1]
    );
    assert!(
        ops[2]["error"].as_str().unwrap().contains("nope"),
        "{}",
        ops[2]
    );
    assert_eq!(d["plan"]["valid"], false);
    assert_eq!(d["decision"]["outcome"], "refused");
    assert_eq!(d["change_set"]["status"], "rejected");
    assert_eq!(env.article_count().await, 2);
    // A refused set cannot be approved.
    let (s, b) = approve(&env.admin, &set_id(&d)).await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    env.cleanup().await;
}

#[tokio::test]
async fn apply_runs_schema_and_items_in_one_transaction() {
    let env = Env::new().await;
    let d = propose_ok(
        &env.admin,
        json!([
            {"kind": "schema", "action": "create_collection", "name": "note",
             "fields": [{"name": "text", "type": "string", "nullable": false}]},
            {"kind": "item_create", "collection": "note", "data": {"text": "one"}},
            {"kind": "item_create", "collection": "note", "data": {"text": "two"}},
            {"kind": "schema", "action": "add_field", "collection": "note",
             "field": {"name": "pinned", "type": "boolean", "default": false}},
            {"kind": "item_create", "collection": "note", "data": {"text": "three", "pinned": true}},
        ]),
    )
    .await;
    // Planned against collections that only exist inside the dry run.
    assert_eq!(d["plan"]["valid"], true, "{}", d["plan"]);
    assert_eq!(d["plan"]["risk"], "instant");
    assert_eq!(d["decision"]["outcome"], "needs_approval"); // a person's set
    assert!(!table_exists(env.node.service.pool(), "c_note").await);

    let id = set_id(&d);
    let (s, b) = approve(&env.admin, &id).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["status"], "applied");
    assert!(b["data"]["applied_at"].is_string());
    assert!(b["data"]["decided_by"].is_string());
    // Inverses are stored per operation.
    let ops = b["data"]["ops"].as_array().unwrap();
    assert_eq!(ops[0]["inverse"][0]["action"], "drop_collection");
    assert_eq!(ops[1]["inverse"][0]["kind"], "item_delete");
    assert_eq!(ops[3]["inverse"][0]["action"], "drop_field");

    // Live on this node right away.
    let (s, rows) = env.admin.get("/items/note?sort=created_at").await;
    assert_eq!(s, StatusCode::OK, "{rows}");
    let texts: Vec<&str> = rows["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts.len(), 3);
    assert!(texts.contains(&"three"));
    assert!(
        env.node
            .service
            .snapshot()
            .collection("note")
            .unwrap()
            .field("pinned")
            .is_some()
    );

    // Applying twice is refused.
    let (s, _) = approve(&env.admin, &id).await;
    assert_eq!(s, StatusCode::CONFLICT);
    env.cleanup().await;
}

#[tokio::test]
async fn a_failure_mid_apply_rolls_everything_back() {
    let env = Env::new().await;
    env.article_collection().await;
    let version = common::counter(env.node.service.pool()).await;
    let d = propose_ok(
        &env.admin,
        json!([
            {"kind": "schema", "action": "add_field", "collection": "article",
             "field": {"name": "note", "type": "text"}},
            {"kind": "item_create", "collection": "article", "data": {"title": "first", "note": "n"}},
            {"kind": "item_create", "collection": "article", "data": {"title": "x", "slug": "taken"}},
        ]),
    )
    .await;
    assert_eq!(d["plan"]["valid"], true);
    // Between plan and apply someone takes the unique slug (no schema change).
    env.article(json!({"title": "other", "slug": "taken"}))
        .await;

    let id = set_id(&d);
    let (s, b) = approve(&env.admin, &id).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");
    assert_eq!(b["error"]["code"], "apply_failed");
    assert_eq!(b["error"]["details"]["seq"], 2);

    // Nothing of the set survived: no column, no item, same schema version.
    assert_eq!(common::counter(env.node.service.pool()).await, version);
    let cols = common::columns(env.node.service.pool(), "c_article").await;
    assert!(!cols.contains_key("note"), "{cols:?}");
    assert_eq!(env.article_count().await, 1);
    let (_, set) = env.admin.get(&format!("/change-sets/{id}")).await;
    assert_eq!(set["data"]["status"], "failed");
    assert!(set["data"]["error"].as_str().unwrap().contains("operation"));
    env.cleanup().await;
}

#[tokio::test]
async fn a_moved_schema_replans_and_conflicts_only_if_the_plan_changed() {
    let env = Env::new().await;
    env.article_collection().await;
    let a = env.article(json!({"title": "a", "body": "old"})).await;

    // 1. Unrelated schema change: the plan is the same, apply goes ahead.
    let d = propose_ok(
        &env.admin,
        json!([{"kind": "item_update", "collection": "article", "key": a, "data": {"body": "new"}}]),
    )
    .await;
    let id = set_id(&d);
    let (s, _) = env
        .admin
        .post(
            "/schema/collections/article/fields",
            json!({"name": "extra", "type": "text"}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, b) = approve(&env.admin, &id).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(item(&env, "article", &a).await.1["data"]["body"], "new");

    // 2. The touched field is dropped: re-plan differs, conflict, back to proposed.
    let d = propose_ok(
        &env.admin,
        json!([{"kind": "item_update", "collection": "article", "key": a, "data": {"extra": "e"}}]),
    )
    .await;
    let id = set_id(&d);
    let (s, _) = env
        .admin
        .delete("/schema/collections/article/fields/extra?confirm=true")
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, b) = approve(&env.admin, &id).await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert_eq!(b["error"]["code"], "change_set_conflict");
    assert!(b["error"]["details"]["plan"]["ops"][0]["error"].is_string());
    let (_, set) = env.admin.get(&format!("/change-sets/{id}")).await;
    assert_eq!(set["data"]["status"], "proposed");
    assert_eq!(set["data"]["plan"]["valid"], false);
    assert_eq!(set["data"]["decision"]["outcome"], "refused");
    assert!(
        set["data"]["error"]
            .as_str()
            .unwrap()
            .contains("schema changed")
    );
    assert_eq!(
        set["data"]["base_schema_version"],
        common::counter(env.node.service.pool()).await
    );
    env.cleanup().await;
}

#[tokio::test]
async fn the_authors_scope_applies_not_the_approvers() {
    let env = Env::new().await;
    env.article_collection().await;
    let a = env.article(json!({"title": "a", "body": "b"})).await;
    let role = env.role("editor").await;
    env.permissions(
        &role,
        json!([
            {"collection": "article", "action": "read"},
            {"collection": "article", "action": "update", "fields": ["title"]},
        ]),
    )
    .await;
    let (_, editor) = env.user("editor", Some(&role)).await;

    // A field the author may not write: refused at plan time, whoever approves.
    let d = propose_ok(
        &editor,
        json!([{"kind": "item_update", "collection": "article", "key": a, "data": {"body": "hacked"}}]),
    )
    .await;
    let op = &d["plan"]["ops"][0];
    assert_eq!(op["permission"]["allowed"], false, "{op}");
    assert!(
        op["permission"]["reason"]
            .as_str()
            .unwrap()
            .contains("body")
    );
    assert_eq!(d["decision"]["outcome"], "refused");
    assert_eq!(d["change_set"]["status"], "rejected");
    let (s, _) = approve(&env.admin, &set_id(&d)).await;
    assert_eq!(s, StatusCode::CONFLICT);
    // Schema operations need an administrator author.
    let d = propose_ok(
        &editor,
        json!([{"kind": "schema", "action": "drop_collection", "collection": "article"}]),
    )
    .await;
    assert_eq!(d["plan"]["ops"][0]["permission"]["allowed"], false);
    assert!(table_exists(env.node.service.pool(), "c_article").await);

    // An allowed proposal; the permission is narrowed before approval: the
    // admin's approval does not lend the admin's rights.
    let d = propose_ok(
        &editor,
        json!([{"kind": "item_update", "collection": "article", "key": a, "data": {"title": "edited"}}]),
    )
    .await;
    assert_eq!(d["plan"]["permitted"], true);
    assert_eq!(d["decision"]["outcome"], "needs_approval");
    let id = set_id(&d);
    // The editor cannot approve their own set.
    let (s, _) = approve(&editor, &id).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    env.permissions(
        &role,
        json!([
            {"collection": "article", "action": "read"},
            {"collection": "article", "action": "update", "fields": ["body"]},
        ]),
    )
    .await;
    env.node
        .auth
        .policy()
        .reload(env.node.auth.db())
        .await
        .unwrap();
    let (s, b) = approve(&env.admin, &id).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");
    // Checked against the author's CURRENT permissions at apply time.
    assert_eq!(b["error"]["details"]["cause"], "forbidden");
    assert!(
        b["error"]["message"].as_str().unwrap().contains("'title'"),
        "{b}"
    );
    assert_eq!(item(&env, "article", &a).await.1["data"]["title"], "a");
    let (_, set) = env.admin.get(&format!("/change-sets/{id}")).await;
    assert_eq!(set["data"]["status"], "failed");

    // Row filters of the author apply too: an item outside the author's rows
    // is "not visible to the author".
    env.permissions(
        &role,
        json!([
            {"collection": "article", "action": "read"},
            {"collection": "article", "action": "delete", "filter": {"status": "draft"}},
        ]),
    )
    .await;
    env.node
        .auth
        .policy()
        .reload(env.node.auth.db())
        .await
        .unwrap();
    let d = propose_ok(
        &editor,
        json!([{"kind": "item_delete", "collection": "article", "key": a}]),
    )
    .await;
    assert!(
        d["plan"]["ops"][0]["error"]
            .as_str()
            .unwrap()
            .contains("not visible"),
        "{}",
        d["plan"]
    );
    env.cleanup().await;
}

#[tokio::test]
async fn undo_restores_items_and_schema_and_undo_of_undo_redoes() {
    let env = Env::new().await;
    let pool = env.node.service.pool().clone();

    // (a) collection + items -> undo -> gone.
    let d = propose_ok(
        &env.admin,
        json!([
            {"kind": "schema", "action": "create_collection", "name": "tag",
             "fields": [{"name": "label", "type": "string"}]},
            {"kind": "item_create", "collection": "tag", "data": {"label": "rust"}},
        ]),
    )
    .await;
    let created = set_id(&d);
    assert_eq!(approve(&env.admin, &created).await.0, StatusCode::OK);
    assert!(table_exists(&pool, "c_tag").await);
    let (s, u) = undo(&env.admin, &created).await;
    assert_eq!(s, StatusCode::CREATED, "{u}");
    assert_eq!(u["data"]["applied"], true);
    assert_eq!(u["data"]["change_set"]["status"], "applied");
    assert_eq!(u["data"]["change_set"]["undo_of"], created.as_str());
    // inverses in reverse order: delete the item, then drop the collection
    let kinds: Vec<&str> = u["data"]["change_set"]["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["item_delete", "schema"]);
    assert!(u["data"]["plan"]["requires_human"] == true); // drop + delete
    assert!(!table_exists(&pool, "c_tag").await);
    assert!(env.node.service.snapshot().collection("tag").is_none());
    let (_, orig) = env.admin.get(&format!("/change-sets/{created}")).await;
    assert_eq!(orig["data"]["status"], "undone");
    // Cannot undo twice.
    assert_eq!(undo(&env.admin, &created).await.0, StatusCode::CONFLICT);

    // (b) update -> undo -> old values; (c) delete -> undo -> row back.
    env.article_collection().await;
    let a = env
        .article(json!({"title": "a", "body": "old body", "views": 3}))
        .await;
    let b = env
        .article(json!({"title": "b", "body": "keep me", "slug": "bee"}))
        .await;
    let (_, before_b) = item(&env, "article", &b).await;
    let d = propose_ok(
        &env.admin,
        json!([
            {"kind": "item_update", "collection": "article", "key": a,
             "data": {"body": "new body", "views": 9}},
            {"kind": "item_delete", "collection": "article", "key": b},
        ]),
    )
    .await;
    let edit = set_id(&d);
    assert_eq!(approve(&env.admin, &edit).await.0, StatusCode::OK);
    assert_eq!(
        item(&env, "article", &a).await.1["data"]["body"],
        "new body"
    );
    assert_eq!(item(&env, "article", &b).await.0, StatusCode::NOT_FOUND);

    let (s, u) = undo(&env.admin, &edit).await;
    assert_eq!(s, StatusCode::CREATED, "{u}");
    let undo_id = set_id(&u["data"]);
    let row_a = item(&env, "article", &a).await.1;
    assert_eq!(row_a["data"]["body"], "old body");
    assert_eq!(row_a["data"]["views"], 3);
    let (s, after_b) = item(&env, "article", &b).await;
    assert_eq!(s, StatusCode::OK);
    // the same row: id, created_at and every field
    assert_eq!(after_b["data"], before_b["data"]);

    // (d) undo of the undo: the edit is back.
    let (s, uu) = undo(&env.admin, &undo_id).await;
    assert_eq!(s, StatusCode::CREATED, "{uu}");
    assert_eq!(uu["data"]["change_set"]["status"], "applied");
    assert_eq!(
        item(&env, "article", &a).await.1["data"]["body"],
        "new body"
    );
    assert_eq!(item(&env, "article", &b).await.0, StatusCode::NOT_FOUND);
    let (_, first_undo) = env.admin.get(&format!("/change-sets/{undo_id}")).await;
    assert_eq!(first_undo["data"]["status"], "undone");
    env.cleanup().await;
}

#[tokio::test]
async fn undo_of_field_changes_restores_definitions_and_values() {
    let env = Env::new().await;
    env.article_collection().await;
    let a = env.article(json!({"title": "a", "secret": "s1"})).await;
    let _b = env.article(json!({"title": "b"})).await; // secret NULL
    let d = propose_ok(
        &env.admin,
        json!([
            {"kind": "schema", "action": "drop_field", "collection": "article", "field": "secret"},
            {"kind": "schema", "action": "update_field", "collection": "article", "field": "body",
             "patch": {"name": "content"}},
            {"kind": "schema", "action": "update_field", "collection": "article", "field": "views",
             "patch": {"default": 5}},
        ]),
    )
    .await;
    assert_eq!(d["plan"]["ops"][0]["class"], "destructive");
    let id = set_id(&d);
    assert_eq!(approve(&env.admin, &id).await.0, StatusCode::OK);
    let snap = env.node.service.snapshot();
    let art = snap.collection("article").unwrap();
    assert!(art.field("secret").is_none() && art.field("content").is_some());

    let (s, u) = undo(&env.admin, &id).await;
    assert_eq!(s, StatusCode::CREATED, "{u}");
    assert_eq!(u["data"]["applied"], true, "{u}");
    let snap = env.node.service.snapshot();
    let art = snap.collection("article").unwrap();
    assert!(art.field("content").is_none());
    assert!(art.field("body").is_some());
    assert!(art.field("secret").is_some());
    assert_eq!(
        art.field("views").unwrap().default,
        Some(contentera_core::Value::Int(0))
    );
    assert_eq!(item(&env, "article", &a).await.1["data"]["secret"], "s1");
    let (_, rows) = env
        .admin
        .get("/items/article?filter=%7B%22secret%22%3A%7B%22_null%22%3Atrue%7D%7D")
        .await;
    assert_eq!(rows["data"].as_array().unwrap().len(), 1, "{rows}");
    env.cleanup().await;
}

#[tokio::test]
async fn autonomy_levels_decide_auto_apply_for_automation_only() {
    let env = Env::new().await;
    env.article_collection().await;
    let a = env.article(json!({"title": "a"})).await;
    let role = env.role("bot").await;
    env.permissions(
        &role,
        json!([
            {"collection": "article", "action": "create"},
            {"collection": "article", "action": "read"},
            {"collection": "article", "action": "update"},
            {"collection": "article", "action": "delete"},
        ]),
    )
    .await;
    let (bot_id, _) = env.user("bot", Some(&role)).await;
    let bot = Uuid::parse_str(&bot_id).unwrap();
    let svc = &env.node.changesets;
    let create: ChangeOp = serde_json::from_value(
        json!({"kind": "item_create", "collection": "article", "data": {"title": "by bot"}}),
    )
    .unwrap();
    let draft: ChangeOp = serde_json::from_value(
        json!({"kind": "item_create", "collection": "article", "data": {"title": "draft"}, "draft": true}),
    )
    .unwrap();
    let delete: ChangeOp =
        serde_json::from_value(json!({"kind": "item_delete", "collection": "article", "key": a}))
            .unwrap();
    let proposal = |ops: Vec<ChangeOp>| Proposal {
        title: "bot".into(),
        reason: String::new(),
        ops,
    };

    // edit level: item create auto-applies
    let p = svc
        .propose(
            proposal(vec![create.clone()]),
            Author::api_token(bot, Some(AutonomyLevel::Edit)),
        )
        .await
        .unwrap();
    assert_eq!(p.decision, Decision::AutoApply);
    assert!(p.applied);
    assert_eq!(p.change_set.status, Status::Applied);
    assert_eq!(p.change_set.decided_by, None);
    assert_eq!(env.article_count().await, 2);

    // the fixed rule: a delete waits, even at the highest level
    let p = svc
        .propose(
            proposal(vec![delete.clone()]),
            Author::api_token(bot, Some(AutonomyLevel::Publish)),
        )
        .await
        .unwrap();
    assert!(matches!(p.decision, Decision::NeedsApproval { .. }));
    assert_eq!(p.change_set.status, Status::Proposed);
    // and cannot be applied without a person
    assert!(svc.apply(p.change_set.id).await.is_err());
    assert_eq!(env.article_count().await, 2);

    // draft level: only draft-marked writes
    let p = svc
        .propose(
            proposal(vec![create.clone()]),
            Author::api_token(bot, Some(AutonomyLevel::Draft)),
        )
        .await
        .unwrap();
    assert!(!p.applied);
    let p = svc
        .propose(
            proposal(vec![draft]),
            Author::api_token(bot, Some(AutonomyLevel::Draft)),
        )
        .await
        .unwrap();
    assert!(p.applied);

    // suggest / no level: nothing applies
    for level in [Some(AutonomyLevel::Suggest), None] {
        let p = svc
            .propose(
                proposal(vec![create.clone()]),
                Author::api_token(bot, level),
            )
            .await
            .unwrap();
        assert!(!p.applied, "{level:?}");
    }

    // a person never auto-applies, whatever the level
    let mut human = Author::user(bot);
    human.autonomy = Some(AutonomyLevel::Edit);
    let p = svc.propose(proposal(vec![create]), human).await.unwrap();
    assert_eq!(p.decision, Decision::AutoApply);
    assert!(!p.applied);
    assert_eq!(p.change_set.status, Status::Proposed);
    env.cleanup().await;
}

#[tokio::test]
async fn permission_ops_wait_for_a_person_apply_undo_and_publish_needs_a_workflow() {
    let env = Env::new().await;
    env.article_collection().await;
    let a = env.article(json!({"title": "a"})).await;
    let (s, _) = env.anon.get("/items/article").await;
    assert_eq!(
        s,
        StatusCode::UNAUTHORIZED,
        "the Public role reads nothing yet"
    );
    let d = propose_ok(
        &env.admin,
        json!([{"kind": "permission", "role": null,
                "permissions": [{"collection": "article", "action": "read", "fields": ["title"]}]}]),
    )
    .await;
    assert_eq!(d["plan"]["requires_human"], true);
    assert_eq!(d["decision"]["outcome"], "needs_approval");
    assert_eq!(d["plan"]["ops"][0]["reversible"], true, "{d}");
    // Nothing changed before the approval.
    let (s, _) = env.anon.get("/items/article").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, b) = approve(&env.admin, &set_id(&d)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["status"], "applied", "{b}");
    // Live at once, with the field limit; the stored permissions say so.
    let (s, b) = env.anon.get("/items/article").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"][0]["title"], "a", "{b}");
    assert!(b["data"][0].get("secret").is_none(), "{b}");
    let (_, p) = env.admin.get("/roles/public/permissions").await;
    assert_eq!(p["data"][0]["fields"], json!(["title"]), "{p}");
    // Undo puts the previous permissions (none) back.
    let (s, b) = env
        .admin
        .post(&format!("/change-sets/{}/undo", set_id(&d)), json!({}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert_eq!(b["data"]["change_set"]["status"], "applied", "{b}");
    let (s, _) = env.anon.get("/items/article").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "undone");

    let d = propose_ok(
        &env.admin,
        json!([{"kind": "publish", "collection": "article", "key": a}]),
    )
    .await;
    // `article` has no content workflow (ADR-013): the dry run fails and the
    // set is refused. Publish operations on workflow collections apply; see
    // workflow.rs.
    assert_eq!(d["decision"]["outcome"], "refused", "{d}");
    assert!(
        d["plan"]["ops"][0]["error"]
            .to_string()
            .contains("no content workflow"),
        "{d}"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn rest_access_listing_redaction_and_reject() {
    let env = Env::new().await;
    env.article_collection().await;
    let a = env.article(json!({"title": "a", "secret": "top"})).await;
    let role = env.role("writer").await;
    env.permissions(
        &role,
        json!([
            {"collection": "article", "action": "read", "fields": ["title"]},
            {"collection": "article", "action": "update", "fields": ["title"]},
        ]),
    )
    .await;
    let (_, writer) = env.user("writer", Some(&role)).await;
    let (_, other) = env.user("other", Some(&role)).await;

    // authentication required
    let (s, _) = propose(&env.anon, json!([])).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // malformed sets
    let (s, b) = propose(&env.admin, json!([])).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");
    let (s, _) = propose(&env.admin, json!([{"kind": "upsert"}])).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let mine = set_id(
        &propose_ok(
            &writer,
            json!([{"kind": "item_update", "collection": "article", "key": a, "data": {"title": "w"}}]),
        )
        .await,
    );
    // others do not see it; the admin does
    let (s, _) = other.get(&format!("/change-sets/{mine}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, l) = other.get("/change-sets").await;
    assert_eq!(l["data"].as_array().unwrap().len(), 0);
    let (_, l) = writer.get("/change-sets?status=proposed").await;
    assert_eq!(l["data"].as_array().unwrap().len(), 1);
    let (_, l) = env.admin.get("/change-sets?status=applied").await;
    assert_eq!(l["data"].as_array().unwrap().len(), 0);
    let (s, _) = env.admin.get("/change-sets?status=bogus").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // others cannot reject it; the author can withdraw it
    let (s, _) = other
        .post(&format!("/change-sets/{mine}/reject"), json!({}))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, b) = writer
        .post(
            &format!("/change-sets/{mine}/reject"),
            json!({"note": "changed my mind"}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["status"], "rejected");
    assert_eq!(b["data"]["error"], "changed my mind");

    // the inverse holds the before-state: only administrators see it
    let d = propose_ok(
        &writer,
        json!([{"kind": "item_update", "collection": "article", "key": a, "data": {"title": "w2"}}]),
    )
    .await;
    let id = set_id(&d);
    assert_eq!(approve(&env.admin, &id).await.0, StatusCode::OK);
    let (_, as_writer) = writer.get(&format!("/change-sets/{id}")).await;
    assert!(as_writer["data"]["ops"][0]["inverse"].is_null());
    assert_eq!(as_writer["data"]["ops"][0]["inverse_redacted"], true);
    let (_, as_admin) = env.admin.get(&format!("/change-sets/{id}")).await;
    assert_eq!(
        as_admin["data"]["ops"][0]["inverse"][0]["data"]["title"],
        "a"
    );
    // a non-admin's undo is only proposed
    let (s, u) = undo(&writer, &id).await;
    assert_eq!(s, StatusCode::CREATED, "{u}");
    assert_eq!(u["data"]["applied"], false);
    assert_eq!(u["data"]["change_set"]["status"], "proposed");
    assert_eq!(item(&env, "article", &a).await.1["data"]["title"], "w2");
    let (s, _) = approve(&env.admin, &set_id(&u["data"])).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(item(&env, "article", &a).await.1["data"]["title"], "a");

    // re-plan
    let d = propose_ok(
        &env.admin,
        json!([{"kind": "item_update", "collection": "article", "key": a, "data": {"title": "z"}}]),
    )
    .await;
    let (s, p) = env
        .admin
        .post(&format!("/change-sets/{}/plan", set_id(&d)), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(p["data"]["plan"]["ops"][0]["affected_rows"], 1);

    // documented in /openapi.json
    let (_, doc) = env.admin.get("/openapi.json").await;
    for path in [
        "/change-sets",
        "/change-sets/{id}",
        "/change-sets/{id}/approve",
        "/change-sets/{id}/reject",
        "/change-sets/{id}/undo",
    ] {
        assert!(doc["paths"][path].is_object(), "{path}");
    }
    assert!(doc["components"]["schemas"]["ChangeSet"].is_object());
    env.cleanup().await;
}

/// A session sees its own schema changes; nobody else does before it commits.
#[tokio::test]
async fn a_session_keeps_its_schema_changes_to_itself_until_it_commits() {
    use contentera_connect::PostgresConnector;
    use contentera_schema::{ApplyOptions, Change, CollectionDef, FieldDef, FieldType};
    let env = Env::new().await;
    let svc = &env.node.service;
    let pool = svc.pool().clone();
    let version = common::counter(&pool).await;
    let change = Change::CreateCollection(CollectionDef::new(
        "kv",
        vec![FieldDef::new("k", FieldType::String)],
    ));
    let opts = ApplyOptions {
        dry_run: false,
        confirm: false,
    };

    // Rolled back: no trace.
    let main = PostgresConnector::new(pool.clone());
    let mut session = main.session().await.unwrap();
    let report = session.change_schema(svc, &change, opts).await.unwrap();
    assert!(report.applied);
    let inside = session.schema().await.unwrap();
    assert!(inside.collection("kv").is_some());
    assert_eq!(inside.version, version + 1);
    assert_eq!(session.schema_version().await.unwrap(), version + 1);
    assert!(svc.snapshot().collection("kv").is_none());
    session.rollback().await.unwrap();
    assert!(!table_exists(&pool, "c_kv").await);
    assert_eq!(common::counter(&pool).await, version);

    // Committed, then live, whether this call or the server's own listener
    // loads it first.
    let mut session = main.session().await.unwrap();
    session.change_schema(svc, &change, opts).await.unwrap();
    session.commit().await.unwrap();
    svc.refresh_if_stale().await.unwrap();
    assert!(svc.snapshot().collection("kv").is_some());
    assert!(table_exists(&pool, "c_kv").await);
    env.cleanup().await;
}

#[tokio::test]
async fn plugin_install_invoke_and_remove_require_approval() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let env = Env::new().await;
    let (_, user) = env.user("viewer", None).await;
    let component = STANDARD
        .encode(wat::parse_str(include_str!("../../contentera-plugin/examples/echo.wat")).unwrap());
    let ops = json!([{"kind":"plugin_install","package":{"name":"echo","extensions":["endpoint"],"component":component}}]);
    let d = propose_ok(&env.admin, ops.clone()).await;
    assert_eq!(d["plan"]["risk"], "code", "{d}");
    assert_eq!(d["decision"]["outcome"], "needs_approval", "{d}");
    let id = set_id(&d);
    let (_, token) = env
        .admin
        .post("/tokens", json!({"name":"automation"}))
        .await;
    let bot = Client::bearer(&env.node, token["data"]["token"].as_str().unwrap());
    assert_eq!(propose(&bot, ops.clone()).await.0, StatusCode::FORBIDDEN);
    assert_eq!(approve(&bot, &id).await.0, StatusCode::FORBIDDEN);
    let (_, role) = env
        .admin
        .post(
            "/roles",
            json!({"name":"reviewer","app_access":true,"approve_change_sets":"destructive"}),
        )
        .await;
    let (_, reviewer) = env
        .user("reviewer", Some(role["data"]["id"].as_str().unwrap()))
        .await;
    let (status, review) = reviewer.get(&format!("/change-sets/{id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(review["data"]["abilities"]["approve"]["allowed"], false);
    assert_eq!(review["data"]["ops"][0]["payload_redacted"], true);
    assert_eq!(approve(&reviewer, &id).await.0, StatusCode::FORBIDDEN);
    let route = "/plugins/echo/invoke";
    let input = json!({"kind":"endpoint","input":{"hello":123}});
    assert_eq!(
        env.admin.post(route, input.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(approve(&user, &id).await.0, StatusCode::FORBIDDEN);
    let (s, b) = approve(&env.admin, &id).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(
        bot.post(route, input.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        user.post(route, input.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    let (s, b) = env.admin.post(route, input.clone()).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"], input["input"]);
    assert_eq!(
        env.admin
            .post(route, json!({"kind":"field_validator","input":true}))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let duplicate = propose_ok(&env.admin, ops).await;
    assert_eq!(duplicate["decision"]["outcome"], "refused");
    let remove = propose_ok(
        &env.admin,
        json!([{"kind":"plugin_remove","name":"echo","installation":id}]),
    )
    .await;
    assert_eq!(env.admin.post(route, input.clone()).await.0, StatusCode::OK);
    assert_eq!(
        approve(&env.admin, &set_id(&remove)).await.0,
        StatusCode::OK
    );
    assert_eq!(env.admin.post(route, input).await.0, StatusCode::NOT_FOUND);
    env.cleanup().await;
}

#[tokio::test]
async fn review_stream_signals_committed_changes_without_sending_content() {
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use std::time::Duration;
    use tower::ServiceExt;

    let env = Env::new().await;
    env.article_collection().await;
    let anon = Client::new(&env.node);
    assert_eq!(
        anon.get("/change-sets/events").await.0,
        StatusCode::UNAUTHORIZED
    );
    let (_, login) = anon
        .post(
            "/auth/login",
            json!({"email": common::ADMIN_EMAIL, "password": common::ADMIN_PASSWORD}),
        )
        .await;
    let jwt = login["data"]["access_token"].as_str().unwrap();
    let response = env
        .node
        .router
        .clone()
        .oneshot(
            Request::get("/change-sets/events")
                .header("authorization", format!("Bearer {jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    async fn event(body: &mut Body) -> String {
        let frame = tokio::time::timeout(Duration::from_secs(3), body.frame())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap()
    }
    assert_eq!(event(&mut body).await.trim(), "data: ready");
    let proposal = propose_ok(
        &env.admin,
        json!([{"kind":"item_create", "collection":"article","data":{"title":"private title"}}]),
    )
    .await;
    assert_eq!(event(&mut body).await.trim(), "data: changed");
    assert_eq!(
        approve(&env.admin, &set_id(&proposal)).await.0,
        StatusCode::OK
    );
    assert_eq!(event(&mut body).await.trim(), "data: changed");
}

#[tokio::test]
async fn local_model_is_private_and_disabled_by_default() {
    let env = Env::new().await;
    let anon = Client::new(&env.node);
    assert_eq!(anon.get("/agent/model").await.0, StatusCode::UNAUTHORIZED);
    let (_, config) = env.admin.get("/agent/model").await;
    assert_eq!(config, json!({"model": null}));
    let input = json!({"system": "test", "messages": [], "tools": []});
    assert_eq!(
        env.admin.post("/agent/model", input).await.0,
        StatusCode::FORBIDDEN
    );
}

/// An undo writes the values the fields had before. Its author may be allowed
/// to write a field without reading it, and must not learn it this way.
#[tokio::test]
async fn an_undo_does_not_show_values_the_author_may_not_read() {
    let env = Env::new().await;
    env.article_collection().await;
    let id = env
        .article(json!({"title": "old", "secret": "s3cr3t"}))
        .await;
    let role = env.role("blind writer").await;
    env.permissions(
        &role,
        json!([
            {"collection": "article", "action": "read", "fields": ["title"]},
            {"collection": "article", "action": "update", "fields": ["title", "secret"]},
        ]),
    )
    .await;
    let (_, writer) = env.user("writer", Some(&role)).await;
    let d = propose_ok(
        &writer,
        json!([{"kind": "item_update", "collection": "article", "key": id,
                "data": {"title": "new", "secret": "mine"}}]),
    )
    .await;
    let set = set_id(&d);
    let (s, b) = approve(&env.admin, &set).await;
    assert_eq!(s, StatusCode::OK, "{b}");

    let (s, u) = undo(&writer, &set).await;
    assert!(s.is_success(), "{u}");
    let uri = format!("/change-sets/{}", set_id(&u["data"]));
    let (_, own) = writer.get(&uri).await;
    for b in [&u, &own] {
        assert!(!b.to_string().contains("s3cr3t"), "{b}");
    }
    let op = &own["data"]["ops"][0];
    assert_eq!(op["payload"]["data"], json!({"title": "old"}));
    assert_eq!(op["payload_redacted"], true);
    // who approves it sees all of it, and it still restores the value
    let (_, full) = env.admin.get(&uri).await;
    assert_eq!(
        full["data"]["ops"][0]["payload"]["data"]["secret"],
        "s3cr3t"
    );
    let (s, b) = approve(&env.admin, &set_id(&u["data"])).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(
        item(&env, "article", &id).await.1["data"]["secret"],
        "s3cr3t"
    );
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_restores_the_display_name_and_menu_visibility() {
    let env = Env::new().await;
    let shown = async || {
        let (_, schema) = env.admin.get("/schema").await;
        let c = schema["collections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "faq")
            .unwrap()
            .clone();
        json!([c["display_name"], c["show_in_menu"]])
    };
    let create = propose_ok(
        &env.admin,
        json!([{"kind": "schema", "action": "create_collection", "name": "faq",
                "display_name": "Questions", "show_in_menu": false,
                "fields": [{"name": "title", "type": "string"}]}]),
    )
    .await;
    let (s, body) = approve(&env.admin, &set_id(&create)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(shown().await, json!(["Questions", false]));
    let update = propose_ok(
        &env.admin,
        json!([{"kind": "schema", "action": "update_collection", "collection": "faq",
                "patch": {"display_name": null, "show_in_menu": true}}]),
    )
    .await;
    let id = set_id(&update);
    let (s, body) = approve(&env.admin, &id).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(shown().await, json!(["Faq", true]));
    let (s, body) = undo(&env.admin, &id).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    assert_eq!(shown().await, json!(["Questions", false]));
    env.cleanup().await;
}
