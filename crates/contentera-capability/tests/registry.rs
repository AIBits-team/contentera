//! The registry against an in-memory host: catalogue, search, and the steps
//! of `invoke` (lookup, argument check, budget hook, proposal routing).

use std::sync::{Arc, Mutex};

use contentera_auth::{Accountability, Action, CapabilityScope};
use contentera_capability::{
    Access, CapabilityRegistry, Effect, Filters, Host, InvokeRecord, Limits, ReadParams, Reads,
    ToolError,
};
use contentera_changeset::ChangeOp;
use contentera_query::Output;
use contentera_schema::{CollectionDef, FieldDef, FieldType, SchemaSnapshot};
use serde_json::{Map, Value, json};
use uuid::Uuid;

#[derive(Default)]
struct FakeHost {
    calls: Mutex<Vec<String>>,
    proposed: Mutex<Vec<ChangeOp>>,
    scope: Mutex<Option<CapabilityScope>>,
    records: Mutex<Vec<InvokeRecord>>,
}

#[async_trait::async_trait]
impl Reads for FakeHost {
    fn snapshot(&self) -> Arc<SchemaSnapshot> {
        Arc::new(SchemaSnapshot::new(
            3,
            [CollectionDef::new(
                "article",
                vec![
                    FieldDef::new("title", FieldType::String),
                    FieldDef::new("notes", FieldType::Text),
                ],
            )],
        ))
    }

    async fn readable_fields(
        &self,
        who: &Accountability,
        _collection: &str,
    ) -> Result<Option<Vec<String>>, ToolError> {
        if who.is_anonymous() {
            return Err(ToolError::new(401, "unauthenticated", "no"));
        }
        Ok(None)
    }

    /// Administrators may do everything; others may read `title` only.
    fn access(&self, who: &Accountability, _collection: &str, action: Action) -> Access {
        match (who.is_effective_admin(), action) {
            (true, _) => Access::all(),
            (false, Action::Read) => Access::Allowed {
                fields: Some(vec!["title".into()]),
                presets: vec![],
            },
            _ => Access::Denied,
        }
    }

    async fn read(
        &self,
        _who: &Accountability,
        _collection: &str,
        p: ReadParams,
    ) -> Result<Output, ToolError> {
        let mut row = Map::new();
        row.insert("title".into(), json!("x".repeat(50)));
        Ok(Output {
            rows: vec![row; p.limit.unwrap_or(1) as usize],
            total_count: Some(7),
        })
    }
}

#[async_trait::async_trait]
impl Host for FakeHost {
    async fn before_tool(&self, _who: &Accountability, tool: &str) -> Result<(), ToolError> {
        self.calls.lock().unwrap().push(tool.to_string());
        Ok(())
    }

    async fn propose(
        &self,
        _who: &Accountability,
        title: String,
        _reason: String,
        ops: Vec<ChangeOp>,
    ) -> Result<Value, ToolError> {
        self.proposed.lock().unwrap().extend(ops);
        Ok(json!({"id": Uuid::nil(), "title": title, "status": "proposed"}))
    }

    async fn capability_scope(
        &self,
        _who: &Accountability,
    ) -> Result<Option<CapabilityScope>, ToolError> {
        Ok(self.scope.lock().unwrap().clone())
    }

    async fn record_invoke(&self, _who: &Accountability, entry: InvokeRecord) {
        self.records.lock().unwrap().push(entry);
    }
}

fn admin() -> Accountability {
    Accountability::user(Uuid::new_v4(), Some(Uuid::new_v4()), true, true)
}

fn registry() -> (Arc<FakeHost>, CapabilityRegistry) {
    let host = Arc::new(FakeHost::default());
    let reg = CapabilityRegistry::with_core(host.clone(), Limits::default());
    (host, reg)
}

#[tokio::test]
async fn catalogue_and_search() {
    let (_, reg) = registry();
    let who = admin();
    let cat = reg.catalogue(&who);
    assert_eq!(cat.version, 3);
    assert!(Arc::ptr_eq(&cat, &reg.catalogue(&who)), "cached");
    for n in [
        "schema.describe",
        "schema.collection.describe",
        "items.search",
        "items.get",
        "items.count",
        "change_sets.create",
        "change_sets.get",
        "change_sets.list",
    ] {
        assert!(cat.get(n).is_some(), "{n}");
    }
    let hits = reg
        .find(&who, "search items", &Filters::default())
        .await
        .unwrap();
    assert_eq!(hits[0].name, "items.search");
    let writes = reg
        .find(
            &who,
            "",
            &Filters {
                effect: Some(Effect::Propose),
                collection: Some("article".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let names: Vec<&str> = writes.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "items.article.create",
            "items.article.delete",
            "items.article.restore_version",
            "items.article.update"
        ]
    );
    assert!(writes[0].may_need_approval);
    let none = reg.find(&who, "zebra", &Filters::default()).await.unwrap();
    assert!(none.is_empty());
}

#[tokio::test]
async fn invoke_checks_arguments_counts_and_routes_proposals() {
    let (host, reg) = registry();
    let who = admin();
    let e = reg.invoke(&who, "items.nope", json!({})).await.unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = reg
        .invoke(&who, "items.count", json!({"collection": 1}))
        .await
        .unwrap_err();
    assert_eq!(e.code, "invalid_arguments");
    assert!(
        host.calls.lock().unwrap().is_empty(),
        "refused before the budget"
    );

    let v = reg
        .invoke(&who, "items.count", json!({"collection": "article"}))
        .await
        .unwrap();
    assert_eq!(v["count"], 7);
    assert_eq!(*host.calls.lock().unwrap(), vec!["items.count"]);

    let v = reg
        .invoke(
            &who,
            "change_sets.create",
            json!({"title": "t", "ops": [{"kind": "item_create", "collection": "article", "data": {"title": "a"}}]}),
        )
        .await
        .unwrap();
    assert_eq!(v["status"], "proposed");
    assert_eq!(host.proposed.lock().unwrap().len(), 1);
    let e = reg
        .invoke(
            &who,
            "change_sets.create",
            json!({"title": "t", "ops": [{"kind": "upsert"}]}),
        )
        .await
        .unwrap_err();
    assert_eq!(e.details, Some(json!({"op": 0})));
}

#[tokio::test]
async fn results_are_limited() {
    let host = Arc::new(FakeHost::default());
    let reg = CapabilityRegistry::with_core(
        host,
        Limits {
            max_result_bytes: 2048,
            max_value_chars: 10,
        },
    );
    let v = reg
        .invoke(
            &admin(),
            "items.search",
            json!({"collection": "article", "limit": 100}),
        )
        .await
        .unwrap();
    assert_eq!(v["truncated"], true);
    assert!(v["items"].as_array().unwrap().len() < 100);
    let e = reg
        .invoke(
            &Accountability::anonymous(),
            "schema.collection.describe",
            json!({"collection": "article"}),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "unauthenticated");
}

fn user() -> Accountability {
    Accountability::user(Uuid::new_v4(), Some(Uuid::new_v4()), false, true)
}

#[tokio::test]
async fn derived_item_capabilities_propose_change_sets() {
    let (host, reg) = registry();
    let who = admin();
    let spec = reg
        .catalogue(&who)
        .get("items.article.create")
        .cloned()
        .unwrap();
    assert_eq!(spec.effect, Effect::Propose);
    assert_eq!(spec.collection.as_deref(), Some("article"));
    let v = reg
        .invoke(
            &who,
            "items.article.create",
            json!({"data": {"title": "Hello"}, "draft": true}),
        )
        .await
        .unwrap();
    assert_eq!(v["status"], "proposed");
    let ops = host.proposed.lock().unwrap().clone();
    assert!(matches!(
        &ops[0],
        ChangeOp::ItemCreate { collection, draft: true, data } if collection == "article" && data["title"] == "Hello"
    ));
    // An unknown field is refused before anything runs.
    let e = reg
        .invoke(&who, "items.article.create", json!({"data": {"nope": 1}}))
        .await
        .unwrap_err();
    assert_eq!(e.code, "invalid_arguments");
    // One activity entry per call that got past the argument check.
    let rec = host.records.lock().unwrap().clone();
    assert_eq!(rec.len(), 1);
    assert_eq!(rec[0].capability, "items.article.create");
    assert_eq!(rec[0].outcome, "change_set");
    assert_eq!(rec[0].change_set, Some(Uuid::nil()));
    assert_eq!(rec[0].catalogue_version, 3);
    assert!(!rec[0].read_only);

    // Derived reads fill in the collection.
    let v = reg
        .invoke(&who, "items.article.count", json!({}))
        .await
        .unwrap();
    assert_eq!(v["count"], 7);

    // Schema writes are proposals too.
    reg.invoke(
        &who,
        "schema.field.add",
        json!({"collection": "article", "field": {"name": "views", "type": "integer"}, "title": "views"}),
    )
    .await
    .unwrap();
    assert!(matches!(
        host.proposed.lock().unwrap().last(),
        Some(ChangeOp::Schema(_))
    ));
}

#[tokio::test]
async fn the_catalogue_is_tailored_to_the_role() {
    let (_, reg) = registry();
    let cat = reg.catalogue(&user());
    // Read-only role: no writes of article, no schema writes.
    for hidden in [
        "items.article.create",
        "items.article.update",
        "items.article.delete",
        "schema.field.add",
    ] {
        assert!(cat.get(hidden).is_none(), "{hidden}");
    }
    let search = cat.get("items.article.search").unwrap();
    let fields = &search.input_schema["properties"]["fields"]["items"]["enum"];
    assert!(fields.as_array().unwrap().contains(&json!("title")));
    assert!(!fields.as_array().unwrap().contains(&json!("notes")));
    assert!(search.description.contains("title (string"));
    assert!(!search.description.contains("notes"));
    // A hidden capability and an unknown one look the same.
    let e = reg
        .invoke(&user(), "items.article.create", json!({"data": {}}))
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[tokio::test]
async fn a_capability_scope_narrows_the_catalogue() {
    let (host, reg) = registry();
    *host.scope.lock().unwrap() = Some(CapabilityScope {
        allow: vec!["items.article.*".into()],
        deny: vec!["items.*.delete".into()],
    });
    let who = admin();
    let hits = reg.find(&who, "", &Filters::default()).await.unwrap();
    let names: Vec<&str> = hits.iter().map(|h| h.name.as_str()).collect();
    assert!(names.contains(&"items.article.create"));
    assert!(!names.contains(&"items.article.delete"));
    assert!(!names.contains(&"schema.describe"));
    let e = reg
        .invoke(&who, "items.article.delete", json!({"id": Uuid::nil()}))
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_found");
    let (found, unknown) = reg
        .describe(
            &who,
            &["items.article.get".into(), "schema.describe".into()],
        )
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(unknown, ["schema.describe"]);
}
