//! A JSON Schema 2020-12 checker for the vocabulary the eval schemas use
//! (`scenario.schema.json`, `trace.schema.json`, `report.schema.json`).
//!
//! Supported: `$ref` to `#/$defs/<name>` (and `#`), `type`, `enum`,
//! `const`, `properties`, `required`, `additionalProperties`,
//! `propertyNames`, `minProperties`, `maxProperties`, `items`, `minItems`,
//! `maxItems`, `uniqueItems`, `oneOf`, `anyOf`, `allOf`, `not`, `pattern`,
//! `minLength`, `maxLength`, `minimum`, `maximum`. Annotations (`$schema`,
//! `$id`, `$defs`, `title`, `description`, `default`, `format`, `examples`)
//! are ignored. [`unsupported`] lists any other keyword, so that a schema
//! cannot silently rely on something this checker skips.

use serde_json::{Map, Value};

const CHECKED: &[&str] = &[
    "$ref",
    "type",
    "enum",
    "const",
    "properties",
    "required",
    "additionalProperties",
    "propertyNames",
    "minProperties",
    "maxProperties",
    "items",
    "minItems",
    "maxItems",
    "uniqueItems",
    "oneOf",
    "anyOf",
    "allOf",
    "not",
    "pattern",
    "minLength",
    "maxLength",
    "minimum",
    "maximum",
];

const ANNOTATIONS: &[&str] = &[
    "$schema",
    "$id",
    "$defs",
    "$comment",
    "title",
    "description",
    "default",
    "format",
    "examples",
];

/// Keywords of `schema` (anywhere in it) this checker does not know, and
/// `$ref`s that do not resolve, as `path: keyword`.
pub fn unsupported(root: &Value) -> Vec<String> {
    let mut out = Vec::new();
    walk_keywords(root, root, "#", &mut out);
    out
}

fn walk_keywords(root: &Value, s: &Value, path: &str, out: &mut Vec<String>) {
    let Some(m) = s.as_object() else {
        if !s.is_boolean() {
            out.push(format!("{path}: a schema is an object or a boolean"));
        }
        return;
    };
    for (k, v) in m {
        let p = format!("{path}/{k}");
        match k.as_str() {
            "$ref" => {
                if v.as_str().and_then(|r| resolve(root, r)).is_none() {
                    out.push(format!("{p}: does not resolve"));
                }
            }
            "pattern" => {
                if v.as_str().is_none_or(|r| regex::Regex::new(r).is_err()) {
                    out.push(format!("{p}: not a regular expression"));
                }
            }
            "properties" | "$defs" => {
                for (name, sub) in v.as_object().into_iter().flatten() {
                    walk_keywords(root, sub, &format!("{p}/{name}"), out);
                }
            }
            "items" | "not" | "additionalProperties" | "propertyNames" => {
                walk_keywords(root, v, &p, out)
            }
            "oneOf" | "anyOf" | "allOf" => {
                for (i, sub) in v.as_array().into_iter().flatten().enumerate() {
                    walk_keywords(root, sub, &format!("{p}/{i}"), out);
                }
            }
            k if CHECKED.contains(&k) || ANNOTATIONS.contains(&k) => {}
            k => out.push(format!("{path}: unsupported keyword '{k}'")),
        }
    }
}

/// Resolve `#` or `#/$defs/<name>` (JSON pointer) in `root`.
pub fn resolve<'a>(root: &'a Value, reference: &str) -> Option<&'a Value> {
    let ptr = reference.strip_prefix('#')?;
    root.pointer(ptr)
}

/// Check `v` against the schema at `pointer` (`#` for the root) of `root`.
/// The error names the path in `v` (`$.graders[2].trace`).
pub fn check(root: &Value, pointer: &str, v: &Value) -> Result<(), String> {
    let s = resolve(root, pointer).ok_or_else(|| format!("no schema at {pointer}"))?;
    walk(root, s, v, "$")
}

fn type_ok(t: &str, v: &Value) -> bool {
    match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        "integer" => v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0),
        "number" => v.is_number(),
        _ => false,
    }
}

fn walk(root: &Value, s: &Value, v: &Value, path: &str) -> Result<(), String> {
    let s = match s {
        Value::Bool(true) => return Ok(()),
        Value::Bool(false) => return Err(format!("{path}: not allowed")),
        Value::Object(m) => m,
        _ => return Err(format!("{path}: the schema is not a schema")),
    };
    if let Some(r) = s.get("$ref").and_then(Value::as_str) {
        let target = resolve(root, r).ok_or_else(|| format!("{path}: {r} does not resolve"))?;
        walk(root, target, v, path)?;
    }
    match s.get("type") {
        Some(Value::String(t)) if !type_ok(t, v) => return Err(format!("{path}: must be {t}")),
        Some(Value::Array(ts)) if !ts.iter().any(|t| t.as_str().is_some_and(|t| type_ok(t, v))) => {
            return Err(format!("{path}: has the wrong type"));
        }
        _ => {}
    }
    if let Some(Value::Array(allowed)) = s.get("enum")
        && !allowed.contains(v)
    {
        return Err(format!(
            "{path}: must be one of {}",
            Value::Array(allowed.clone())
        ));
    }
    if let Some(c) = s.get("const")
        && c != v
    {
        return Err(format!("{path}: must be {c}"));
    }
    combinators(root, s, v, path)?;
    if let Some(text) = v.as_str() {
        string(s, text, path)?;
    }
    if let Some(x) = v.as_f64() {
        let num = |k: &str| s.get(k).and_then(Value::as_f64);
        if num("minimum").is_some_and(|m| x < m) || num("maximum").is_some_and(|m| x > m) {
            return Err(format!("{path}: {x} is out of range"));
        }
    }
    if let Some(list) = v.as_array() {
        array(root, s, list, path)?;
    }
    if let Some(obj) = v.as_object() {
        object(root, s, obj, path)?;
    }
    Ok(())
}

fn combinators(root: &Value, s: &Map<String, Value>, v: &Value, path: &str) -> Result<(), String> {
    let branches = |k: &str| {
        s.get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    for b in branches("allOf") {
        walk(root, &b, v, path)?;
    }
    let any = branches("anyOf");
    if !any.is_empty() && !any.iter().any(|b| walk(root, b, v, path).is_ok()) {
        return Err(format!("{path}: matches none of the allowed forms"));
    }
    let one = branches("oneOf");
    if !one.is_empty() {
        let results: Vec<Result<(), String>> = one.iter().map(|b| walk(root, b, v, path)).collect();
        match results.iter().filter(|r| r.is_ok()).count() {
            1 => {}
            0 => {
                // The closest branch's error is the most useful one: the one
                // that got deepest into the value.
                let best = results
                    .into_iter()
                    .filter_map(Result::err)
                    .max_by_key(|e| e.split(':').next().unwrap_or_default().len())
                    .unwrap_or_default();
                return Err(best);
            }
            _ => {
                return Err(format!(
                    "{path}: matches more than one of the allowed forms"
                ));
            }
        }
    }
    if let Some(n) = s.get("not")
        && walk(root, n, v, path).is_ok()
    {
        return Err(format!("{path}: matches a form that is not allowed"));
    }
    Ok(())
}

fn string(s: &Map<String, Value>, text: &str, path: &str) -> Result<(), String> {
    let n = text.chars().count() as u64;
    let count = |k: &str| s.get(k).and_then(Value::as_u64);
    if count("minLength").is_some_and(|m| n < m) || count("maxLength").is_some_and(|m| n > m) {
        return Err(format!("{path}: the length {n} is out of range"));
    }
    if let Some(p) = s.get("pattern").and_then(Value::as_str) {
        let re = regex::Regex::new(p).map_err(|e| format!("{path}: bad pattern {p}: {e}"))?;
        if !re.is_match(text) {
            return Err(format!("{path}: '{text}' does not match {p}"));
        }
    }
    Ok(())
}

fn array(root: &Value, s: &Map<String, Value>, list: &[Value], path: &str) -> Result<(), String> {
    let n = list.len() as u64;
    let count = |k: &str| s.get(k).and_then(Value::as_u64);
    if count("minItems").is_some_and(|m| n < m) || count("maxItems").is_some_and(|m| n > m) {
        return Err(format!("{path}: {n} items is out of range"));
    }
    if s.get("uniqueItems") == Some(&Value::Bool(true))
        && list.iter().enumerate().any(|(i, x)| list[..i].contains(x))
    {
        return Err(format!("{path}: repeats an item"));
    }
    if let Some(item) = s.get("items") {
        for (i, x) in list.iter().enumerate() {
            walk(root, item, x, &format!("{path}[{i}]"))?;
        }
    }
    Ok(())
}

fn object(
    root: &Value,
    s: &Map<String, Value>,
    obj: &Map<String, Value>,
    path: &str,
) -> Result<(), String> {
    let n = obj.len() as u64;
    let count = |k: &str| s.get(k).and_then(Value::as_u64);
    if count("minProperties").is_some_and(|m| n < m)
        || count("maxProperties").is_some_and(|m| n > m)
    {
        return Err(format!("{path}: {n} keys is out of range"));
    }
    for k in s
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(k) = k.as_str()
            && !obj.contains_key(k)
        {
            return Err(format!("{path}: '{k}' is required"));
        }
    }
    let props = s.get("properties").and_then(Value::as_object);
    for (k, x) in obj {
        let at = format!("{path}.{k}");
        if let Some(names) = s.get("propertyNames") {
            walk(root, names, &Value::String(k.clone()), &at)?;
        }
        match props.and_then(|p| p.get(k)) {
            Some(ps) => walk(root, ps, x, &at)?,
            None => match s.get("additionalProperties") {
                Some(Value::Bool(false)) => return Err(format!("{at}: unknown key")),
                Some(extra) => walk(root, extra, x, &at)?,
                None => {}
            },
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_vocabulary_is_checked() {
        let root = json!({
            "$defs": {"name": {"type": "string", "pattern": "^[a-z]+$"}},
            "type": "object",
            "additionalProperties": false,
            "required": ["a"],
            "properties": {
                "a": {"$ref": "#/$defs/name"},
                "b": {"oneOf": [{"type": "integer", "minimum": 1}, {"enum": ["x"]}]},
                "c": {"type": "array", "items": {"const": 1}, "uniqueItems": true, "maxItems": 2},
                "d": {"allOf": [{"type": "string"}, {"not": {"enum": ["admin"]}}]},
                "e": {"type": "object", "propertyNames": {"pattern": "^k"}, "minProperties": 1}
            }
        });
        assert!(unsupported(&root).is_empty());
        let ok = json!({"a": "abc", "b": 2, "c": [1], "d": "x", "e": {"k1": 0}});
        assert_eq!(check(&root, "#", &ok), Ok(()));
        for bad in [
            json!({}),
            json!({"a": "ABC"}),
            json!({"a": "a", "z": 1}),
            json!({"a": "a", "b": 0}),
            json!({"a": "a", "c": [1, 1]}),
            json!({"a": "a", "c": [2]}),
            json!({"a": "a", "d": "admin"}),
            json!({"a": "a", "e": {}}),
            json!({"a": "a", "e": {"x": 1}}),
        ] {
            assert!(check(&root, "#", &bad).is_err(), "{bad}");
        }
        assert_eq!(check(&root, "#/$defs/name", &json!("q")), Ok(()));
    }

    #[test]
    fn unknown_keywords_and_refs_are_reported() {
        let s = json!({"properties": {"a": {"if": {}, "$ref": "#/$defs/nope", "pattern": "("}}});
        let u = unsupported(&s);
        assert_eq!(u.len(), 3, "{u:?}");
    }
}
