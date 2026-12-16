//! The MCP tools: the shortcut tools kept from before the capability
//! framework (stable names, ADR-020), each a thin wrapper over one
//! capability, rendered from that capability's spec.
//!
//! Descriptions are written for a language model: what the tool is for, what
//! it returns, and the limits. The read tools are read-only. The one way to
//! change anything is proposing a change set (ADR-012): it is planned,
//! decided by the caller's autonomy level and only applied when that
//! decision allows it; otherwise a person approves.

use std::sync::Arc;

use contentera_capability::{
    CapabilitySpec, Effect,
    providers::{ChangeSetsProvider, ItemsProvider, SchemaProvider},
};
use rmcp::model::{JsonObject, Tool, ToolAnnotations};
use serde_json::Value;

pub use contentera_capability::args::{CHANGE_SET_HELP, FILTER_HELP};

pub const DESCRIBE_SCHEMA: &str = "describe_schema";
pub const DESCRIBE_COLLECTION: &str = "describe_collection";
pub const SEARCH_ITEMS: &str = "search_items";
pub const GET_ITEM: &str = "get_item";
pub const COUNT_ITEMS: &str = "count_items";
pub const PROPOSE_CHANGES: &str = "propose_changes";
pub const GET_CHANGE_SET: &str = "get_change_set";
pub const LIST_CHANGE_SETS: &str = "list_change_sets";

/// The shortcut tools, in listing order: (tool name, capability it wraps).
pub const SHORTCUTS: [(&str, &str); 8] = [
    (DESCRIBE_SCHEMA, "schema.describe"),
    (DESCRIBE_COLLECTION, "schema.collection.describe"),
    (SEARCH_ITEMS, "items.search"),
    (GET_ITEM, "items.get"),
    (COUNT_ITEMS, "items.count"),
    (PROPOSE_CHANGES, "change_sets.create"),
    (GET_CHANGE_SET, "change_sets.get"),
    (LIST_CHANGE_SETS, "change_sets.list"),
];

/// The capability a tool name stands for.
pub fn capability_of(tool: &str) -> Option<&'static str> {
    SHORTCUTS.iter().find(|(t, _)| *t == tool).map(|(_, c)| *c)
}

pub(crate) fn object(v: Value) -> Arc<JsonObject> {
    match v {
        Value::Object(m) => Arc::new(m),
        _ => Arc::new(JsonObject::new()),
    }
}

/// The annotations of a capability rendered as a tool. A tool that proposes
/// may change data, but only through a change set's decision.
pub fn annotations(spec: &CapabilitySpec) -> ToolAnnotations {
    let read = spec.effect == Effect::Read;
    ToolAnnotations::with_title(&spec.title)
        .read_only(read)
        .destructive(false)
        .idempotent(read)
        .open_world(false)
}

/// A capability as an MCP tool named `name`.
pub fn tool_for(name: &str, spec: &CapabilitySpec) -> Tool {
    Tool::new(
        name.to_string(),
        spec.description.clone(),
        object(spec.input_schema.clone()),
    )
    .annotate(annotations(spec))
}

/// The shortcut tool list (the same for every caller; what each tool returns
/// depends on the caller's permissions).
pub fn list() -> Vec<Tool> {
    let specs: Vec<CapabilitySpec> = SchemaProvider::fixed()
        .into_iter()
        .chain(ItemsProvider::fixed())
        .chain(ChangeSetsProvider::fixed())
        .collect();
    SHORTCUTS
        .iter()
        .map(|(tool, cap)| {
            let spec = specs
                .iter()
                .find(|s| s.name.as_str() == *cap)
                .unwrap_or_else(|| panic!("shortcut {tool}: no capability {cap}"));
            tool_for(tool, spec)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_but_propose_is_read_only_with_an_object_schema() {
        let tools = list();
        assert_eq!(tools.len(), 8);
        for t in &tools {
            let a = t.annotations.as_ref().unwrap();
            assert_eq!(
                a.read_only_hint,
                Some(t.name != PROPOSE_CHANGES),
                "{}",
                t.name
            );
            assert_eq!(a.destructive_hint, Some(false), "{}", t.name);
            assert_eq!(t.input_schema["type"], "object");
            assert!(t.description.as_ref().unwrap().len() > 40);
        }
        assert_eq!(capability_of(SEARCH_ITEMS), Some("items.search"));
        assert_eq!(capability_of("nope"), None);
    }
}
