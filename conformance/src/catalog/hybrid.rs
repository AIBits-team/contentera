//! Hybrid mode (ADR-023): the scenarios of the other groups replayed on
//! hybrid collections, and the scenarios that exist only for hybrid.
//!
//! In a *variant* every collection of the fixture is created as `hybrid` with
//! the fields named in [`FLEX_FIELDS`] stored in its flex part (the others,
//! the managed workflow fields among them, are columns), so most scenarios
//! read, filter, sort and write across both stores. REST, GraphQL and SOAP
//! must agree with each other **and** REST must still satisfy the scenario's
//! own expectations, written for a typed collection.

use serde_json::json;

use super::fixtures::articles;
use crate::scenario::*;

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// Fields kept in the flex part wherever a fixture declares them: about half
/// of `article` (text, a number, a secret and a unique key), of `thing` and
/// the body of `post`.
pub const FLEX_FIELDS: &[&str] = &[
    "body", "views", "secret", "slug", "note", "qty", "price", "meta", "code",
];

/// Groups whose scenarios are replayed on hybrid collections.
const GROUPS: [&str; 8] = [
    "list", "get", "write", "err", "perm", "schema", "workflow", "versions",
];

/// Scenarios a hybrid collection answers differently, by design (ADR-023).
const EXCLUDED: [(&str, &str); 1] = [(
    "list.sort.multi",
    "sorts by `status` (a column) then `views` (flex): a sort may not mix the two parts; \
     `hybrid.query.both_parts` checks the refusal",
)];

/// `scenario` on hybrid collections.
pub fn as_hybrid(scenario: &Scenario) -> Scenario {
    let mut s = scenario.clone();
    s.id = leak(format!("hybrid.{}", scenario.id));
    s.title = leak(format!("{} (hybrid)", scenario.title));
    s.fixture.hybrid = Some(FLEX_FIELDS);
    let fixture = s.fixture.clone();
    for step in &mut s.steps {
        if let Action::Admin(a) = &mut step.action
            && a.method == "POST"
            && a.path == "/schema/collections"
            && let Some(body) = a.body.as_mut()
        {
            fixture.shape_collection(body);
        }
    }
    s
}

pub fn variants(all: &[Scenario]) -> Vec<Scenario> {
    all.iter()
        .filter(|s| GROUPS.contains(&s.group()))
        .filter(|s| !EXCLUDED.iter().any(|(id, _)| *id == s.id))
        .map(as_hybrid)
        .collect()
}

fn hybrid_articles() -> Fixture {
    let mut f = articles();
    f.hybrid = Some(FLEX_FIELDS);
    f
}

const R: &[&str] = &["id", "title", "views", "status", "body"];

/// Scenarios that only make sense for hybrid collections.
pub fn scenarios() -> Vec<Scenario> {
    vec![
        Scenario::new(
            "hybrid.query.both_parts",
            "conditions on typed and flex fields together, sorts on either part, and the documented limits",
            hybrid_articles(),
        )
        .step(Step::op("typed and flex conditions", "admin", list("article", R).filter(json!({"status": "published", "views": {"_gte": 10}})).sort(&["title"]).count().op()).expect(Expect::Total(2)))
        .step(Step::op("a flex sort with a typed condition", "admin", list("article", R).filter(json!({"status": {"_in": ["draft", "review"]}})).sort(&["-views"]).count().op()).expect(Expect::Total(3)))
        .step(Step::op("a typed sort with a flex condition, paged", "admin", list("article", R).filter(json!({"views": {"_lt": 35}})).sort(&["title"]).limit(2).offset(1).count().op()).expect(Expect::Total(5)))
        .step(Step::op("_or inside the flex part", "admin", list("article", R).filter(json!({"_or": [{"views": 10}, {"body": {"_contains": "SOAP"}}]})).sort(&["views"]).op()).expect(Expect::Rows(2)))
        .step(Step::op("_or across the parts", "admin", list("article", R).filter(json!({"_or": [{"views": 10}, {"title": "beta"}]})).op()).fails("not_supported", 501))
        .step(Step::op("a sort mixing the parts", "admin", list("article", R).sort(&["status", "views"]).op()).fails("not_supported", 501))
        .step(Step::op("a flex-only update", "admin", update("article", "$row:gamma", R, json!({"views": 31, "body": "now with text"}))))
        .step(Step::op("a write of both parts", "admin", update("article", "$row:delta", R, json!({"title": "delta", "views": 41}))))
        .step(Step::op("bulk update by a flex filter", "admin", update_where("article", json!({"views": {"_gt": 40}}), &["id", "views"], json!({"status": "review"}))).expect(Expect::Rows(2)))
        .step(Step::op("a unique flex value", "admin", create("article", &["id"], json!({"title": "dup", "slug": "alpha"}))).fails("conflict", 409))
        .step(Step::op("every field", "admin", list("article", ALL).sort(&["views"]).count().op()).expect(Expect::Total(7))),
        Scenario::new(
            "hybrid.promote.field",
            "a flex field promoted to a column in the middle of a scenario: same answers before and after",
            hybrid_articles(),
        )
        .step(Step::op("before: sort and filter on it", "admin", list("article", R).filter(json!({"views": {"_gte": 20}})).sort(&["-views"]).count().op()).expect(Expect::Total(4)))
        .step(Step::op("before: update", "admin", update("article", "$row:alpha", R, json!({"views": 11}))))
        .step(Step::admin("a dry run changes nothing", "PATCH", "/schema/collections/article/fields/views?dry_run=true", Some(json!({"storage": "typed"}))))
        .step(Step::admin("without confirm", "PATCH", "/schema/collections/article/fields/views", Some(json!({"storage": "typed"}))).fails("confirmation_required", 409))
        .step(Step::admin("promote", "PATCH", "/schema/collections/article/fields/views?confirm=true", Some(json!({"storage": "typed"}))))
        .step(Step::op("after: sort and filter on it", "admin", list("article", R).filter(json!({"views": {"_gte": 20}})).sort(&["-views"]).count().op()).expect(Expect::Total(4)))
        .step(Step::op("after: the update is there", "admin", get("article", "$row:alpha", R)))
        .step(Step::op("after: now it combines with typed fields in _or", "admin", list("article", R).filter(json!({"_or": [{"views": 11}, {"title": "beta"}]})).sort(&["views"]).op()).expect(Expect::Rows(2)))
        .step(Step::op("after: the default still applies", "admin", create("article", R, json!({"title": "new"}))))
        .step(Step::op("after: every field", "admin", list("article", ALL).sort(&["views"]).count().op()).expect(Expect::Total(8))),
    ]
}
