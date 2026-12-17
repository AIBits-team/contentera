//! Typed relations (ADR-019), including B2 list filters.
use crate::scenario::*;
use serde_json::{Value, json};

const A: &str = "$row:a";
const LINKS: &[&str] = &["author_id", "tags"];
const GHOST: &str = "00000000-0000-4000-8000-00000000ffff";

fn fixture() -> Fixture {
    Fixture::new()
        .collection("authors",json!([{"name":"name","type":"string"}]))
        .collection("tags",json!([{"name":"label","type":"string"}]))
        .related_collection("articles",json!([{"name":"title","type":"string"}]),Some(json!([
            {"name":"author","kind":"many_to_one","target":"authors","on_delete":"restrict","inverse":"articles"},
            {"name":"editor","kind":"many_to_one","target":"authors","on_delete":"set_null"},
            {"name":"tags","kind":"many_to_many","target":"tags"}
        ])))
        .related_collection("comments",json!([{"name":"body","type":"string"}]),Some(json!([
            {"name":"article","kind":"many_to_one","target":"articles","on_delete":"cascade"}
        ])))
        .row("ada","authors",json!({"name":"Ada"}))
        .row("bob","authors",json!({"name":"Bob"}))
        .row("ed","authors",json!({"name":"Ed"}))
        .row("x","tags",json!({"label":"X"}))
        .row("y","tags",json!({"label":"Y"}))
        .row("z","tags",json!({"label":"Z"}))
        .row("a","articles",json!({"title":"A","author_id":"$row:ada","editor_id":"$row:ed"}))
        .row("b","articles",json!({"title":"B","author_id":"$row:bob"}))
        .row("c","articles",json!({"title":"C","author_id":"$row:bob"}))
        .row("d","articles",json!({"title":"D"}))
        .row("one","comments",json!({"body":"1","article_id":A}))
        .row("two","comments",json!({"body":"2","article_id":A}))
        .row("three","comments",json!({"body":"3","article_id":"$row:b"}))
        .row("four","comments",json!({"body":"4","article_id":"$row:c"}))
        .row("five","comments",json!({"body":"5","article_id":"$row:d"}))
}

fn op(label: &'static str, action: Op) -> Step {
    Step::op(label, "admin", action)
}
fn linked(id: &'static str, title: &'static str) -> Scenario {
    // Seed the junction through each protocol, in deliberately reversed order.
    Scenario::new(id, title, fixture()).step(
        op(
            "link",
            update("articles", A, LINKS, json!({"tags":["$row:y","$row:x"]})),
        )
        .expect(Expect::Data(original())),
    )
}
fn original() -> Value {
    json!({"author_id":"$row:ada","tags":["$row:y","$row:x"]})
}
fn expand(label: &'static str, who: &'static str, c: &str, id: &str, path: &str) -> Step {
    Step::op(label, who, get(c, id, &[path]))
        .soap_typed("SOAP expand is B2/later (ADR-019 section 7 excludes SOAP traversal)")
}

fn references() -> Scenario {
    let mut s = linked(
        "relations.references",
        "unknown references reject the entire write",
    );
    for (field, relation, target, value) in [
        ("author_id", "author", "authors", json!(GHOST)),
        ("tags", "tags", "tags", json!(["$row:z", GHOST])),
    ] {
        let data = json!({"title":"bad",field:value});
        let expected =
            Expect::InvalidReference(json!({"field":field,"relation":relation,"target":target}));
        s = s
            .step(
                op("bad create", create("articles", LINKS, data.clone())).expect(expected.clone()),
            )
            .step(op("no insert", list("articles", &["id"]).op()).expect(Expect::Rows(4)))
            .step(op("bad update", update("articles", A, LINKS, data)).expect(expected))
            .step(
                op(
                    "unchanged",
                    get("articles", A, &["title", "author_id", "tags"]),
                )
                .expect(Expect::Data(
                    json!({"title":"A","author_id":"$row:ada","tags":["$row:y","$row:x"]}),
                )),
            );
    }
    s
}

fn invalid() -> Scenario {
    let mut s = linked(
        "relations.values",
        "invalid link lists leave the original links intact",
    );
    let long: Vec<_> = (0..1001)
        .map(|n| format!("00000000-0000-4000-8000-{n:012x}"))
        .collect();
    for (label, value) in [
        ("null", Value::Null),
        ("duplicate", json!(["$row:x", "$row:x"])),
        ("too many", json!(long)),
    ] {
        s = s
            .step(
                op(label, update("articles", A, LINKS, json!({"tags":value})))
                    .fails("invalid_value", 400),
            )
            .step(op("unchanged", get("articles", A, LINKS)).expect(Expect::Data(original())));
    }
    s
}

const NO_LIST_FILTER: &str = "SOAP cFilter has no IdList operators (ADR-019 section 7)";
pub fn scenarios() -> Vec<Scenario> {
    let changed = json!({"author_id":"$row:bob","tags":["$row:z","$row:x"]});
    let path = "/schema/collections/articles/relations";
    vec![
        linked("relations.read", "foreign key, ordered links and no links")
            .step(op("linked", get("articles", A, LINKS)).expect(Expect::Data(original())))
            .step(
                op("empty", get("articles", "$row:b", LINKS))
                    .expect(Expect::Data(json!({"author_id":"$row:bob","tags":[]}))),
            ),
        linked("relations.write", "create and replace the whole link list")
            .step(
                op(
                    "create",
                    create(
                        "articles",
                        LINKS,
                        json!({"title":"E","author_id":"$row:ada","tags":["$row:y","$row:x"]}),
                    ),
                )
                .expect(Expect::Data(original())),
            )
            .step(
                op("update", update("articles", A, LINKS, changed.clone()))
                    .expect(Expect::Data(changed.clone())),
            )
            .step(op("read back", get("articles", A, LINKS)).expect(Expect::Data(changed))),
        references(),
        invalid(),
        Scenario::new(
            "relations.delete",
            "restrict, set null and cascade",
            fixture(),
        )
        .step(op("restrict", delete("authors", "$row:ada")).fails("relation_restricted", 409))
        .step(
            op("still present", get("authors", "$row:ada", &["name"]))
                .expect(Expect::Data(json!({"name":"Ada"}))),
        )
        .step(op("set null", delete("authors", "$row:ed")))
        .step(
            op("cleared", get("articles", A, &["editor_id", "author_id"])).expect(Expect::Data(
                json!({"editor_id":null,"author_id":"$row:ada"}),
            )),
        )
        .step(op("cascade", delete("articles", A)))
        .step(op("gone", get("articles", A, &["id"])).expect(Expect::Null))
        .step(
            op(
                "remaining comments",
                list("comments", &["body"]).sort(&["body"]).op(),
            )
            .expect(Expect::Data(
                json!([{"body":"3"},{"body":"4"},{"body":"5"}]),
            )),
        ),
        linked(
            "relations.expand",
            "one level of forward, inverse and ordered many-to-many relations",
        )
        .step(
            expand("forward", "admin", "articles", A, "author.name")
                .expect(Expect::Data(json!({"author":{"name":"Ada"}}))),
        )
        .step(
            expand("inverse", "admin", "authors", "$row:ada", "articles.title")
                .expect(Expect::Data(json!({"articles":[{"title":"A"}]}))),
        )
        .step(
            expand("many", "admin", "articles", A, "tags.label")
                .expect(Expect::Data(json!({"tags":[{"label":"Y"},{"label":"X"}]}))),
        ),
        linked(
            "relations.query",
            "link membership and emptiness filters, unsupported sort",
        )
        .step(
            op(
                "contains",
                list("articles", &["title"])
                    .filter(json!({"tags":{"_contains":"$row:x"}}))
                    .op(),
            )
            .expect(Expect::Data(json!([{"title":"A"}]))).diverges(&Proto::SOAP,Alt::Err("unknown_field",422),NO_LIST_FILTER),
        )
        .step(
            op(
                "empty",
                list("articles", &["title"])
                    .filter(json!({"tags":{"_empty":true}}))
                    .op(),
            )
            .expect(Expect::Rows(3)).diverges(&Proto::SOAP,Alt::Err("unknown_field",422),NO_LIST_FILTER),
        )
        .step(
            op("sort", list("articles", &["title"]).sort(&["tags"]).op())
                .fails("not_supported", 501).diverges(&[Proto::GraphQl],Alt::Err("invalid_request",400),"GraphQL SortField excludes link lists and rejects the sort during input validation"),
        ),
        Scenario::new(
            "relations.permissions",
            "author id is visible but the author is forbidden",
            fixture()
                .role("reader", json!([{"collection":"articles","action":"read"}]))
                .user("reader", Some("reader")),
        )
        .step(
            Step::op("id", "reader", get("articles", A, &["author_id"]))
                .expect(Expect::Data(json!({"author_id":"$row:ada"}))),
        )
        .step(expand("denied", "reader", "articles", A, "author.name").fails("forbidden", 403)),
        Scenario::new(
            "relations.schema",
            "add, edit metadata and drop on populated data, protect targets",
            fixture(),
        )
        .step(Step::admin(
            "add",
            "POST",
            path,
            Some(json!({"name":"reviewer","kind":"many_to_one","target":"authors","inverse":"assignments"})),
        ))
        .step(
            op("existing row", get("articles", A, &["reviewer_id"]))
                .expect(Expect::Data(json!({"reviewer_id":null}))),
        )
        .step(op("assign reviewer",update("articles",A,&["reviewer_id"],json!({"reviewer_id":"$row:ed"}))))
        .step(Step::admin(
            "metadata",
            "PATCH",
            format!("{path}/reviewer"),
            Some(json!({"inverse":"reviews","description":"Reviewed by"})),
        ))
        .step(expand("renamed inverse","admin","authors","$row:ed","reviews.title").expect(Expect::Data(json!({"reviews":[{"title":"A"}]}))))
        .step(Step::admin(
            "drop",
            "DELETE",
            format!("{path}/reviewer"),
            None,
        ))
        .step(op("retained uuid",get("articles",A,&["reviewer_id"])).expect(Expect::Data(json!({"reviewer_id":"$row:ed"}))))
        .step(
            Step::admin(
                "protect",
                "DELETE",
                "/schema/collections/authors?confirm=true",
                None,
            )
            .fails("conflict", 409),
        ),
    ]
}
