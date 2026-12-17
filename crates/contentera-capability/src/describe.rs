//! Descriptions of the data model as one caller may see it. The *visible*
//! part (which collections, which fields) always comes from
//! [`Backend::readable_fields`](crate::Backend::readable_fields), i.e. from
//! the enforcement point; this module only renders it.

use contentera_query::{Op, check_operator_for};
use contentera_schema::{CollectionDef, CollectionMode, FieldDef, FieldType};
use serde_json::{Map, Value, json};

/// Why a flex or hybrid collection has read capabilities only: change sets
/// apply in one transaction of the main database, and these collections keep
/// items (or a part of them) in the flex database.
pub const NO_AGENT_WRITES: &str = "Change sets cannot write flex or hybrid collections yet (their items live \
partly or wholly in the flex database, outside the change set's transaction), so agents can read this collection \
but not create, update, delete or publish its items. A person writes them through the admin or the REST API.";

/// URI of the resource describing a collection.
pub fn collection_uri(name: &str) -> String {
    format!("contentera://collections/{name}")
}

/// The collection name in a `contentera://collections/{name}` URI.
pub fn parse_collection_uri(uri: &str) -> Option<&str> {
    uri.strip_prefix("contentera://collections/")
        .filter(|n| !n.is_empty() && !n.contains('/'))
}

/// System columns present on every collection (always readable).
pub const SYSTEM_FIELDS: [(&str, FieldType, &str); 3] = [
    (
        "id",
        FieldType::Uuid,
        "Primary key, assigned by the server.",
    ),
    (
        "created_at",
        FieldType::Timestamp,
        "When the item was created (RFC 3339), set by the server.",
    ),
    (
        "updated_at",
        FieldType::Timestamp,
        "When the item was last changed (RFC 3339), set by the server.",
    ),
];

/// Filter operators the query compiler accepts for a field type (derived from
/// `contentera_query::check_operator_for`, so it cannot drift from the compiler).
pub fn operators_for(ty: FieldType) -> Vec<&'static str> {
    let v = Value::Null;
    let samples: [(&str, Op); 17] = [
        ("_eq", Op::Eq(v.clone())),
        ("_neq", Op::Neq(v.clone())),
        ("_lt", Op::Lt(v.clone())),
        ("_lte", Op::Lte(v.clone())),
        ("_gt", Op::Gt(v.clone())),
        ("_gte", Op::Gte(v.clone())),
        ("_in", Op::In(vec![])),
        ("_nin", Op::Nin(vec![])),
        ("_null", Op::IsNull),
        ("_nnull", Op::NotNull),
        ("_contains", Op::Contains(v.clone())),
        ("_icontains", Op::IContains(v.clone())),
        ("_starts_with", Op::StartsWith(v.clone())),
        ("_istarts_with", Op::IStartsWith(v.clone())),
        ("_ends_with", Op::EndsWith(v.clone())),
        ("_between", Op::Between(v.clone(), v)),
        ("_empty", Op::Empty(true)),
    ];
    samples
        .into_iter()
        .filter(|(_, op)| check_operator_for("f", ty, op).is_ok())
        .map(|(n, _)| n)
        .collect()
}

fn visible<'a>(c: &'a CollectionDef, readable: &Option<Vec<String>>) -> Vec<&'a FieldDef> {
    c.fields
        .iter()
        .filter(|f| match readable {
            None => true,
            Some(list) => list.iter().any(|n| n == &f.name),
        })
        .collect()
}

fn put_annotations(
    m: &mut Map<String, Value>,
    description: &Option<String>,
    hint: &Option<String>,
) {
    if let Some(d) = description {
        m.insert("description".into(), json!(d));
    }
    if let Some(h) = hint {
        m.insert("agent_hint".into(), json!(h));
    }
}

/// Compact entry for `describe_schema`.
pub fn collection_summary(c: &CollectionDef, readable: &Option<Vec<String>>) -> Value {
    let mut m = Map::new();
    m.insert("name".into(), json!(c.name));
    put_annotations(&mut m, &c.description, &c.agent_hint);
    let fields: Vec<Value> = visible(c, readable)
        .into_iter()
        .map(|f| {
            let mut fm = Map::new();
            fm.insert("name".into(), json!(f.name));
            fm.insert("type".into(), json!(f.field_type.as_str()));
            put_annotations(&mut fm, &f.description, &f.agent_hint);
            Value::Object(fm)
        })
        .collect();
    m.insert("fields".into(), Value::Array(fields));
    m.insert("resource_uri".into(), json!(collection_uri(&c.name)));
    Value::Object(m)
}

/// Full description for `describe_collection` and the collection resource.
pub fn collection_detail(c: &CollectionDef, readable: &Option<Vec<String>>) -> Value {
    let mut m = Map::new();
    m.insert("name".into(), json!(c.name));
    put_annotations(&mut m, &c.description, &c.agent_hint);
    let mut fields: Vec<Value> = SYSTEM_FIELDS
        .iter()
        .map(|(name, ty, what)| {
            json!({
                "name": name,
                "type": ty.as_str(),
                "system": true,
                "nullable": false,
                "description": what,
                "filter_operators": operators_for(*ty),
            })
        })
        .collect();
    for f in visible(c, readable) {
        let mut fm = Map::new();
        fm.insert("name".into(), json!(f.name));
        fm.insert("type".into(), json!(f.field_type.as_str()));
        fm.insert("nullable".into(), json!(f.nullable));
        fm.insert("unique".into(), json!(f.unique));
        if f.indexed {
            fm.insert("indexed".into(), json!(true));
        }
        if let Some(d) = f
            .default
            .as_ref()
            .and_then(|d| serde_json::to_value(d).ok())
        {
            fm.insert("default".into(), d);
        }
        put_annotations(&mut fm, &f.description, &f.agent_hint);
        fm.insert(
            "filter_operators".into(),
            json!(operators_for(f.field_type)),
        );
        fields.push(Value::Object(fm));
    }
    m.insert("fields".into(), Value::Array(fields));
    // Typed relations (ADR-019): a many-to-one is written through its key
    // field `<name>_id`, a many-to-many as the list of linked ids under its
    // name. Relation values the caller may not read are not described.
    let relations: Vec<Value> = c
        .relations
        .iter()
        .filter(|r| {
            let value = r.fk_field().unwrap_or_else(|| r.name.clone());
            readable.as_ref().is_none_or(|l| l.contains(&value))
        })
        .map(|r| {
            let mut rm = Map::new();
            rm.insert("name".into(), json!(r.name));
            rm.insert("kind".into(), json!(r.kind.as_str()));
            rm.insert("target".into(), json!(r.target));
            rm.insert("on_delete".into(), json!(r.delete_rule().as_str()));
            match r.fk_field() {
                Some(fk) => {
                    rm.insert("required".into(), json!(r.required));
                    rm.insert("key_field".into(), json!(fk));
                }
                None => {
                    rm.insert("value".into(), json!("array of linked ids, in order"));
                }
            }
            put_annotations(&mut rm, &r.description, &r.agent_hint);
            Value::Object(rm)
        })
        .collect();
    if !relations.is_empty() {
        m.insert("relations".into(), Value::Array(relations));
    }
    // Declared indexes (ADR-027) whose fields the caller may read: a sort in
    // the same order is served by the index.
    let indexes: Vec<Value> = c
        .indexes
        .iter()
        .filter(|i| {
            i.fields.iter().all(|k| {
                contentera_schema::ident::is_system_column(&k.field)
                    || readable.as_ref().is_none_or(|l| l.contains(&k.field))
            })
        })
        .map(|i| json!({"name": i.name, "fields": i.fields, "unique": i.unique}))
        .collect();
    if !indexes.is_empty() {
        m.insert("indexes".into(), Value::Array(indexes));
    }
    if c.mode != CollectionMode::Typed {
        m.insert("mode".into(), json!(c.mode.as_str()));
        m.insert("agent_writes".into(), json!(NO_AGENT_WRITES));
    }
    m.insert("resource_uri".into(), json!(collection_uri(&c.name)));
    Value::Object(m)
}

/// One sentence for a resource listing.
pub fn resource_description(c: &CollectionDef) -> String {
    match &c.description {
        Some(d) => format!("Schema of the '{}' collection: {d}", c.name),
        None => format!(
            "Schema of the '{}' collection (fields, types, filter operators).",
            c.name
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operators_follow_the_compiler() {
        assert!(operators_for(FieldType::String).contains(&"_icontains"));
        assert!(!operators_for(FieldType::Boolean).contains(&"_gt"));
        assert_eq!(
            operators_for(FieldType::Json),
            vec!["_eq", "_neq", "_null", "_nnull", "_contains"]
        );
        assert!(operators_for(FieldType::Timestamp).contains(&"_between"));
    }

    #[test]
    fn uris_round_trip() {
        assert_eq!(parse_collection_uri(&collection_uri("post")), Some("post"));
        assert_eq!(parse_collection_uri("contentera://collections/"), None);
        assert_eq!(parse_collection_uri("contentera://collections/a/b"), None);
        assert_eq!(parse_collection_uri("file:///etc/passwd"), None);
    }

    #[test]
    fn only_readable_fields_are_described() {
        let c = CollectionDef::new(
            "post",
            vec![
                FieldDef::new("title", FieldType::String).with_agent_hint("short"),
                FieldDef::new("secret", FieldType::Text),
            ],
        )
        .with_description("Posts");
        let some = Some(vec!["title".to_string()]);
        let s = collection_summary(&c, &some);
        assert_eq!(s["description"], "Posts");
        assert_eq!(s["fields"].as_array().unwrap().len(), 1);
        assert_eq!(s["fields"][0]["agent_hint"], "short");
        let d = collection_detail(&c, &some);
        let names: Vec<&str> = d["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["id", "created_at", "updated_at", "title"]);
        let all = collection_detail(&c, &None);
        assert_eq!(all["fields"].as_array().unwrap().len(), 5);
    }
}
