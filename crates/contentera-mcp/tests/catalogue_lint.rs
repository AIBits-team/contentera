//! L0 catalogue lint (ADR-020, eval layer L0): deterministic checks of the
//! capability catalogue and of the default tool surface, run on every PR. No
//! model and no database: the catalogue is derived from a schema that has
//! every kind of collection (typed with a workflow and typed relations, flex,
//! hybrid).
//!
//! * every capability name follows the grammar `domain.subject.verb`
//!   (lower case, dots between parts, at most 128 characters) and ends with a
//!   verb of [`VERBS`], alone or as `<verb>_<object>` (`restore_version`);
//! * every description has at least [`MIN_DESCRIPTION`] characters;
//! * every input and output schema is a valid JSON Schema 2020-12 document
//!   in the vocabulary the capabilities use (unknown keywords, wrong value
//!   shapes, regular expressions that do not compile and `required` names
//!   without a property all fail);
//! * the catalogue order is deterministic (same snapshot, same order, byte
//!   for byte);
//! * the default tool surface (`tools/list` at `/mcp`) stays under
//!   [`DEFAULT_SURFACE_TOKEN_BUDGET`], counting a token as 4 characters of
//!   its JSON.
//!
//! Route coverage (every REST route has a capability or a written reason) is
//! the other L0 check: `crates/contentera-server/tests/route_coverage.rs`.

use std::sync::Arc;

use contentera_auth::Accountability;
use contentera_capability::{
    CapabilityRegistry, CapabilitySpec, Host, Limits, MAX_NAME_LEN, ReadParams, Reads, ToolError,
    VERBS,
};
use contentera_query::Output;
use contentera_schema::{
    CollectionDef, CollectionMode, FieldDef, FieldType, FlexSettings, RelationDef, SchemaSnapshot,
};
use serde_json::Value;
use uuid::Uuid;

/// Shortest description a capability or tool may have.
const MIN_DESCRIPTION: usize = 40;

/// Budget of the default tool surface, in approximate tokens (characters of
/// the `tools/list` JSON divided by 4). The 11 default tools measured about
/// 3,400 when the budget was set (2026-12); the budget leaves room for one
/// more shortcut, not for listing capabilities by default. Raise it only with
/// a reason in the PR: every token here is paid on every agent turn.
const DEFAULT_SURFACE_TOKEN_BUDGET: usize = 4_000;

/// Approximate tokens of a JSON value.
fn tokens(v: &impl serde::Serialize) -> usize {
    serde_json::to_string(v).unwrap().chars().count() / 4
}

struct LintHost {
    snapshot: Arc<SchemaSnapshot>,
}

#[async_trait::async_trait]
impl Reads for LintHost {
    fn snapshot(&self) -> Arc<SchemaSnapshot> {
        self.snapshot.clone()
    }

    async fn readable_fields(
        &self,
        _who: &Accountability,
        _collection: &str,
    ) -> Result<Option<Vec<String>>, ToolError> {
        Ok(None)
    }

    async fn read(
        &self,
        _who: &Accountability,
        _collection: &str,
        _p: ReadParams,
    ) -> Result<Output, ToolError> {
        Ok(Output {
            rows: Vec::new(),
            total_count: Some(0),
        })
    }
}

impl Host for LintHost {}

/// A schema with every kind of collection.
fn snapshot(reversed: bool) -> SchemaSnapshot {
    let s = |n: &str| FieldDef::new(n, FieldType::String);
    let mut person = CollectionDef::new("person", vec![s("name"), s("bio")]);
    person.description = Some("People who write.".into());
    let tag = CollectionDef::new("tag", vec![s("label")]);
    let mut article = CollectionDef::new(
        "article",
        vec![
            s("title"),
            FieldDef::new("body", FieldType::Text),
            FieldDef::new("price", FieldType::Decimal).with_agent_hint("in EUR"),
            FieldDef::new("author_id", FieldType::Uuid),
        ],
    )
    .with_workflow();
    article.relations = vec![
        RelationDef::many_to_one("author", "person").with_inverse("articles"),
        RelationDef::many_to_many("tags", "tag").with_inverse("articles"),
    ];
    let note = CollectionDef::new_flex(
        "note",
        vec![s("title"), FieldDef::new("stars", FieldType::Integer)],
        FlexSettings::default(),
    );
    let mut page = CollectionDef::new("page", vec![s("slug"), s("summary")]);
    page.mode = CollectionMode::Hybrid;
    let mut all = vec![person, tag, article, note, page];
    if reversed {
        all.reverse();
    }
    SchemaSnapshot::new(7, all)
}

fn admin() -> Accountability {
    Accountability::user(Uuid::from_u128(1), Some(Uuid::from_u128(2)), true, true)
}

fn catalogue(reversed: bool) -> Vec<CapabilitySpec> {
    let host = Arc::new(LintHost {
        snapshot: Arc::new(snapshot(reversed)),
    });
    let reg = CapabilityRegistry::with_core(host, Limits::default());
    reg.catalogue(&admin()).specs().cloned().collect()
}

// --------------------------------------------------------------- the checks

/// The name grammar beyond what `CapabilityName::parse` checks.
fn check_name(name: &str) -> Result<(), String> {
    contentera_capability::CapabilityName::parse(name).map_err(|e| e.message)?;
    if name.len() > MAX_NAME_LEN {
        return Err("too long".into());
    }
    let verb = name.rsplit('.').next().unwrap_or_default();
    let head = verb.split('_').next().unwrap_or_default();
    if !VERBS.contains(&verb) && !VERBS.contains(&head) {
        return Err(format!("'{verb}' does not start with a verb of {VERBS:?}"));
    }
    Ok(())
}

const TYPES: &[&str] = &[
    "null", "boolean", "object", "array", "number", "integer", "string",
];
const FORMATS: &[&str] = &[
    "date-time",
    "date",
    "time",
    "duration",
    "email",
    "hostname",
    "ipv4",
    "ipv6",
    "uri",
    "uri-reference",
    "uuid",
    "regex",
];

/// Is `s` a valid JSON Schema 2020-12 document in the vocabulary the
/// capabilities use? Every keyword is known and its value has the shape the
/// specification requires.
fn check_schema(s: &Value, path: &str) -> Result<(), String> {
    let obj = match s {
        Value::Bool(_) => return Ok(()),
        Value::Object(o) => o,
        _ => return Err(format!("{path}: a schema is an object or a boolean")),
    };
    let sub = |v: &Value, p: &str| check_schema(v, &format!("{path}.{p}"));
    let count = |v: &Value, k: &str| {
        v.as_u64()
            .map(|_| ())
            .ok_or_else(|| format!("{path}.{k} must be a non-negative integer"))
    };
    for (k, v) in obj {
        match k.as_str() {
            "type" => {
                let ok = |t: &Value| t.as_str().is_some_and(|t| TYPES.contains(&t));
                let fine = match v {
                    Value::Array(ts) => {
                        !ts.is_empty()
                            && ts.iter().all(ok)
                            && ts.iter().enumerate().all(|(i, t)| !ts[..i].contains(t))
                    }
                    t => ok(t),
                };
                if !fine {
                    return Err(format!("{path}.type: {v} is not a type or a list of types"));
                }
            }
            "properties" | "$defs" => {
                let props = v
                    .as_object()
                    .ok_or_else(|| format!("{path}.{k} must be an object"))?;
                for (name, p) in props {
                    sub(p, &format!("{k}.{name}"))?;
                }
            }
            "required" => {
                let list = v
                    .as_array()
                    .ok_or_else(|| format!("{path}.required must be an array"))?;
                for (i, r) in list.iter().enumerate() {
                    let r = r
                        .as_str()
                        .ok_or_else(|| format!("{path}.required holds strings only"))?;
                    if list[..i].iter().any(|x| x == r) {
                        return Err(format!("{path}.required repeats {r}"));
                    }
                    if obj.get("properties").and_then(|p| p.get(r)).is_none() {
                        return Err(format!("{path}.required names {r}, which has no property"));
                    }
                }
            }
            "additionalProperties" | "items" | "not" | "contains" | "propertyNames" => {
                sub(v, k)?;
            }
            "anyOf" | "oneOf" | "allOf" | "prefixItems" => {
                let list = v
                    .as_array()
                    .filter(|l| !l.is_empty())
                    .ok_or_else(|| format!("{path}.{k} must be a non-empty array"))?;
                for (i, b) in list.iter().enumerate() {
                    sub(b, &format!("{k}[{i}]"))?;
                }
            }
            "enum" => {
                let list = v
                    .as_array()
                    .ok_or_else(|| format!("{path}.enum must be an array"))?;
                if list.iter().enumerate().any(|(i, x)| list[..i].contains(x)) {
                    return Err(format!("{path}.enum repeats a value"));
                }
            }
            "pattern" => {
                let p = v
                    .as_str()
                    .ok_or_else(|| format!("{path}.pattern must be a string"))?;
                regex::Regex::new(p).map_err(|e| format!("{path}.pattern: {e}"))?;
            }
            "format" => {
                let f = v.as_str().unwrap_or_default();
                if !FORMATS.contains(&f) {
                    return Err(format!("{path}.format: unknown format {v}"));
                }
            }
            "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" | "multipleOf" => {
                if !v.is_number() {
                    return Err(format!("{path}.{k} must be a number"));
                }
            }
            "minLength" | "maxLength" | "minItems" | "maxItems" | "minProperties"
            | "maxProperties" => count(v, k)?,
            "uniqueItems" => {
                if !v.is_boolean() {
                    return Err(format!("{path}.uniqueItems must be a boolean"));
                }
            }
            "description" | "title" | "$comment" => {
                if !v.is_string() {
                    return Err(format!("{path}.{k} must be a string"));
                }
            }
            "default" | "const" | "examples" => {}
            other => return Err(format!("{path}: unknown keyword '{other}'")),
        }
    }
    Ok(())
}

/// An input schema: a valid object schema.
fn check_input(s: &Value, path: &str) -> Result<(), String> {
    check_schema(s, path)?;
    if s["type"] != "object" {
        return Err(format!("{path}: an input schema has type object"));
    }
    Ok(())
}

// --------------------------------------------------------------- the tests

#[test]
fn every_capability_passes_the_lint() {
    let specs = catalogue(false);
    assert!(specs.len() > 40, "{} capabilities", specs.len());
    let mut problems = Vec::new();
    for s in &specs {
        let n = s.name.as_str();
        if let Err(e) = check_name(n) {
            problems.push(format!("{n}: name: {e}"));
        }
        if s.description.chars().count() < MIN_DESCRIPTION {
            problems.push(format!(
                "{n}: description shorter than {MIN_DESCRIPTION} characters"
            ));
        }
        if s.title.trim().is_empty() {
            problems.push(format!("{n}: no title"));
        }
        if let Err(e) = check_input(&s.input_schema, &format!("{n}.input")) {
            problems.push(e);
        }
        match &s.output_schema {
            Some(o) => {
                if let Err(e) = check_schema(o, &format!("{n}.output")) {
                    problems.push(e);
                }
            }
            None => problems.push(format!("{n}: no output schema")),
        }
    }
    let mut names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    if names.len() != specs.len() {
        problems.push("duplicate capability names".into());
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_catalogue_order_is_deterministic() {
    let a = serde_json::to_string(&catalogue(false)).unwrap();
    let b = serde_json::to_string(&catalogue(false)).unwrap();
    let c = serde_json::to_string(&catalogue(true)).unwrap();
    assert_eq!(a, b);
    assert_eq!(a, c, "the order of collections in the schema leaks out");
}

#[test]
fn the_default_tool_surface_is_valid_and_within_budget() {
    let tools = contentera_mcp::tools::list();
    let mut problems = Vec::new();
    for t in &tools {
        let n = &t.name;
        let d = t.description.as_deref().unwrap_or_default();
        if d.chars().count() < MIN_DESCRIPTION {
            problems.push(format!("{n}: description too short"));
        }
        let schema = Value::Object((*t.input_schema).clone());
        if let Err(e) = check_input(&schema, n) {
            problems.push(e);
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    let used = tokens(&tools);
    println!(
        "default tool surface: {} tools, about {used} tokens (budget {DEFAULT_SURFACE_TOKEN_BUDGET})",
        tools.len()
    );
    assert!(
        used <= DEFAULT_SURFACE_TOKEN_BUDGET,
        "the default tool surface uses about {used} tokens, over the budget of \
         {DEFAULT_SURFACE_TOKEN_BUDGET}: move tools behind find_capabilities or a toolset"
    );
}

#[test]
fn derived_capabilities_cover_relations_and_storage_modes() {
    let specs = catalogue(false);
    let get = |n: &str| {
        specs
            .iter()
            .find(|s| s.name.as_str() == n)
            .unwrap_or_else(|| panic!("no {n}"))
    };
    // Relations: key field, id list, expand and dotted fields.
    let create = get("items.article.create");
    let data = &create.input_schema["properties"]["data"]["properties"];
    assert_eq!(data["author_id"]["format"], "uuid");
    assert!(
        data["author_id"]["description"]
            .as_str()
            .unwrap()
            .contains("'person'")
    );
    assert_eq!(data["tags"]["type"], "array");
    assert_eq!(data["tags"]["items"]["format"], "uuid");
    let search = get("items.article.search");
    let props = &search.input_schema["properties"];
    assert!(props["expand"].is_object());
    assert!(props["fields"]["items"]["anyOf"].is_array());
    assert!(search.description.contains("author (many_to_one -> person"));
    assert!(
        get("items.person.get")
            .description
            .contains("articles (one_to_many <- article.author")
    );
    // Arguments are checked against these schemas.
    let schema = &search.input_schema;
    let check = contentera_capability::validate::check;
    assert!(check(schema, &serde_json::json!({"fields": ["title", "author.name", "tags"], "expand": ["author.articles"]})).is_ok());
    assert!(check(schema, &serde_json::json!({"fields": ["colour"]})).is_err());
    // Flex and hybrid collections: reads only, and they say why.
    for c in ["note", "page"] {
        let names: Vec<&str> = specs
            .iter()
            .filter(|s| s.collection.as_deref() == Some(c))
            .map(|s| s.name.as_str())
            .collect();
        assert!(
            names.contains(&format!("items.{c}.search").as_str()),
            "{names:?}"
        );
        assert!(
            !names
                .iter()
                .any(|n| n.ends_with(".create") || n.ends_with(".update")),
            "{names:?}"
        );
        assert!(
            get(&format!("items.{c}.search"))
                .description
                .contains("cannot write flex or hybrid")
        );
    }
    // Typed relation writes on the schema.
    for n in [
        "schema.relation.add",
        "schema.relation.update",
        "schema.relation.drop",
        "schema.index.add",
        "schema.index.drop",
    ] {
        get(n);
    }
}
