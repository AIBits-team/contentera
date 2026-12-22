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
use serde_json::{Value, json};

pub use contentera_capability::args::{CHANGE_SET_HELP, FILTER_HELP};

pub const DESCRIBE_SCHEMA: &str = "describe_schema";
pub const DESCRIBE_COLLECTION: &str = "describe_collection";
pub const SEARCH_ITEMS: &str = "search_items";
pub const GET_ITEM: &str = "get_item";
pub const COUNT_ITEMS: &str = "count_items";
pub const PROPOSE_CHANGES: &str = "propose_changes";
pub const GET_CHANGE_SET: &str = "get_change_set";
pub const LIST_CHANGE_SETS: &str = "list_change_sets";
pub const FIND_CAPABILITIES: &str = "find_capabilities";
pub const DESCRIBE_CAPABILITY: &str = "describe_capability";
pub const INVOKE: &str = "invoke";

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

/// The shortcut tools, rendered from their capabilities (byte-identical to
/// the tools listed before the capability framework).
pub fn shortcuts() -> Vec<Tool> {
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

fn read_only(title: &str) -> ToolAnnotations {
    ToolAnnotations::with_title(title)
        .read_only(true)
        .destructive(false)
        .idempotent(true)
        .open_world(false)
}

/// The three discovery tools (ADR-020): search the caller's capabilities,
/// describe some, run one.
pub fn discovery() -> Vec<Tool> {
    vec![
        Tool::new(
            FIND_CAPABILITIES,
            "Search the capabilities you may use in this Contentera: one per thing you can do, for example \
             items.article.search, items.article.create, schema.field.add. Capabilities are derived from the \
             data model and from your role, so this list is the complete, current set of your options. Returns \
             names, one-line summaries, whether a call reads or proposes a change set, and whether it may need a \
             person's approval. Next, call describe_capability for the input schema, then invoke.",
            object(json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "maxLength": 200,
                              "description": "Keywords, e.g. \"create article\" or \"add field\". Empty lists everything."},
                    "domain": {"type": "string", "description": "Only this domain: items, schema, change_sets, ..."},
                    "collection": {"type": "string", "description": "Only capabilities about this collection."},
                    "effect": {"type": "string", "enum": ["read", "propose", "job"],
                               "description": "read: changes nothing; propose: submits a change set; job: starts a background job (a task) that proposes change sets."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100, "default": 20}
                },
                "additionalProperties": false
            })),
        )
        .annotate(read_only("Find capabilities")),
        Tool::new(
            DESCRIBE_CAPABILITY,
            "Describe one or more capabilities in full: what they do, the JSON Schema of their arguments (typed from \
             the collection's fields and narrowed to what your role may read or write), their effect and risk class. \
             Call it before invoke.",
            object(json!({
                "type": "object",
                "properties": {
                    "names": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": 20,
                              "description": "Capability names from find_capabilities."}
                },
                "required": ["names"],
                "additionalProperties": false
            })),
        )
        .annotate(read_only("Describe capabilities")),
        Tool::new(
            INVOKE,
            format!(
                "Run one capability by name with its arguments (see describe_capability). Reads return data; writes \
                 are proposed as a change set. {CHANGE_SET_HELP}"
            ),
            object(json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "The capability, e.g. items.article.create."},
                    "arguments": {"type": "object", "additionalProperties": true,
                                  "description": "Its arguments, as its input schema describes them."}
                },
                "required": ["name"],
                "additionalProperties": false
            })),
        )
        .annotate(
            ToolAnnotations::with_title("Invoke a capability")
                .read_only(false)
                .destructive(false)
                .idempotent(false)
                .open_world(false),
        ),
    ]
}

/// The default tool list, the same for every caller (what each tool returns
/// depends on the caller's permissions): the shortcuts, then the discovery
/// tools.
pub fn list() -> Vec<Tool> {
    let mut out = shortcuts();
    out.extend(discovery());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_but_propose_and_invoke_is_read_only_with_an_object_schema() {
        let tools = list();
        assert_eq!(tools.len(), 11);
        for t in &tools {
            let a = t.annotations.as_ref().unwrap();
            assert_eq!(
                a.read_only_hint,
                Some(t.name != PROPOSE_CHANGES && t.name != INVOKE),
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
