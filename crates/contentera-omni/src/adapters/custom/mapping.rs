//! Substitution is single-pass and confined to whole JSON values.
use crate::{OmniError, PublishRequest, Published, Result, urlcheck::parse_public_url};
use serde_json::{Value, json};

pub(super) fn validate(template: &Value, response: &Value) -> Result<()> {
    if !template.is_object() || template.to_string().len() > 65536 {
        return Err(OmniError::invalid(
            "payload must be a JSON object up to 64 KiB",
        ));
    }
    let mut probe = template.clone();
    render(&mut probe, None)?;
    let Some(map) = response.as_object() else {
        return Err(OmniError::invalid("response mapping required"));
    };
    if !map.contains_key("external_id")
        || map
            .keys()
            .any(|k| !matches!(k.as_str(), "external_id" | "url"))
    {
        return Err(OmniError::invalid(
            "response needs external_id and optionally url",
        ));
    }
    for path in map.values() {
        let valid = path
            .as_str()
            .and_then(|s| s.strip_prefix("$."))
            .is_some_and(|s| {
                s.len() <= 256
                    && s.split('.').all(|part| {
                        !part.is_empty()
                            && part
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                    })
            });
        if !valid {
            return Err(OmniError::invalid(
                "expected a response path such as $.data.id",
            ));
        }
    }
    Ok(())
}

fn marker(s: &str) -> bool {
    s.contains("{{") || s.contains("}}")
}

pub(super) fn render(value: &mut Value, post: Option<&PublishRequest>) -> Result<()> {
    let mut remaining = 1024 * 1024;
    substitute(value, post, 0, &mut remaining)
}

fn substitute(
    value: &mut Value,
    post: Option<&PublishRequest>,
    depth: usize,
    remaining: &mut usize,
) -> Result<()> {
    if depth > 16 {
        return Err(OmniError::invalid("payload nesting exceeds 16 levels"));
    }
    match value {
        Value::Array(a) => {
            for v in a {
                substitute(v, post, depth + 1, remaining)?
            }
        }
        Value::Object(obj) => {
            for (key, v) in obj {
                if marker(key) {
                    return Err(OmniError::invalid("payload keys must be static"));
                }
                substitute(v, post, depth + 1, remaining)?;
            }
        }
        Value::String(s) if marker(s) => {
            *value = match s.as_str() {
                "{{post.title}}" => json!(post.and_then(|p| p.title.as_ref())),
                "{{post.body}}" => json!(post.map(|p| &p.text)),
                "{{post.link}}" => json!(post.and_then(|p| p.link.as_ref())),
                "{{post.media}}" => json!(post.map(|p| &p.media)),
                "{{delivery.idempotency_key}}" => json!(post.map(|p| &p.idempotency_key)),
                _ => return Err(OmniError::invalid("unknown or partial payload placeholder")),
            };
            // Stop repeated placeholders from multiplying a large body before encoding.
            *remaining = remaining
                .checked_sub(value.to_string().len())
                .ok_or_else(|| OmniError::invalid("custom payload exceeds 1 MiB"))?;
        }
        _ => {}
    }
    Ok(())
}

fn lookup<'a>(data: &'a Value, path: &str) -> Option<&'a Value> {
    path.strip_prefix("$.")?
        .split('.')
        .try_fold(data, |v, key| match v {
            Value::Array(a) => a.get(key.parse::<usize>().ok()?),
            _ => v.get(key),
        })
}

pub(super) fn extract(data: &Value, paths: &Value, token: Option<&str>) -> Option<Published> {
    let external_id = match lookup(data, paths["external_id"].as_str()?)? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) if n.is_u64() || n.is_i64() => n.to_string(),
        _ => return None,
    };
    if external_id.is_empty()
        || external_id.len() > 512
        || external_id.chars().any(char::is_control)
        || token.is_some_and(|t| external_id.contains(t))
    {
        return None;
    }
    // An optional bad link must not obscure an otherwise confirmed publication.
    let url = paths["url"]
        .as_str()
        .and_then(|p| lookup(data, p))
        .and_then(Value::as_str)
        .filter(|u| u.len() <= 2048 && !token.is_some_and(|t| u.contains(t)))
        .and_then(|u| parse_public_url(u, false).ok())
        .map(|u| u.to_string());
    Some(Published { external_id, url })
}
