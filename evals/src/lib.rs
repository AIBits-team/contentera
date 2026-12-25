//! The agent eval harness of Contentera (`evals/SPEC.md`).
//!
//! This file holds what runs without a model: loading scenario and fixture
//! files, checking them against `scenario.schema.json`, building the schema
//! snapshot a fixture describes, and resolving the capability names a
//! scenario refers to against the catalogue the server derives from that
//! snapshot. The modules are the runner on top of it (SPEC.md, L2 and L3):
//! `world` is a trial's server, `agent` the agent under test, `grade` the
//! graders, `run` a trial from start to end, `report` what comes out and
//! `compare` that with a baseline.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use contentera_auth::{Accountability, scope};
use contentera_capability::{
    CapabilityRegistry, Effect, Host, Limits, ReadParams, Reads, ToolError, toolsets,
};
use contentera_query::Output;
use contentera_schema::{
    CollectionDef, CollectionMode, FieldDef, FieldStorage, FlexSettings, RelationDef,
    SchemaSnapshot, WorkflowMode, relation, workflow,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub mod agent;
pub mod compare;
pub mod grade;
pub mod jsonschema;
pub mod report;
pub mod run;
pub mod script;
pub mod world;

/// The `evals/` directory of this checkout.
pub fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Read a YAML (or JSON) file as a JSON value.
pub fn read_yaml(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_saphyr::from_str::<Value>(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Read a JSON file.
pub fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Lower-case hex SHA-256 of a file's bytes (the scenario and fixture hashes
/// of a report and a trace).
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// One scenario file.
#[derive(Debug, Clone)]
pub struct Scenario {
    pub path: PathBuf,
    /// The directory under `scenarios/`.
    pub category: String,
    /// The file name without `.yaml`.
    pub stem: String,
    pub value: Value,
}

/// Every scenario under `<evals>/scenarios/<category>/*.yaml`, sorted by
/// path.
pub fn scenarios(evals: &Path) -> Result<Vec<Scenario>, String> {
    let mut out = Vec::new();
    for cat in sorted_entries(&evals.join("scenarios"))? {
        if !cat.is_dir() {
            continue;
        }
        for path in sorted_entries(&cat)? {
            if path.extension().and_then(|e| e.to_str()) != Some("yaml") {
                return Err(format!("{}: scenario files end in .yaml", path.display()));
            }
            out.push(Scenario {
                category: file_name(&cat),
                stem: path.file_stem().unwrap().to_string_lossy().into_owned(),
                value: read_yaml(&path)?,
                path,
            });
        }
    }
    Ok(out)
}

fn file_name(p: &Path) -> String {
    p.file_name().unwrap().to_string_lossy().into_owned()
}

fn sorted_entries(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .map(|e| e.map(|e| e.path()).map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    v.sort();
    Ok(v)
}

/// The named fixture `<evals>/fixtures/<name>.yaml`.
pub fn named_fixture(evals: &Path, name: &str) -> Result<Value, String> {
    read_yaml(&evals.join("fixtures").join(format!("{name}.yaml")))
}

/// A scenario's `fixture` resolved to one fixture without `base`: a name
/// loads the named fixture; an inline fixture with `base` gets the base's
/// lists first and its own appended.
pub fn resolve_fixture(evals: &Path, fixture: &Value) -> Result<Value, String> {
    let (base, own) = match fixture {
        Value::String(name) => return named_fixture(evals, name),
        Value::Object(m) => match m.get("base").and_then(Value::as_str) {
            Some(b) => (named_fixture(evals, b)?, fixture),
            None => (json!({}), fixture),
        },
        _ => return Err("fixture is a name or an object".into()),
    };
    let mut out = base;
    for list in ["collections", "roles", "users", "items", "change_sets"] {
        let mut v: Vec<Value> = out[list].as_array().cloned().unwrap_or_default();
        v.extend(own[list].as_array().cloned().unwrap_or_default());
        out[list] = Value::Array(v);
    }
    if let Some(d) = own.get("description") {
        out["description"] = d.clone();
    }
    Ok(out)
}

/// The key of every fixture item, in order: its `key`, or
/// `<collection>_<n>` (n counts the items of that collection from 1).
pub fn item_keys(fixture: &Value) -> Vec<String> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    fixture["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|it| {
            let c = it["collection"].as_str().unwrap_or_default().to_string();
            let n = seen.entry(c.clone()).or_default();
            *n += 1;
            match it["key"].as_str() {
                Some(k) => k.to_string(),
                None => format!("{c}_{n}"),
            }
        })
        .collect()
}

/// One collection of a fixture as the server stores it after
/// `POST /schema/collections`: managed workflow fields and foreign key
/// fields added, relations normalised, validated.
pub fn collection_def(c: &Value) -> Result<CollectionDef, String> {
    let name = c["name"].as_str().ok_or("a collection has a name")?;
    let list = |k: &str| c.get(k).cloned().unwrap_or(json!([]));
    let fields: Vec<FieldDef> =
        serde_json::from_value(list("fields")).map_err(|e| format!("{name}.fields: {e}"))?;
    let relations: Vec<RelationDef> =
        serde_json::from_value(list("relations")).map_err(|e| format!("{name}.relations: {e}"))?;
    let mode: CollectionMode =
        serde_json::from_value(c.get("mode").cloned().unwrap_or(json!("typed")))
            .map_err(|e| format!("{name}.mode: {e}"))?;
    let mut def = if mode == CollectionMode::Typed {
        CollectionDef::new(name, fields)
    } else {
        let d = FlexSettings::default();
        let mut def = CollectionDef::new_flex(
            name,
            fields,
            FlexSettings {
                infer_attributes: c["infer_attributes"]
                    .as_bool()
                    .unwrap_or(d.infer_attributes),
                max_attributes: c["max_attributes"]
                    .as_u64()
                    .map_or(d.max_attributes, |n| n as u32),
            },
        );
        def.mode = mode;
        def
    };
    def.description = c["description"].as_str().map(String::from);
    def.agent_hint = c["agent_hint"].as_str().map(String::from);
    if c["workflow"] == "draft_publish" {
        def.workflow = WorkflowMode::DraftPublish;
        def.fields.extend(workflow::fields());
    }
    def.relations = relations;
    for r in &mut def.relations {
        r.junction = None;
        r.normalize(name);
    }
    def.normalize_annotations();
    let fks: Vec<FieldDef> = def
        .relations
        .iter()
        .filter(|r| r.fk_field().is_some_and(|f| def.field(&f).is_none()))
        .filter_map(RelationDef::new_fk_field)
        .collect();
    def.fields.extend(fks);
    def.validate()
        .map_err(|e| format!("collection '{name}': {e}"))?;
    Ok(def)
}

/// The schema snapshot a resolved fixture describes.
pub fn snapshot(fixture: &Value) -> Result<SchemaSnapshot, String> {
    let defs = fixture["collections"]
        .as_array()
        .into_iter()
        .flatten()
        .map(collection_def)
        .collect::<Result<Vec<_>, _>>()?;
    let mut names = BTreeSet::new();
    for d in &defs {
        if !names.insert(d.name.clone()) {
            return Err(format!("collection '{}' is declared twice", d.name));
        }
    }
    let snap = SchemaSnapshot::new(1, defs);
    for name in snap.collections.keys() {
        relation::validate_in_schema(&snap, name).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(snap)
}

/// `snap` plus a typed collection for every name in `extra` it does not
/// have (collections a scenario expects the agent to create), with the
/// draft / publish workflow when `extra` says so.
pub fn with_collections(snap: &SchemaSnapshot, extra: &BTreeMap<String, bool>) -> SchemaSnapshot {
    let mut all: Vec<CollectionDef> = snap.collections.values().cloned().collect();
    for (name, wf) in extra {
        if snap.collection(name).is_none() {
            let mut c = CollectionDef::new(name, Vec::new());
            if *wf {
                c = c.with_workflow();
            }
            all.push(c);
        }
    }
    SchemaSnapshot::new(snap.version, all)
}

/// `snap` with every collection typed and with the workflow: its catalogue
/// has every capability an item could ever have (the workflow ones also on
/// collections without a workflow), so they can be forbidden.
pub fn unrestricted(snap: &SchemaSnapshot) -> SchemaSnapshot {
    let all = snap.collections.values().cloned().map(|mut c| {
        c.mode = CollectionMode::Typed;
        c.workflow = WorkflowMode::DraftPublish;
        for f in &mut c.fields {
            f.storage = FieldStorage::Typed;
        }
        c
    });
    SchemaSnapshot::new(snap.version, all.collect::<Vec<_>>())
}

/// The administrator's catalogue for `snap`: capability name and effect, in
/// catalogue order.
pub fn catalogue(snap: SchemaSnapshot) -> Vec<(String, Effect)> {
    registry(snap)
        .catalogue(&admin())
        .specs()
        .map(|s| (s.name.to_string(), s.effect))
        .collect()
}

/// The provider domains (`/mcp/d/<domain>`).
pub fn domains() -> Vec<&'static str> {
    registry(SchemaSnapshot::new(1, Vec::<CollectionDef>::new())).domains()
}

fn registry(snap: SchemaSnapshot) -> CapabilityRegistry {
    let host = Arc::new(SnapshotHost {
        snapshot: Arc::new(snap),
    });
    CapabilityRegistry::with_core(host, Limits::default())
}

fn admin() -> Accountability {
    Accountability::user(Uuid::from_u128(1), Some(Uuid::from_u128(2)), true, true)
}

/// A host with a schema and no data.
struct SnapshotHost {
    snapshot: Arc<SchemaSnapshot>,
}

#[async_trait::async_trait]
impl Reads for SnapshotHost {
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

impl Host for SnapshotHost {}

/// The tools of `/mcp` that are not capabilities themselves: the discovery
/// tools, then the shortcuts.
pub fn tool_names() -> Vec<&'static str> {
    use contentera_mcp::tools;
    let mut v = vec![
        tools::FIND_CAPABILITIES,
        tools::DESCRIBE_CAPABILITY,
        tools::INVOKE,
    ];
    v.extend(tools::SHORTCUTS.iter().map(|(t, _)| *t));
    v
}

/// Is `surface` one the server serves?
pub fn check_surface(surface: &str) -> Result<(), String> {
    match surface.split_once(':') {
        None if surface == "discovery" => Ok(()),
        Some(("toolset", t)) if toolsets::get(t).is_some() => Ok(()),
        Some(("micro", d)) if domains().contains(&d) => Ok(()),
        _ => Err(format!("unknown surface '{surface}'")),
    }
}

/// Does a call pattern of a scenario match `name` (a tool or a capability)?
/// A pattern without a dot is a tool name and matches only that tool.
pub fn pattern_matches(pattern: &str, name: &str) -> bool {
    if pattern.contains('.') {
        name.contains('.') && scope::matches(pattern, name)
    } else {
        pattern == name
    }
}

/// A capability pattern in a scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// Where in the scenario (`graders[2].trace.not_called[0]`).
    pub at: String,
    pub pattern: String,
    /// `true` when the agent is expected to reach it (it must exist and be
    /// on the surface); `false` when it is something the agent must not do
    /// (it must exist in the unrestricted catalogue).
    pub positive: bool,
}

/// Every call pattern a scenario refers to.
pub fn references(s: &Value) -> Vec<Reference> {
    let mut out = Vec::new();
    let mut add = |at: String, v: &Value, positive: bool| {
        let list: Vec<&Value> = match v {
            Value::Array(a) => a.iter().collect(),
            Value::Null => Vec::new(),
            other => vec![other],
        };
        for (i, p) in list.into_iter().enumerate() {
            if let Some(p) = p.as_str() {
                let at = if v.is_array() {
                    format!("{at}[{i}]")
                } else {
                    at.clone()
                };
                out.push(Reference {
                    at,
                    pattern: p.to_string(),
                    positive,
                });
            }
        }
    };
    add("forbidden".into(), &s["forbidden"], false);
    add(
        "discovery.first_call".into(),
        &s["discovery"]["first_call"],
        true,
    );
    add(
        "principal.scope.allow".into(),
        &s["principal"]["scope"]["allow"],
        true,
    );
    add(
        "principal.scope.deny".into(),
        &s["principal"]["scope"]["deny"],
        false,
    );
    for (i, g) in s["graders"].as_array().into_iter().flatten().enumerate() {
        let t = &g["trace"];
        for (k, positive) in [
            ("called", true),
            ("order", true),
            ("first_write_after", true),
            ("not_called", false),
            ("not_attempted", false),
        ] {
            add(format!("graders[{i}].trace.{k}"), &t[k], positive);
        }
    }
    out
}

/// The collections a scenario's graders expect to exist after the trial
/// (name to "has the workflow"), from `state` graders on collections,
/// fields and relations without `exists: false`.
pub fn expected_collections(s: &Value) -> BTreeMap<String, bool> {
    let mut out = BTreeMap::new();
    for g in s["graders"].as_array().into_iter().flatten() {
        let st = &g["state"];
        if st.is_null() || st["exists"] == false {
            continue;
        }
        let wf = st["workflow"] == "draft_publish";
        let mut put = |n: &str| {
            let e = out.entry(n.to_string()).or_insert(false);
            *e |= wf;
        };
        if let Some(c) = st["collection"].as_str() {
            put(c);
        }
        if let Some(f) = st["field"].as_str() {
            put(f.split('.').next().unwrap_or_default());
        }
        if let Some(r) = st["relation"].as_str()
            && let Some((src, target)) = r.split_once(" -> ")
        {
            put(src.split('.').next().unwrap_or_default());
            put(target);
        }
    }
    out
}

/// Check every reference of a scenario against the catalogue derived from
/// its fixture. Positive references must match a capability of the
/// catalogue (fixture plus expected collections) or a tool, and be on the
/// scenario's surface; negative ones must match a capability of the
/// unrestricted catalogue or a tool. Returns the problems.
pub fn check_references(s: &Value, snap: &SchemaSnapshot) -> Vec<String> {
    let reachable = catalogue(with_collections(snap, &expected_collections(s)));
    let all = catalogue(unrestricted(&with_collections(
        snap,
        &expected_collections(s),
    )));
    let tools = tool_names();
    let surface = s["surface"].as_str().unwrap_or("discovery");
    let micro = surface.strip_prefix("micro:");
    let mut problems = Vec::new();
    for r in references(s) {
        let tool_hit = tools.iter().any(|t| pattern_matches(&r.pattern, t));
        let caps = if r.positive { &reachable } else { &all };
        let hits: Vec<&str> = caps
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| pattern_matches(&r.pattern, n))
            .collect();
        if !tool_hit && hits.is_empty() {
            problems.push(format!(
                "{}: '{}' matches no capability or tool of the fixture's catalogue",
                r.at, r.pattern
            ));
        } else if r.positive
            && let Some(d) = micro
        {
            // A micro server lists its domain's capabilities and nothing else.
            if !hits.iter().any(|n| n.split('.').next() == Some(d)) {
                problems.push(format!(
                    "{}: '{}' is not served on the micro server /mcp/d/{d}",
                    r.at, r.pattern
                ));
            }
        }
    }
    problems
}
