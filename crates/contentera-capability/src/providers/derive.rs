//! JSON Schemas derived from field definitions (ADR-020).

use contentera_schema::{
    CollectionDef, FieldDef, FieldType, WorkflowMode, field::STRING_MAX_CHARS, workflow,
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

/// The object schema of an item's data: every writable field, those without
/// a default and not nullable required when `full`.
pub fn data_schema(c: &CollectionDef, full: bool) -> Value {
    let mut props = Map::new();
    let mut required = Vec::new();
    for f in writable_fields(c) {
        props.insert(f.name.clone(), field_schema(f));
        if full && !f.nullable && f.default.is_none() {
            required.push(f.name.clone());
        }
    }
    json!({
        "type": "object",
        "properties": props,
        "required": required,
        "additionalProperties": false,
        "description": "Field values of the item."
    })
}

/// One line per field for read descriptions: name, type, filter operators.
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
