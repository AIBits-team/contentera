//! Relational querying (ADR-019 B2) over HTTP against a real PostgreSQL:
//! filters across relations, nested `expand` and dotted `fields` in REST,
//! nested relation fields and relation filters in GraphQL, the many-to-many
//! inverse, the expansion depth limit, and the permission matrix extended to
//! related rows and fields: the caller's row filter, field list and workflow
//! visibility on every related collection apply to related reads and to
//! filters across relations, and a write may reference only items the caller
//! can read.

mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};
use uuid::Uuid;

fn code(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap_or("<no error code>")
}

fn col(body: &Value, key: &str) -> Vec<String> {
    body["data"]
        .as_array()
        .unwrap_or_else(|| panic!("no data array in {body}"))
        .iter()
        .map(|r| r[key].as_str().unwrap_or("<none>").to_string())
        .collect()
}

async fn gql(c: &Client, q: &str) -> Value {
    let (s, b) = c.post("/graphql", json!({"query": q})).await;
    assert!(
        s == StatusCode::OK || s == StatusCode::BAD_REQUEST,
        "{s} {b}"
    );
    b
}

async fn add(env: &Env, coll: &str, body: Value) -> String {
    let (s, b) = env.admin.post(&format!("/items/{coll}"), body).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    b["data"]["id"].as_str().unwrap().to_string()
}

struct Blog {
    env: Env,
    /// read everything it may see; create articles
    reader: Client,
    /// reads articles only
    narrow: Client,
    ada: String,
    bob: String,
    go: String,
    a2: String,
}

/// `org` (with a workflow: acme published, init a draft) <- `person.org`
/// (inverse `members`); `person` <- `article.author` (inverse `articles`);
/// `article` -> `tag` (many-to-many `tags`, inverse `articles`).
///
/// People: Ada (acme), Bob (init, hidden), Cy (acme). Articles: a1 by Ada
/// tagged rust+go, a2 by Bob tagged go, a3 by Cy.
///
/// The `reader` role reads articles and tags, people that are not hidden
/// (fields `name` and `org_id` only) and orgs (workflow: published only); it
/// may create articles. The `narrow` role reads articles only.
async fn blog() -> Blog {
    let env = Env::new().await;
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "org", "workflow": "draft_publish",
                   "fields": [{"name": "name", "type": "string"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    env.collection("tag", json!([{"name": "label", "type": "string"}]))
        .await;
    for body in [
        json!({"name": "person",
               "fields": [{"name": "name", "type": "string"}, {"name": "secret", "type": "string"},
                          {"name": "hidden", "type": "boolean"}],
               "relations": [{"name": "org", "kind": "many_to_one", "target": "org",
                              "on_delete": "set_null", "inverse": "members"}]}),
        json!({"name": "article", "fields": [{"name": "title", "type": "string"}],
               "relations": [
                   {"name": "author", "kind": "many_to_one", "target": "person",
                    "on_delete": "set_null", "inverse": "articles"},
                   {"name": "tags", "kind": "many_to_many", "target": "tag", "inverse": "articles"}]}),
    ] {
        let (s, b) = env.admin.post("/schema/collections", body).await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
    }
    let acme = add(&env, "org", json!({"name": "acme"})).await;
    let (s, b) = env
        .admin
        .post(&format!("/items/org/{acme}/publish"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let init = add(&env, "org", json!({"name": "init"})).await;
    let ada = add(
        &env,
        "person",
        json!({"name": "Ada", "secret": "s-ada", "hidden": false, "org_id": acme}),
    )
    .await;
    let bob = add(
        &env,
        "person",
        json!({"name": "Bob", "secret": "s-bob", "hidden": true, "org_id": init}),
    )
    .await;
    let cy = add(
        &env,
        "person",
        json!({"name": "Cy", "secret": "s-cy", "hidden": false, "org_id": acme}),
    )
    .await;
    let rust = add(&env, "tag", json!({"label": "rust"})).await;
    let go = add(&env, "tag", json!({"label": "go"})).await;
    add(
        &env,
        "article",
        json!({"title": "a1", "author_id": ada, "tags": [rust, go]}),
    )
    .await;
    let a2 = add(
        &env,
        "article",
        json!({"title": "a2", "author_id": bob, "tags": [go]}),
    )
    .await;
    add(&env, "article", json!({"title": "a3", "author_id": cy})).await;

    let role = env.role("reader").await;
    env.permissions(
        &role,
        json!([
            {"collection": "article", "action": "read"},
            {"collection": "article", "action": "create", "fields": ["title", "author_id", "tags"]},
            {"collection": "article", "action": "update", "fields": ["title"]},
            {"collection": "tag", "action": "read"},
            {"collection": "org", "action": "read"},
            {"collection": "person", "action": "read", "fields": ["name", "org_id"],
             "filter": {"hidden": false}},
        ]),
    )
    .await;
    let (_, reader) = env.user("reader", Some(&role)).await;
    let role = env.role("narrow").await;
    env.permissions(&role, json!([{"collection": "article", "action": "read"}]))
        .await;
    let (_, narrow) = env.user("narrow", Some(&role)).await;
    Blog {
        env,
        reader,
        narrow,
        ada,
        bob,
        go,
        a2,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_filters_nested_expand_and_dotted_fields() {
    let b = blog().await;
    let c = &b.env.admin;

    // filters across relations: dotted, nested objects, lists, inverses
    for (coll, filter, key, want) in [
        (
            "article",
            json!({"author.name": "Ada"}),
            "title",
            vec!["a1"],
        ),
        (
            "article",
            json!({"author": {"org": {"name": {"_eq": "init"}}}}),
            "title",
            vec!["a2"],
        ),
        (
            "article",
            json!({"tags.label": "go"}),
            "title",
            vec!["a1", "a2"],
        ),
        (
            "article",
            json!({"tags": {"_contains": b.go}}),
            "title",
            vec!["a1", "a2"],
        ),
        (
            "article",
            json!({"tags": {"_empty": true}}),
            "title",
            vec!["a3"],
        ),
        (
            "tag",
            json!({"articles.author.name": "Bob"}),
            "label",
            vec!["go"],
        ),
        (
            "org",
            json!({"members.articles.title": "a3"}),
            "name",
            vec!["acme"],
        ),
    ] {
        let (s, got) = c.get(&list_uri(coll, &filter, "sort=created_at")).await;
        assert_eq!(s, StatusCode::OK, "{filter}: {got}");
        assert_eq!(col(&got, key), want, "{coll} {filter}");
    }

    // dotted fields: only what was asked for, at every level
    let (s, got) = c
        .get("/items/article?sort=title&limit=1&fields=title,author.name,author.articles.title,tags.label")
        .await;
    assert_eq!(s, StatusCode::OK, "{got}");
    assert_eq!(
        got["data"][0],
        json!({"title": "a1",
               "author": {"name": "Ada", "articles": [{"title": "a1"}]},
               "tags": [{"label": "rust"}, {"label": "go"}]})
    );
    // nested expand: every readable field of each level
    let (s, got) = c
        .get(&format!(
            "/items/article/{}?expand=author.org,tags.articles",
            b.a2
        ))
        .await;
    assert_eq!(s, StatusCode::OK, "{got}");
    let d = &got["data"];
    assert_eq!(d["author"]["name"], "Bob");
    assert_eq!(d["author"]["org_id"], d["author"]["org"]["id"]);
    assert_eq!(d["author"]["org"]["name"], "init");
    let go_articles: Vec<&str> = d["tags"][0]["articles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["title"].as_str().unwrap())
        .collect();
    assert_eq!(go_articles, ["a1", "a2"]);
    // the read side of a many-to-many inverse
    let (s, got) = c
        .get("/items/tag?sort=label&fields=label,articles.title,articles.author.name")
        .await;
    assert_eq!(s, StatusCode::OK, "{got}");
    assert_eq!(
        got["data"],
        json!([
            {"label": "go", "articles": [{"title": "a1", "author": {"name": "Ada"}},
                                         {"title": "a2", "author": {"name": "Bob"}}]},
            {"label": "rust", "articles": [{"title": "a1", "author": {"name": "Ada"}}]}
        ])
    );
    // the IR's nested selector is the same as the dotted path
    let (s, got) = c
        .get("/items/org?sort=name&fields=name,members.name&expand=members.articles")
        .await;
    assert_eq!(s, StatusCode::OK, "{got}");
    assert_eq!(got["data"][0]["members"][0]["name"], "Ada");
    assert_eq!(got["data"][0]["members"][0]["articles"][0]["title"], "a1");

    // the depth limit (default 3) and unknown relations
    let (s, got) = c.get("/items/org?expand=members.articles.tags").await;
    assert_eq!(s, StatusCode::OK, "{got}");
    for uri in [
        "/items/org?expand=members.articles.tags.articles",
        "/items/org?fields=members.articles.tags.articles.title",
    ] {
        let (s, got) = c.get(uri).await;
        assert_eq!(
            (s, code(&got)),
            (StatusCode::BAD_REQUEST, "expand_too_deep"),
            "{uri}: {got}"
        );
        assert_eq!(got["error"]["details"]["max_depth"], 3);
    }
    let (s, got) = c.get("/items/article?expand=author.nope").await;
    assert_eq!(
        (s, code(&got)),
        (StatusCode::BAD_REQUEST, "invalid_request")
    );
    b.env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn graphql_relation_filters_inverse_and_depth() {
    let b = blog().await;
    let c = &b.env.admin;
    let got = gql(
        c,
        r#"{ article_list(filter: {author: {org: {name: {_eq: "acme"}}}}, sort: [{field: title}]) { items { title } } }"#,
    )
    .await;
    assert_eq!(
        got["data"]["article_list"]["items"],
        json!([{"title": "a1"}, {"title": "a3"}]),
        "{got}"
    );
    let got = gql(
        c,
        r#"{ tag_list(filter: {articles: {_or: [{title: {_eq: "a2"}}, {author: {name: {_eq: "Ada"}}}]}}, sort: [{field: label}]) {
               items { label articles(sort: [{field: title}]) { total_count items { title author { name } } } } } }"#,
    )
    .await;
    assert_eq!(
        got["data"]["tag_list"]["items"],
        json!([
            {"label": "go", "articles": {"total_count": 2, "items": [
                {"title": "a1", "author": {"name": "Ada"}}, {"title": "a2", "author": {"name": "Bob"}}]}},
            {"label": "rust", "articles": {"total_count": 1, "items": [
                {"title": "a1", "author": {"name": "Ada"}}]}}
        ]),
        "{got}"
    );
    // filtering a list by a linked id
    let got = gql(
        c,
        &format!(
            r#"{{ article_list(filter: {{tags: {{id: {{_eq: "{}"}}}}}}, sort: [{{field: title}}]) {{ items {{ title }} }} }}"#,
            b.go
        ),
    )
    .await;
    assert_eq!(
        got["data"]["article_list"]["items"],
        json!([{"title": "a1"}, {"title": "a2"}])
    );
    // three relations deep is fine, four is not
    let got = gql(
        c,
        "{ org_list(limit: 5) { items { members(limit: 5) { items { articles(limit: 5) { items { tags { label } } } } } } } }",
    )
    .await;
    assert!(got.get("errors").is_none(), "{got}");
    let got = gql(
        c,
        "{ org_list(limit: 5) { items { members(limit: 5) { items { articles(limit: 5) { items { tags { articles(limit: 5) { total_count } } } } } } } } }",
    )
    .await;
    assert_eq!(
        got["errors"][0]["extensions"]["code"], "expand_too_deep",
        "{got}"
    );
    b.env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn permission_matrix_on_related_rows_and_fields() {
    let b = blog().await;
    let (admin, reader, narrow) = (&b.env.admin, &b.reader, &b.narrow);

    // --- filters across relations --------------------------------------
    // (filter, admin sees, reader sees): a hidden row (Bob) or an
    // unpublished one (org init) never matches for the reader.
    for (filter, all, visible) in [
        (json!({"author.name": "Bob"}), vec!["a2"], vec![]),
        (json!({"author.org.name": "init"}), vec!["a2"], vec![]),
        (
            json!({"_not": {"author.name": "Bob"}}),
            vec!["a1", "a3"],
            vec!["a1", "a2", "a3"],
        ),
        (
            json!({"author.org.name": "acme"}),
            vec!["a1", "a3"],
            vec!["a1", "a3"],
        ),
    ] {
        let uri = list_uri("article", &filter, "sort=title");
        let (_, got) = admin.get(&uri).await;
        assert_eq!(col(&got, "title"), all, "admin {filter}");
        let (s, got) = reader.get(&uri).await;
        assert_eq!(s, StatusCode::OK, "{filter}: {got}");
        assert_eq!(col(&got, "title"), visible, "reader {filter}");
    }
    let (_, got) = reader
        .get(&list_uri("person", &json!({"articles.title": "a2"}), ""))
        .await;
    assert!(col(&got, "name").is_empty(), "{got}");
    let (_, got) = reader
        .get(&list_uri("org", &json!({"members.name": "Bob"}), ""))
        .await;
    assert!(col(&got, "name").is_empty(), "{got}");
    // a field the reader may not read is not filterable through a path,
    // and neither is a collection it may not read at all
    for (client, filter) in [
        (reader, json!({"author.secret": "s-ada"})),
        (reader, json!({"author": {"hidden": {"_eq": false}}})),
        (narrow, json!({"tags.label": "go"})),
        (narrow, json!({"author.name": "Ada"})),
    ] {
        let (s, got) = client.get(&list_uri("article", &filter, "")).await;
        assert_eq!(
            (s, code(&got)),
            (StatusCode::FORBIDDEN, "field_not_allowed"),
            "{filter}: {got}"
        );
    }
    // the id list is the caller's own data
    let (s, got) = narrow
        .get(&list_uri(
            "article",
            &json!({"tags": {"_contains": b.go}}),
            "sort=title",
        ))
        .await;
    assert_eq!(s, StatusCode::OK, "{got}");
    assert_eq!(col(&got, "title"), ["a1", "a2"]);

    // --- related reads ---------------------------------------------------
    let (s, got) = reader
        .get("/items/article?sort=title&fields=title,author.name,author.org.name")
        .await;
    assert_eq!(s, StatusCode::OK, "{got}");
    assert_eq!(
        got["data"],
        json!([
            {"title": "a1", "author": {"name": "Ada", "org": {"name": "acme"}}},
            {"title": "a2", "author": null},
            {"title": "a3", "author": {"name": "Cy", "org": {"name": "acme"}}}
        ])
    );
    // every readable field of a related item, and no more
    let (_, got) = reader
        .get(&format!(
            "/items/article?expand=author&filter={}",
            enc(&json!({"title": "a1"}).to_string())
        ))
        .await;
    let mut keys: Vec<&str> = got["data"][0]["author"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(keys, ["created_at", "id", "name", "org_id", "updated_at"]);
    // inverses leave hidden items out
    let (_, got) = reader
        .get("/items/tag?sort=label&fields=label,articles.title,articles.author.name")
        .await;
    assert_eq!(
        got["data"][0],
        json!({"label": "go", "articles": [{"title": "a1", "author": {"name": "Ada"}},
                                          {"title": "a2", "author": null}]})
    );
    let (_, got) = reader.get("/items/org?fields=name,members.name").await;
    assert_eq!(
        got["data"],
        json!([{"name": "acme", "members": [{"name": "Ada"}, {"name": "Cy"}]}])
    );
    // selecting a hidden field or a collection the caller may not read
    for (client, uri, want) in [
        (
            reader,
            "/items/article?fields=title,author.secret",
            "field_not_allowed",
        ),
        (narrow, "/items/article?expand=author", "forbidden"),
        (
            narrow,
            "/items/article?fields=title,tags.label",
            "forbidden",
        ),
    ] {
        let (s, got) = client.get(uri).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{uri}: {got}");
        assert_eq!(code(&got), want, "{uri}: {got}");
    }
    // GraphQL agrees
    let got = gql(
        reader,
        r#"{ article_list(filter: {author: {name: {_eq: "Bob"}}}) { items { title } }
             all: article_list(sort: [{field: title}]) { items { title author { name } } } }"#,
    )
    .await;
    assert_eq!(got["data"]["article_list"]["items"], json!([]), "{got}");
    assert_eq!(
        got["data"]["all"]["items"][1],
        json!({"title": "a2", "author": null})
    );
    let got = gql(
        reader,
        r#"{ article_list(filter: {author: {secret: {_eq: "s-ada"}}}) { items { title } } }"#,
    )
    .await;
    assert_eq!(
        got["errors"][0]["extensions"]["code"], "field_not_allowed",
        "{got}"
    );

    // --- writes ----------------------------------------------------------
    // A reference to an item the caller cannot read is answered exactly
    // like one to an item that does not exist.
    let hidden = reader
        .post("/items/article", json!({"title": "x", "author_id": b.bob}))
        .await;
    let missing = reader
        .post(
            "/items/article",
            json!({"title": "x", "author_id": Uuid::new_v4().to_string()}),
        )
        .await;
    assert_eq!(
        (hidden.0, code(&hidden.1)),
        (StatusCode::BAD_REQUEST, "invalid_reference"),
        "{}",
        hidden.1
    );
    assert_eq!(hidden.0, missing.0);
    assert_eq!(hidden.1["error"]["details"], missing.1["error"]["details"]);
    assert_eq!(
        hidden.1["error"]["details"],
        json!({"field": "author_id", "relation": "author", "target": "person"})
    );
    let (s, got) = reader
        .post(
            "/items/article",
            json!({"title": "x", "author_id": b.ada, "tags": [b.go]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{got}");
    // the administrator may reference anything
    let (s, got) = admin
        .post("/items/article", json!({"title": "y", "author_id": b.bob}))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{got}");
    // a bulk update by a path through hidden rows changes nothing
    let (s, got) = reader
        .patch(
            "/items/article",
            json!({"filter": {"author.name": "Bob"}, "data": {"title": "changed"}}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{got}");
    assert_eq!(got["data"], json!([]));
    let (_, got) = admin.get(&format!("/items/article/{}", b.a2)).await;
    assert_eq!(got["data"]["title"], "a2");
    let (s, got) = reader
        .patch(
            "/items/article",
            json!({"filter": {"author.secret": "s-bob"}, "data": {"title": "changed"}}),
        )
        .await;
    assert_eq!(
        (s, code(&got)),
        (StatusCode::FORBIDDEN, "field_not_allowed"),
        "{got}"
    );
    b.env.cleanup().await;
}
