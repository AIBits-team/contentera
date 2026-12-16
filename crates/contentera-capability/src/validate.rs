//! Checking arguments against a capability's input schema.
//!
//! Supports the subset of JSON Schema the capability schemas use: `type`
//! (one or a list), `properties`, `required`, `additionalProperties` (bool or
//! schema), `items`, `enum`, `minimum`, `maximum`, `minLength`, `maxLength`,
//! `minItems`, `maxItems`. Other keywords (`format`, `pattern`,
//! `description`, ...) are annotations here; providers parse values fully.

use serde_json::Value;

/// Check `v` against `schema`; the error names the path (`args.limit`).
pub fn check(schema: &Value, v: &Value) -> Result<(), String> {
    walk(schema, v, "args")
}

fn type_ok(t: &str, v: &Value) -> bool {
    match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        "integer" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        _ => true,
    }
}

fn walk(s: &Value, v: &Value, path: &str) -> Result<(), String> {
    let Some(s) = s.as_object() else {
        return Ok(()); // `true` / `{}`: anything
    };
    match s.get("type") {
        Some(Value::String(t)) if !type_ok(t, v) => {
            return Err(format!("{path} must be of type {t}"));
        }
        Some(Value::Array(ts)) if !ts.iter().any(|t| t.as_str().is_some_and(|t| type_ok(t, v))) => {
            return Err(format!("{path} has the wrong type"));
        }
        _ => {}
    }
    if let Some(Value::Array(allowed)) = s.get("enum")
        && !allowed.contains(v)
    {
        return Err(format!(
            "{path} must be one of {}",
            Value::Array(allowed.clone())
        ));
    }
    let num = |k: &str| s.get(k).and_then(Value::as_f64);
    if let Some(x) = v.as_f64() {
        if let Some(min) = num("minimum")
            && x < min
        {
            return Err(format!("{path} must be at least {min}"));
        }
        if let Some(max) = num("maximum")
            && x > max
        {
            return Err(format!("{path} must be at most {max}"));
        }
    }
    let count = |k: &str| s.get(k).and_then(Value::as_u64).map(|n| n as usize);
    if let Some(text) = v.as_str() {
        let n = text.chars().count();
        if let Some(min) = count("minLength")
            && n < min
        {
            return Err(format!("{path} must have at least {min} characters"));
        }
        if let Some(max) = count("maxLength")
            && n > max
        {
            return Err(format!("{path} must have at most {max} characters"));
        }
    }
    if let Some(list) = v.as_array() {
        if let Some(min) = count("minItems")
            && list.len() < min
        {
            return Err(format!("{path} must have at least {min} item(s)"));
        }
        if let Some(max) = count("maxItems")
            && list.len() > max
        {
            return Err(format!("{path} must have at most {max} items"));
        }
        if let Some(item) = s.get("items") {
            for (i, x) in list.iter().enumerate() {
                walk(item, x, &format!("{path}[{i}]"))?;
            }
        }
    }
    if let Some(obj) = v.as_object() {
        if let Some(Value::Array(req)) = s.get("required") {
            for k in req.iter().filter_map(Value::as_str) {
                if !obj.contains_key(k) {
                    return Err(format!("{path}.{k} is required"));
                }
            }
        }
        let props = s.get("properties").and_then(Value::as_object);
        for (k, x) in obj {
            match props.and_then(|p| p.get(k)) {
                Some(ps) => walk(ps, x, &format!("{path}.{k}"))?,
                None => match s.get("additionalProperties") {
                    Some(Value::Bool(false)) => {
                        return Err(format!("{path}.{k} is not a known argument"));
                    }
                    Some(extra @ Value::Object(_)) => walk(extra, x, &format!("{path}.{k}"))?,
                    _ => {}
                },
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_subset_is_checked() {
        let s = json!({
            "type": "object",
            "properties": {
                "collection": {"type": "string", "maxLength": 5},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100},
                "status": {"type": "string", "enum": ["a", "b"]},
                "ops": {"type": "array", "minItems": 1, "items": {"type": "object"}},
                "n": {"type": ["string", "null"]}
            },
            "required": ["collection"],
            "additionalProperties": false
        });
        assert!(check(&s, &json!({"collection": "x", "limit": 5, "n": null})).is_ok());
        for bad in [
            json!({}),
            json!({"collection": 1}),
            json!({"collection": "toolong"}),
            json!({"collection": "x", "limit": 0}),
            json!({"collection": "x", "limit": 1.5}),
            json!({"collection": "x", "status": "c"}),
            json!({"collection": "x", "ops": []}),
            json!({"collection": "x", "ops": [1]}),
            json!({"collection": "x", "n": 3}),
            json!({"collection": "x", "bogus": true}),
            json!([1]),
        ] {
            assert!(check(&s, &bad).is_err(), "{bad}");
        }
        let e = check(&s, &json!({"collection": "x", "limit": 101})).unwrap_err();
        assert_eq!(e, "args.limit must be at most 100");
        // additionalProperties: true / absent accepts anything
        assert!(check(&json!({"type": "object"}), &json!({"a": 1})).is_ok());
    }
}
