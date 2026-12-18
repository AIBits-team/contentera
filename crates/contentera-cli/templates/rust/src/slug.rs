use super::Extension;
use serde_json::{Value, json};

pub fn handle(kind: Extension, input: Value) -> Value {
    assert!(matches!(kind, Extension::ItemHook));
    let title = input["title"].as_str().unwrap_or_default();
    let slug = title.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join("-");
    json!({ "slug": slug })
}
