//! Typed relations (ADR-019) on items through REST, GraphQL and SOAP: the
//! values, the errors, REST `expand` and the GraphQL relation fields.

mod common;

use std::sync::Arc;

use axum::{body::Body, http::Method, http::StatusCode};
use common::*;
use contentera_query::Filter;
use contentera_schema::SchemaSnapshot;
use contentera_soap::{
    Call, Fault, ListArgs, Reply, SoapVersion,
    client::parse_response,
    parity::{self, HttpReply, HttpRequest, Transport},
};
use serde_json::{Value, json};
use uuid::Uuid;

struct Wire(Client);

impl Transport for Wire {
    async fn send(&self, req: HttpRequest) -> HttpReply {
        let headers: Vec<(&str, &str)> = req
            .headers
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let r = self
            .0
            .request(
                Method::from_bytes(req.method.as_bytes()).unwrap(),
                &req.path,
                &headers,
                Body::from(req.body),
            )
            .await;
        HttpReply {
            status: r.status.as_u16(),
            body: r.body,
        }
    }
}

fn snapshot(env: &Env) -> Arc<SchemaSnapshot> {
    env.node.service.snapshot()
}

async fn soap(env: &Env, call: &Call, v: SoapVersion) -> Result<Reply, Fault> {
    let snap = snapshot(env);
    let req = parity::soap_request(&snap, call, v);
    let reply = Wire(env.admin.clone()).send(req).await;
    parse_response(&snap, call.collection(), &reply.body)
}

async fn gql(c: &Client, q: &str) -> Value {
    let (s, b) = c.post("/graphql", json!({"query": q})).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    b
}

async fn add(env: &Env, coll: &str, body: Value) -> Value {
    let (s, b) = env.admin.post(&format!("/items/{coll}"), body).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    b["data"].clone()
}

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_string()
}

/// person <- article.author (restrict, inverse `articles`), article -> tag
/// (many-to-many `tags`).
async fn blog(env: &Env) {
    env.collection("person", json!([{"name": "name", "type": "string"}]))
        .await;
    env.collection("tag", json!([{"name": "label", "type": "string"}]))
        .await;
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "article",
                   "fields": [{"name": "title", "type": "string"}],
                   "relations": [
                       {"name": "author", "kind": "many_to_one", "target": "person", "inverse": "articles"},
                       {"name": "tags", "kind": "many_to_many", "target": "tag"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_values_errors_and_expand() {
    let env = Env::new().await;
    blog(&env).await;
    let c = &env.admin;
    let ada = id(&add(&env, "person", json!({"name": "Ada"})).await);
    let t1 = id(&add(&env, "tag", json!({"label": "a"})).await);
    let t2 = id(&add(&env, "tag", json!({"label": "b"})).await);

    let a = add(
        &env,
        "article",
        json!({"title": "x", "author_id": ada, "tags": [t2, t1]}),
    )
    .await;
    assert_eq!(a["author_id"], ada.as_str());
    assert_eq!(a["tags"], json!([t2, t1]));
    let aid = id(&a);
    let (_, got) = c.get(&format!("/items/article/{aid}")).await;
    assert_eq!(got["data"]["tags"], json!([t2, t1]));

    // expand: the referenced item, the linked items in order, the inverse
    let (s, got) = c
        .get(&format!("/items/article/{aid}?expand=author,tags"))
        .await;
    assert_eq!(s, StatusCode::OK, "{got}");
    assert_eq!(got["data"]["author"]["name"], "Ada");
    assert_eq!(got["data"]["author_id"], ada.as_str());
    let labels: Vec<&str> = got["data"]["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["b", "a"]);
    let (_, got) = c.get(&format!("/items/person/{ada}?expand=articles")).await;
    assert_eq!(got["data"]["articles"][0]["title"], "x");
    // expanding a list that was not selected still answers under its name
    let (_, got) = c.get("/items/article?fields=title&expand=tags").await;
    let row = &got["data"][0];
    assert_eq!(row["title"], "x");
    assert_eq!(row["tags"].as_array().unwrap().len(), 2);
    assert!(row.get("author_id").is_none());
    let (s, got) = c.get("/items/article?expand=nothing").await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{got}");
    assert!(got["error"]["message"].as_str().unwrap().contains("tags"));

    // update replaces the list; [] clears
    let (s, got) = c
        .patch(&format!("/items/article/{aid}"), json!({"tags": [t1]}))
        .await;
    assert_eq!(s, StatusCode::OK, "{got}");
    assert_eq!(got["data"]["tags"], json!([t1]));

    // errors
    let ghost = Uuid::new_v4().to_string();
    let (s, got) = c
        .post("/items/article", json!({"title": "y", "author_id": ghost}))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{got}");
    assert_eq!(got["error"]["code"], "invalid_reference");
    assert_eq!(
        got["error"]["details"],
        json!({"field": "author_id", "relation": "author", "target": "person"})
    );
    let (s, got) = c
        .post("/items/article", json!({"title": "y", "tags": [ghost]}))
        .await;
    assert_eq!(
        (s, &got["error"]["details"]["field"]),
        (StatusCode::BAD_REQUEST, &json!("tags"))
    );
    for bad in [json!("x"), json!(null), json!([t1, t1]), json!(["nope"])] {
        let (s, got) = c
            .post("/items/article", json!({"title": "y", "tags": bad}))
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{got}");
        assert_eq!(got["error"]["code"], "invalid_value");
        assert_eq!(got["error"]["details"]["field"], "tags");
    }
    let (s, got) = c.delete(&format!("/items/person/{ada}")).await;
    assert_eq!(s, StatusCode::CONFLICT, "{got}");
    assert_eq!(got["error"]["code"], "relation_restricted");
    assert_eq!(
        got["error"]["details"],
        json!({"relation": "article.author", "constraint": "c_article_author_id_fkey"})
    );
    // A many-to-many list is filtered with `_contains` (B2); `_eq` is not an
    // operator of a list.
    let (s, got) = c
        .get(&list_uri("article", &json!({"tags": {"_eq": t1}}), ""))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{got}");
    assert_eq!(got["error"]["code"], "invalid_operator");
    let (s, got) = c
        .get(&list_uri(
            "article",
            &json!({"tags": {"_contains": t1}}),
            "",
        ))
        .await;
    assert_eq!(s, StatusCode::OK, "{got}");
    assert_eq!(got["data"].as_array().unwrap().len(), 1);
    let (s, got) = c
        .get(&list_uri(
            "article",
            &json!({"author_id": {"_eq": ada}}),
            "",
        ))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(got["data"].as_array().unwrap().len(), 1);

    // OpenAPI shows the list
    let (_, doc) = c.get("/openapi.json").await;
    let tags = &doc["components"]["schemas"]["articleCreate"]["properties"]["tags"];
    assert_eq!(tags["type"], "array");
    assert_eq!(tags["items"]["format"], "uuid");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn graphql_relation_fields_and_inputs() {
    let env = Env::new().await;
    blog(&env).await;
    let c = &env.admin;
    let ada = id(&add(&env, "person", json!({"name": "Ada"})).await);
    let t1 = id(&add(&env, "tag", json!({"label": "a"})).await);
    let t2 = id(&add(&env, "tag", json!({"label": "b"})).await);

    let b = gql(
        c,
        &format!(
            r#"mutation {{ create_article(data: {{title: "g", author_id: "{ada}", tags: ["{t2}", "{t1}"]}})
                 {{ id author_id author {{ name }} tags {{ label }} }} }}"#
        ),
    )
    .await;
    assert!(b.get("errors").is_none(), "{b}");
    let a = &b["data"]["create_article"];
    assert_eq!(a["author"]["name"], "Ada");
    assert_eq!(a["tags"], json!([{"label": "b"}, {"label": "a"}]));
    let aid = id(a);

    let b = gql(
        c,
        &format!(
            r#"{{ person(id: "{ada}") {{ articles {{ items {{ title tags {{ label }} }} }} }} }}"#
        ),
    )
    .await;
    assert!(b.get("errors").is_none(), "{b}");
    assert_eq!(b["data"]["person"]["articles"]["items"][0]["title"], "g");

    let b = gql(
        c,
        &format!(
            r#"mutation {{ update_article(id: "{aid}", data: {{tags: []}}) {{ tags {{ id }} }} }}"#
        ),
    )
    .await;
    assert_eq!(b["data"]["update_article"]["tags"], json!([]), "{b}");

    let ghost = Uuid::new_v4();
    let b = gql(
        c,
        &format!(
            r#"mutation {{ create_article(data: {{title: "z", tags: ["{ghost}"]}}) {{ id }} }}"#
        ),
    )
    .await;
    assert_eq!(
        b["errors"][0]["extensions"]["code"], "invalid_reference",
        "{b}"
    );
    assert_eq!(b["errors"][0]["extensions"]["status"], 400, "{b}");
    let b = gql(
        c,
        &format!(r#"mutation {{ delete_person(id: "{ada}") {{ id }} }}"#),
    )
    .await;
    assert_eq!(
        b["errors"][0]["extensions"]["code"], "relation_restricted",
        "{b}"
    );
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn soap_links_agree_with_rest() {
    let env = Env::new().await;
    blog(&env).await;
    let ada = id(&add(&env, "person", json!({"name": "Ada"})).await);
    let t1 = id(&add(&env, "tag", json!({"label": "a"})).await);
    let t2 = id(&add(&env, "tag", json!({"label": "b"})).await);
    add(
        &env,
        "article",
        json!({"title": "x", "author_id": ada, "tags": [t2, t1]}),
    )
    .await;
    add(&env, "article", json!({"title": "y"})).await;

    // reads agree with REST, the lists included
    let snap = snapshot(&env);
    let wire = Wire(env.admin.clone());
    let call = Call::List {
        collection: "article".into(),
        args: ListArgs {
            filter: Some(Filter::from_json(&json!({"title": {"_eq": "x"}})).unwrap()),
            ..ListArgs::default()
        },
    };
    for v in [SoapVersion::V11, SoapVersion::V12] {
        let report = parity::run(&wire, &wire, &snap, &call, v).await;
        report.compare().unwrap_or_else(|e| panic!("{v:?}: {e}"));
    }
    let Ok(Reply::Rows { rows, .. }) = soap(&env, &call, SoapVersion::V11).await else {
        panic!()
    };
    assert_eq!(rows[0]["tags"], json!([t2, t1]));

    // writes: <tags><id>..</id></tags>, an empty element clears
    let item = json!({"title": "s", "tags": [t1, t2]});
    let Ok(Reply::Rows { rows, .. }) = soap(
        &env,
        &Call::Create {
            collection: "article".into(),
            items: vec![item.as_object().cloned().unwrap()],
        },
        SoapVersion::V12,
    )
    .await
    else {
        panic!()
    };
    assert_eq!(rows[0]["tags"], json!([t1, t2]));
    let sid = Uuid::parse_str(rows[0]["id"].as_str().unwrap()).unwrap();
    let Ok(Reply::Rows { rows, .. }) = soap(
        &env,
        &Call::Update {
            collection: "article".into(),
            id: sid,
            patch: json!({"tags": []}).as_object().cloned().unwrap(),
            expected_draft_version: None,
        },
        SoapVersion::V11,
    )
    .await
    else {
        panic!()
    };
    assert_eq!(rows[0]["tags"], json!([]));

    // faults carry the REST codes
    let ghost = Uuid::new_v4().to_string();
    let err = soap(
        &env,
        &Call::Create {
            collection: "article".into(),
            items: vec![json!({"tags": [ghost]}).as_object().cloned().unwrap()],
        },
        SoapVersion::V11,
    )
    .await
    .unwrap_err();
    assert_eq!((err.status, err.code.as_str()), (400, "invalid_reference"));
    let err = soap(
        &env,
        &Call::Delete {
            collection: "person".into(),
            id: Uuid::parse_str(&ada).unwrap(),
        },
        SoapVersion::V11,
    )
    .await
    .unwrap_err();
    assert_eq!(
        (err.status, err.code.as_str()),
        (409, "relation_restricted")
    );

    // the WSDL describes the list
    let (s, _) = env.admin.get("/soap?wsdl").await;
    assert_eq!(s, StatusCode::OK);
    let xsd = contentera_soap::wsdl::generate_xsd(&snap);
    assert!(xsd.contains(r#"name="IdList""#));
    assert!(
        xsd.contains(r#"<xs:element name="tags" type="tns:IdList" minOccurs="0"/>"#),
        "{xsd}"
    );
    env.cleanup().await;
}
