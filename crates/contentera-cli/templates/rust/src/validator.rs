use super::Extension;
use serde_json::Value;

pub fn handle(kind: Extension, input: Value) -> Value {
    assert!(matches!(kind, Extension::FieldValidator));
    Value::Bool(input.as_str().is_some_and(|s| !s.trim().is_empty()))
}
