//! JSON Schemas derived from field definitions (ADR-020).

use contentera_schema::{
    CollectionDef, FieldDef, FieldType, SchemaSnapshot, WorkflowMode, field::STRING_MAX_CHARS,
    relation, workflow,
};
use serde_json::{Map, Value, json};

use crate::{Access, describe};

/// The JSON Schema of one field's value.
pub fn field_schema(f: &FieldDef) -> Value {
    let mut s = match f.field_type {
        FieldType::String => json!({"type": "string", "maxLength": STRING_MAX_CHARS}),
        FieldType::Text => json!({"type": "string"}),
        FieldType::Integer | FieldType::Bigint => json!({"type": "integer"}),
        FieldType::Boolean => json!({"type": "boolean"}),
        // A string keeps every digit (no float rounding).
        FieldType::Decimal => json!({"type": "string", "pattern": "^-?[0-9]+(\\.[0-9]+)?$"}),
        FieldType::Timestamp => json!({"type": "string", "format": "date-time"}),
        FieldType::Uuid => json!({"type": "string", "format": "uuid"}),
        FieldType::Json => json!({}),
    };
    if f.nullable && f.field_type != FieldType::Json {
        let t = s["type"].clone();
        s["type"] = json!([t, "null"]);
    }
    let mut text = Vec::new();
    if let Some(d) = &f.description {
        text.push(d.clone());
    }
    if let Some(h) = &f.agent_hint {
        text.push(format!("Hint: {h}"));
    }
    if let Some(d) = &f.default {
        text.push(format!(
            "Default: {}.",
            serde_json::to_string(d).unwrap_or_default()
        ));
    }
    if !text.is_empty() {
        s["description"] = json!(text.join(" "));
    }
    s
}

/// The fields of `c` an agent may write at all (no workflow-managed ones).
pub fn writable_fields(c: &CollectionDef) -> impl Iterator<Item = &FieldDef> {
    c.fields
        .iter()
        .filter(|f| c.workflow == WorkflowMode::None || !workflow::is_managed(&f.name))
}

/// One relation an item of a collection can be read through (ADR-019): its
/// own typed relations and the inverses of relations that target it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationPath {
    /// The name used in `expand`, in dotted `fields` and in filter paths.
    pub name: String,
    /// For people and models: `many_to_one -> person`.
    pub what: String,
}

/// The relations of `c` (own ones first, then inverses), by name.
pub fn relation_paths(snap: &SchemaSnapshot, c: &CollectionDef) -> Vec<RelationPath> {
    let mut out: Vec<RelationPath> = c
        .relations
        .iter()
        .map(|r| RelationPath {
            name: r.name.clone(),
            what: match r.fk_field() {
                Some(fk) => format!("many_to_one -> {}, key field {fk}", r.target),
                None => format!("many_to_many -> {}, list of ids", r.target),
            },
        })
        .collect();
    let mut inverses: Vec<RelationPath> = relation::incoming(snap, &c.name)
        .into_iter()
        .filter_map(|i| {
            let inv = i.relation.inverse.clone()?;
            let kind = if i.relation.is_many_to_one() {
                "one_to_many"
            } else {
                "many_to_many"
            };
            Some(RelationPath {
                name: inv,
                what: format!("{kind} <- {}.{}, read only", i.source, i.relation.name),
            })
        })
        .collect();
    inverses.sort_by(|a, b| a.name.cmp(&b.name));
    out.extend(inverses);
    out
}

/// One sentence listing the relations of a collection, for descriptions.
pub fn relations_sentence(paths: &[RelationPath]) -> String {
    if paths.is_empty() {
        return String::new();
    }
    let list: Vec<String> = paths
        .iter()
        .map(|p| format!("{} ({})", p.name, p.what))
        .collect();
    format!(" Relations: {}.", list.join("; "))
}

/// A path through relations: `author.name`, `author.articles`.
const PATH_PATTERN: &str = "^[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*)+$";
/// A relation name or a dotted path of them.
const EXPAND_PATTERN: &str = "^[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*)*$";

/// The `fields` argument of a derived read: the collection's own field
/// names, plus, when it has relations, dotted paths that select fields of
/// related items (`author.name`, which also embeds `author`).
pub fn fields_schema(plain: Vec<Value>, paths: &[RelationPath]) -> Value {
    if paths.is_empty() {
        return json!({"type": "array", "items": {"type": "string", "enum": plain},
            "description": "Fields to return; omit for every field you may read."});
    }
    json!({
        "type": "array",
        "items": {"anyOf": [
            {"type": "string", "enum": plain},
            {"type": "string", "pattern": PATH_PATTERN}
        ]},
        "description": "Fields to return; omit for every field you may read. A dotted path through a relation \
                        selects fields of the related items and embeds them (author.name, author.articles.title)."
    })
}

/// The plain field names of a `fields` schema (to narrow them per caller).
pub fn plain_fields_mut(fields: &mut Value) -> Option<&mut Vec<Value>> {
    let items = fields.get_mut("items")?;
    let plain = match items.pointer("/anyOf/0") {
        Some(_) => items.pointer_mut("/anyOf/0")?,
        None => items,
    };
    plain.get_mut("enum")?.as_array_mut()
}

/// The `expand` argument of a derived read.
pub fn expand_schema(paths: &[RelationPath]) -> Value {
    json!({
        "type": "array",
        "items": {"type": "string", "pattern": EXPAND_PATTERN},
        "maxItems": 32,
        "description": format!(
            "Related items to embed, by relation name or dotted path (author, tags, author.articles; at most 3 \
             relations deep unless the server allows more). A many_to_one becomes the item or null, a list relation \
             the array of items. The related collection's permissions apply.{}",
            relations_sentence(paths)
        )
    })
}

/// The object schema of an item's data: every writable field, those without
/// a default and not nullable required when `full`. A many-to-one relation
/// is written through its key field, a many-to-many as the list of linked
/// ids under its name (ADR-019).
pub fn data_schema(c: &CollectionDef, full: bool) -> Value {
    let mut props = Map::new();
    let mut required = Vec::new();
    for f in writable_fields(c) {
        let mut s = field_schema(f);
        if let Some(r) = relation::managing_relation(c, &f.name) {
            let note = format!(
                "Id of a '{}' item you may read (relation '{}').",
                r.target, r.name
            );
            let text = match s["description"].as_str() {
                Some(d) if d.contains(&note) => d.to_string(),
                Some(d) => format!("{d} {note}"),
                None => note,
            };
            s["description"] = json!(text);
        }
        props.insert(f.name.clone(), s);
        if full && !f.nullable && f.default.is_none() {
            required.push(f.name.clone());
        }
    }
    for r in c.relations.iter().filter(|r| r.is_many_to_many()) {
        let mut text = format!(
            "Ids of linked '{}' items you may read, in order (relation '{}'). On update the list replaces \
             the current links.",
            r.target, r.name
        );
        if let Some(d) = &r.description {
            text = format!("{d} {text}");
        }
        if let Some(h) = &r.agent_hint {
            text.push_str(&format!(" Hint: {h}"));
        }
        props.insert(
            r.name.clone(),
            json!({
                "type": "array",
                "items": {"type": "string", "format": "uuid"},
                "uniqueItems": true,
                "description": text
            }),
        );
    }
    json!({
        "type": "object",
        "properties": props,
        "required": required,
        "additionalProperties": false,
        "description": "Field values of the item."
    })
}

/// One line per field for read descriptions: name, type, filter operators;
/// a many-to-many relation is an id list.
pub fn field_lines(c: &CollectionDef, access: &Access) -> String {
    c.fields
        .iter()
        .filter(|f| access.allows(&f.name))
        .map(|f| {
            format!(
                "{} ({}: {})",
                f.name,
                f.field_type.as_str(),
                describe::operators_for(f.field_type).join(" ")
            )
        })
        .chain(
            c.relations
                .iter()
                .filter(|r| r.is_many_to_many() && access.allows(&r.name))
                .map(|r| format!("{} (ids of {})", r.name, r.target)),
        )
        .collect::<Vec<_>>()
        .join("; ")
}

/// Drop the properties `access` does not allow from a data schema.
pub fn narrow_data(schema: &mut Value, access: &Access) {
    if let Some(props) = schema["properties"].as_object_mut() {
        props.retain(|k, _| access.allows(k));
    }
    let keep: Vec<String> = schema["properties"]
        .as_object()
        .map(|p| p.keys().cloned().collect())
        .unwrap_or_default();
    if let Some(req) = schema["required"].as_array_mut() {
        req.retain(|r| r.as_str().is_some_and(|r| keep.iter().any(|k| k == r)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_map_to_json_schema() {
        let f = FieldDef::new("price", FieldType::Decimal).with_agent_hint("in EUR");
        let s = field_schema(&f);
        assert_eq!(s["type"], json!(["string", "null"]));
        assert!(s["description"].as_str().unwrap().contains("in EUR"));
        let mut t = FieldDef::new("title", FieldType::String);
        t.nullable = false;
        assert_eq!(field_schema(&t)["maxLength"], STRING_MAX_CHARS);
        let c = CollectionDef::new("a", vec![t, f]);
        let d = data_schema(&c, true);
        assert_eq!(d["required"], json!(["title"]));
        assert_eq!(data_schema(&c, false)["required"], json!([]));
        let mut d2 = d.clone();
        narrow_data(
            &mut d2,
            &Access::Allowed {
                fields: Some(vec!["price".into()]),
                presets: vec![],
            },
        );
        assert_eq!(d2["required"], json!([]));
        assert!(d2["properties"].get("title").is_none());
    }
}
