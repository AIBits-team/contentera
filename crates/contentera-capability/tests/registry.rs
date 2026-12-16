//! The registry against an in-memory host: catalogue, search, and the steps
//! of `invoke` (lookup, argument check, budget hook, proposal routing).

use std::sync::{Arc, Mutex};

use contentera_auth::Accountability;
use contentera_capability::{
    CapabilityRegistry, Effect, Filters, Host, Limits, ReadParams, Reads, ToolError,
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
}

#[async_trait::async_trait]
impl Reads for FakeHost {
    fn snapshot(&self) -> Arc<SchemaSnapshot> {
        Arc::new(SchemaSnapshot::new(
            3,
            [CollectionDef::new(
                "article",
                vec![FieldDef::new("title", FieldType::String)],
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
    let hits = reg.find(&who, "search items", &Filters::default());
    assert_eq!(hits[0].name, "items.search");
    let writes = reg.find(
        &who,
        "",
        &Filters {
            effect: Some(Effect::Propose),
            ..Default::default()
        },
    );
    assert_eq!(writes.len(), 1);
    assert!(writes[0].may_need_approval);
    let none = reg.find(&who, "zebra", &Filters::default());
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
