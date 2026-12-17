//! Size limits on tool results: long string values are cut, and a list of
//! items is cut at the item boundary once the serialised result would exceed
//! the byte budget. Every cut is reported in the result, so an agent knows it
//! is not seeing everything and how to ask for less.

use serde_json::{Value, json};

/// Default cap on the serialised size of one result (64 KiB).
pub const DEFAULT_MAX_RESULT_BYTES: usize = 64 * 1024;
/// Default cap on the length of one string value inside a result.
pub const DEFAULT_MAX_VALUE_CHARS: usize = 4000;

/// The size limits of one result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most bytes of one serialised result.
    pub max_result_bytes: usize,
    /// Longest string value inside a result before it is cut.
    pub max_value_chars: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_result_bytes: DEFAULT_MAX_RESULT_BYTES,
            max_value_chars: DEFAULT_MAX_VALUE_CHARS,
        }
    }
}

/// Keep a single result under the byte budget by cutting long strings,
/// progressively shorter, and say so.
pub fn limit(v: Value, limits: Limits) -> Value {
    let max = limits.max_result_bytes;
    let size = |v: &Value| serde_json::to_vec(v).map(|b| b.len()).unwrap_or(0);
    if size(&v) <= max {
        return v;
    }
    let mut chars = limits.max_value_chars;
    loop {
        let mut cut = v.clone();
        clip_strings(&mut cut, chars);
        if size(&cut) <= max || chars <= 64 {
            if let Value::Object(m) = &mut cut {
                m.insert("truncated".into(), json!(true));
                m.insert(
                    "notes".into(),
                    json!([format!(
                        "The result exceeded {max} bytes; long text values were cut to {chars} characters."
                    )]),
                );
            }
            return cut;
        }
        chars /= 2;
    }
}

/// Cut every string longer than `max_chars` characters (recursively), adding
/// a visible marker. Returns how many values were cut.
pub fn clip_strings(v: &mut Value, max_chars: usize) -> usize {
    match v {
        Value::String(s) => {
            let total = s.chars().count();
            if total <= max_chars {
                return 0;
            }
            let kept: String = s.chars().take(max_chars).collect();
            *s = format!(
                "{kept}... [truncated by the server: {} more characters]",
                total - max_chars
            );
            1
        }
        Value::Array(list) => list.iter_mut().map(|x| clip_strings(x, max_chars)).sum(),
        Value::Object(map) => map.values_mut().map(|x| clip_strings(x, max_chars)).sum(),
        _ => 0,
    }
}

/// Keep the longest prefix of `items` whose serialised size fits in `budget`
/// bytes. Returns the kept items and whether any were dropped.
pub fn fit_items(items: Vec<Value>, budget: usize) -> (Vec<Value>, bool) {
    let mut used = 2; // "[]"
    let mut kept = Vec::with_capacity(items.len());
    let total = items.len();
    for item in items {
        let size = serde_json::to_vec(&item).map(|b| b.len()).unwrap_or(0) + 1;
        if used + size > budget {
            break;
        }
        used += size;
        kept.push(item);
    }
    let dropped = kept.len() < total;
    (kept, dropped)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn long_strings_are_cut_with_a_marker() {
        let mut v = json!({"a": "x".repeat(10), "b": ["short", "y".repeat(12)], "n": 5});
        assert_eq!(clip_strings(&mut v, 8), 2);
        assert!(
            v["a"]
                .as_str()
                .unwrap()
                .starts_with("xxxxxxxx... [truncated")
        );
        assert!(v["a"].as_str().unwrap().contains("2 more characters"));
        assert_eq!(v["b"][0], "short");
        assert_eq!(v["n"], 5);
        // multi-byte characters are counted, not bytes
        let mut s = json!("ééé");
        assert_eq!(clip_strings(&mut s, 3), 0);
    }

    #[test]
    fn items_are_cut_at_the_budget() {
        let items: Vec<Value> = (0..10)
            .map(|i| json!({"i": i, "pad": "p".repeat(20)}))
            .collect();
        let one = serde_json::to_vec(&items[0]).unwrap().len() + 1;
        let (kept, dropped) = fit_items(items.clone(), 2 + one * 3);
        assert_eq!(kept.len(), 3);
        assert!(dropped);
        let (kept, dropped) = fit_items(items, 1 << 20);
        assert_eq!(kept.len(), 10);
        assert!(!dropped);
    }
}

/// Longest string kept as is in a recorded argument list.
const MAX_RECORDED_CHARS: usize = 200;

/// The arguments of a call as the activity log keeps them: values of keys
/// that look like secrets are removed, long strings are replaced by their
/// length, deep structures are cut.
pub fn summarise_args(v: &Value) -> Value {
    fn walk(v: &Value, depth: usize) -> Value {
        match v {
            Value::String(s) if s.chars().count() > MAX_RECORDED_CHARS => {
                Value::String(format!("<{} characters>", s.chars().count()))
            }
            Value::Array(a) if depth >= 4 => Value::String(format!("<array of {}>", a.len())),
            Value::Object(o) if depth >= 4 => Value::String(format!("<object of {}>", o.len())),
            Value::Array(a) => Value::Array(a.iter().map(|x| walk(x, depth + 1)).collect()),
            Value::Object(o) => Value::Object(
                o.iter()
                    .map(|(k, x)| {
                        let secret = ["password", "secret", "token", "credential"]
                            .iter()
                            .any(|s| k.to_lowercase().contains(s));
                        let x = if secret {
                            Value::String("<removed>".into())
                        } else {
                            walk(x, depth + 1)
                        };
                        (k.clone(), x)
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }
    walk(v, 0)
}

#[cfg(test)]
mod summarise_tests {
    use serde_json::json;

    #[test]
    fn secrets_and_long_values_are_not_recorded() {
        let v = super::summarise_args(&json!({
            "data": {"title": "x".repeat(300), "password": "hunter2"},
            "n": 1
        }));
        assert_eq!(v["data"]["title"], "<300 characters>");
        assert_eq!(v["data"]["password"], "<removed>");
        assert_eq!(v["n"], 1);
    }
}
