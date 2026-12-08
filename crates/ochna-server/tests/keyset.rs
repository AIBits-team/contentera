//! Keyset (cursor) pagination through REST, GraphQL and SOAP: walking a whole
//! collection page by page returns exactly the rows of one unpaged read, in
//! the same order, for ascending, descending, nullable and tied sort keys,
//! with row filters and field permissions applied, and a bad cursor is a 400.

mod common;

use axum::http::StatusCode;
use common::*;
use ochna_query::SortSpec;
use ochna_soap::{ListArgs, parity::Outcome};
use serde_json::{Value, json};

use ochna_soap::Call;

/// 23 rows: `n` cycles 0..5 (many ties) and every 7th row has no `n`; `grp`
/// is `a` for even rows and `b` for odd ones.
async fn seed(env: &Env) -> Vec<String> {
    env.collection(
        "ev",
        json!([
            {"name": "title", "type": "string", "nullable": false},
            {"name": "n", "type": "integer", "indexed": true},
            {"name": "grp", "type": "string"},
            {"name": "secret", "type": "string"},
        ]),
    )
    .await;
    let mut ids = Vec::new();
    for i in 0..23 {
        let mut row = json!({
            "title": format!("t{i:02}"),
            "grp": if i % 2 == 0 { "a" } else { "b" },
            "secret": "x",
        });
        if i % 7 != 0 {
            row["n"] = json!(i % 5);
        }
        let (s, b) = env.admin.post("/items/ev", row).await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
        ids.push(b["data"]["id"].as_str().unwrap().to_string());
    }
    ids
}

fn ids_of(body: &Value) -> Vec<String> {
    body["data"]
        .as_array()
        .unwrap_or_else(|| panic!("no data in {body}"))
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect()
}

/// Walk `who`'s view of `/items/ev` with `limit` per page and return the ids.
async fn walk_rest(who: &Client, sort: &str, extra: &str, limit: u32) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    let mut pages = 0;
    let mut after: Option<String> = None;
    loop {
        let mut uri = format!("/items/ev?limit={limit}&meta=next_cursor&fields=id,n,title{extra}");
        if !sort.is_empty() {
            uri.push_str(&format!("&sort={}", enc(sort)));
        }
        if let Some(a) = &after {
            uri.push_str(&format!("&after={}", enc(a)));
        }
        let (s, b) = who.get(&uri).await;
        assert_eq!(s, StatusCode::OK, "{b}");
        pages += 1;
        assert!(pages < 100, "cursor does not advance");
        out.extend(ids_of(&b));
        match b["meta"]["next_cursor"].as_str() {
            Some(c) => after = Some(c.to_string()),
            None => {
                assert!(b["meta"]["next_cursor"].is_null(), "{b}");
                return (out, pages);
            }
        }
    }
}

async fn unpaged(who: &Client, sort: &str, extra: &str) -> Vec<String> {
    let mut uri = format!("/items/ev?limit=1000&fields=id,n,title{extra}");
    if !sort.is_empty() {
        uri.push_str(&format!("&sort={}", enc(sort)));
    }
    let (s, b) = who.get(&uri).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    ids_of(&b)
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_walk_equals_unpaged_for_every_sort() {
    let env = Env::new().await;
    seed(&env).await;
    for sort in [
        "",
        "n",
        "-n",
        "n,title",
        "-n,-title",
        "grp,-n",
        "title",
        "-title",
        "-id",
        "id",
    ] {
        let all = unpaged(&env.admin, sort, "").await;
        assert_eq!(all.len(), 23);
        for limit in [1u32, 4, 7, 23, 50] {
            let (walked, pages) = walk_rest(&env.admin, sort, "", limit).await;
            assert_eq!(walked, all, "sort {sort:?} limit {limit}");
            assert_eq!(
                pages as u32,
                23u32.div_ceil(limit),
                "sort {sort:?} limit {limit}"
            );
        }
    }
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_walk_with_filter_and_without_the_sort_key_in_fields() {
    let env = Env::new().await;
    seed(&env).await;
    let filter = enc(&json!({"grp": {"_eq": "a"}}).to_string());
    let extra = format!("&filter={filter}");
    let all = unpaged(&env.admin, "-n", &extra).await;
    assert_eq!(all.len(), 12);
    let (walked, _) = walk_rest(&env.admin, "-n", &extra, 5).await;
    assert_eq!(walked, all);

    // `fields=title` omits the sort key `n`; the cursor still works and the
    // key does not leak into the rows.
    let mut after: Option<String> = None;
    let mut seen = 0;
    loop {
        let mut uri = "/items/ev?limit=4&meta=next_cursor&fields=title&sort=-n,title".to_string();
        if let Some(a) = &after {
            uri.push_str(&format!("&after={}", enc(a)));
        }
        let (s, b) = env.admin.get(&uri).await;
        assert_eq!(s, StatusCode::OK, "{b}");
        for r in b["data"].as_array().unwrap() {
            assert_eq!(r.as_object().unwrap().len(), 1, "only title: {r}");
            seen += 1;
        }
        match b["meta"]["next_cursor"].as_str() {
            Some(c) => after = Some(c.to_string()),
            None => break,
        }
    }
    assert_eq!(seen, 23);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_insert_between_pages_does_not_repeat_or_skip_older_rows() {
    let env = Env::new().await;
    seed(&env).await;
    let (s, b) = env
        .admin
        .get("/items/ev?limit=10&meta=next_cursor&fields=id,title&sort=title")
        .await;
    assert_eq!(s, StatusCode::OK);
    let first = ids_of(&b);
    let cursor = b["meta"]["next_cursor"].as_str().unwrap().to_string();
    // a row that sorts before everything already seen
    env.admin
        .post("/items/ev", json!({"title": "000-new"}))
        .await;
    let (s, b) = env
        .admin
        .get(&format!(
            "/items/ev?limit=100&fields=id,title&sort=title&after={}",
            enc(&cursor)
        ))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let rest = ids_of(&b);
    assert_eq!(
        rest.len(),
        13,
        "the 13 rows after the cursor, none repeated"
    );
    assert!(rest.iter().all(|id| !first.contains(id)));
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_meta_and_cursor_errors() {
    let env = Env::new().await;
    seed(&env).await;
    let c = &env.admin;

    // no cursor requested: no meta; last page has a null cursor
    let (_, b) = c.get("/items/ev?limit=3").await;
    assert!(b.get("meta").is_none(), "{b}");
    let (_, b) = c.get("/items/ev?limit=100&meta=next_cursor").await;
    assert_eq!(b["meta"]["next_cursor"], Value::Null);
    assert!(b["meta"].get("total_count").is_none());
    // both
    let (_, b) = c
        .get("/items/ev?limit=3&meta=total_count,next_cursor&sort=n")
        .await;
    assert_eq!(b["meta"]["total_count"], 23);
    assert!(b["meta"]["next_cursor"].is_string());
    // meta=* is still total_count only
    let (_, b) = c.get("/items/ev?limit=3&meta=*").await;
    assert_eq!(b["meta"]["total_count"], 23);
    assert!(b["meta"].get("next_cursor").is_none());

    let (_, b) = c.get("/items/ev?limit=3&meta=next_cursor&sort=n").await;
    let cur = b["meta"]["next_cursor"].as_str().unwrap().to_string();

    // a cursor belongs to its sort order
    for (uri, why) in [
        (
            format!("/items/ev?sort=-n&after={}", enc(&cur)),
            "other sort",
        ),
        (format!("/items/ev?after={}", enc(&cur)), "default sort"),
        (
            format!("/items/ev?sort=n&offset=3&after={}", enc(&cur)),
            "offset",
        ),
        ("/items/ev?sort=n&after=%21%21%21".to_string(), "not base64"),
        (
            format!("/items/ev?sort=n&after={}", enc("eyJvIjpbXX0")),
            "wrong shape",
        ),
        ("/items/ev?meta=bogus".to_string(), "bad meta"),
    ] {
        let (s, b) = c.get(&uri).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{why}: {b}");
    }
    // an empty `after` is the first page
    let (s, _) = c.get("/items/ev?after=").await;
    assert_eq!(s, StatusCode::OK);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_keyset_respects_row_filters_and_field_permissions() {
    let env = Env::new().await;
    seed(&env).await;
    let role = env.role("reader").await;
    env.permissions(
        &role,
        json!([{
            "collection": "ev", "action": "read",
            "fields": ["id", "title", "n", "grp"],
            "filter": {"grp": {"_eq": "b"}},
        }]),
    )
    .await;
    let (_, user) = env.user("reader", Some(&role)).await;

    let all = unpaged(&user, "-n,title", "").await;
    assert_eq!(all.len(), 11, "row filter applies: only grp b");
    let (walked, pages) = walk_rest(&user, "-n,title", "", 4).await;
    assert_eq!(walked, all);
    assert_eq!(pages, 3);

    // sorting by a field the role cannot read is refused, cursor or not
    let (s, b) = user.get("/items/ev?sort=secret&meta=next_cursor").await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{b}");
    // a user's cursor cannot be used to read more rows: the row filter still applies
    let (_, b) = user
        .get("/items/ev?limit=2&meta=next_cursor&sort=title&fields=id,title,grp")
        .await;
    let cur = b["meta"]["next_cursor"].as_str().unwrap().to_string();
    let (_, b) = user
        .get(&format!(
            "/items/ev?limit=100&sort=title&fields=id,title,grp&after={}",
            enc(&cur)
        ))
        .await;
    assert!(
        b["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["grp"] == "b"),
        "{b}"
    );
    assert_eq!(b["data"].as_array().unwrap().len(), 9);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn graphql_walk_matches_rest() {
    let env = Env::new().await;
    seed(&env).await;
    let all = unpaged(&env.admin, "-n,title", "").await;
    let q = "query($after: String) { ev_list(sort: [{field: \"n\", direction: DESC}, {field: \"title\"}], \
             limit: 5, after: $after) { items { id } next_cursor total_count } }";
    let mut got = Vec::new();
    let mut after = Value::Null;
    for _ in 0..20 {
        let (s, b) = env
            .admin
            .post(
                "/graphql",
                json!({"query": q, "variables": {"after": after}}),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{b}");
        assert!(b.get("errors").is_none(), "{b}");
        let page = &b["data"]["ev_list"];
        got.extend(
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["id"].as_str().unwrap().to_string()),
        );
        assert_eq!(page["total_count"], 23);
        after = page["next_cursor"].clone();
        if after.is_null() {
            break;
        }
    }
    assert_eq!(got, all);

    // errors are typed
    let (_, b) = env
        .admin
        .post(
            "/graphql",
            json!({"query": "{ ev_list(sort: [{field: \"n\"}], offset: 2, after: \"abc\") { items { id } } }"}),
        )
        .await;
    assert_eq!(b["errors"][0]["extensions"]["code"], "invalid_value", "{b}");
    let (_, b) = env
        .admin
        .post(
            "/graphql",
            json!({"query": "{ ev_list(sort: [{field: \"n\"}], after: \"abc\") { items { id } } }"}),
        )
        .await;
    assert!(b["errors"].is_array(), "{b}");
    // without next_cursor in the selection nothing is computed
    let (_, b) = env
        .admin
        .post(
            "/graphql",
            json!({"query": "{ ev_list(limit: 2) { items { id } next_cursor } }"}),
        )
        .await;
    assert!(b["data"]["ev_list"]["next_cursor"].is_string(), "{b}");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn soap_and_rest_agree_on_every_page() {
    let env = Env::new().await;
    seed(&env).await;
    let all = unpaged(&env.admin, "-n,title", "").await;

    let mut got: Vec<String> = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..20 {
        let call = Call::List {
            collection: "ev".into(),
            args: ListArgs {
                fields: Some(vec!["id".into(), "n".into(), "title".into()]),
                sort: vec![SortSpec::desc("n"), SortSpec::asc("title")],
                limit: Some(6),
                after: after.clone(),
                next_cursor: true,
                ..Default::default()
            },
        };
        // REST, SOAP 1.1 and SOAP 1.2 must produce the same rows and cursor
        let outcome = soap_agree(&env, &call).await;
        let Outcome::Rows {
            rows, next_cursor, ..
        } = outcome
        else {
            panic!("expected rows");
        };
        got.extend(rows.iter().map(|r| r["id"].as_str().unwrap().to_string()));
        match next_cursor {
            Some(c) => after = Some(c),
            None => break,
        }
    }
    assert_eq!(got, all);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn flex_collections_say_keyset_is_not_supported() {
    let env = Env::with_flex().await;
    let (s, b) = env
        .admin
        .post(
            "/schema/collections",
            json!({"name": "fx", "mode": "flex", "fields": [{"name": "a", "type": "string"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    env.admin.post("/items/fx", json!({"a": "1"})).await;
    let (s, b) = env.admin.get("/items/fx?meta=next_cursor").await;
    assert_eq!(s, StatusCode::NOT_IMPLEMENTED, "{b}");
    // plain paging keeps working
    let (s, b) = env.admin.get("/items/fx?limit=5&meta=total_count").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["meta"]["total_count"], 1);
    env.cleanup().await;
}

// ------------------------------------------------------------------ SOAP glue

use axum::{body::Body, http::Method};
use ochna_soap::{
    SoapVersion,
    parity::{self, HttpReply, HttpRequest, Transport},
};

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

async fn soap_agree(env: &Env, call: &Call) -> Outcome {
    let snap = env.node.service.snapshot();
    let wire = Wire(env.admin.clone());
    let mut first = None;
    for v in [SoapVersion::V11, SoapVersion::V12] {
        let report = parity::run(&wire, &wire, &snap, call, v).await;
        if let Err(e) = report.compare() {
            panic!("{call:?}\n{v:?}: {e}");
        }
        first.get_or_insert(report.rest);
    }
    first.unwrap()
}
