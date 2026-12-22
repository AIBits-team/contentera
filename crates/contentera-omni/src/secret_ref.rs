//! Channel credentials that name a stored secret instead of carrying a value:
//! `{"bot_token": {"secret_ref": "integrations/news"}}`.
//!
//! The channel keeps the reference. The value is looked up for every platform
//! call, so replacing or disabling the secret takes effect at once. A lookup
//! succeeds only when a vault operator bound the secret to this channel kind
//! and to the destination in the channel's config: someone who may edit
//! channels cannot send the secret anywhere else.

use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{
    adapters::Adapters,
    channel::Kind,
    error::{OmniError, Result},
    urlcheck::{origin, parse_public_url},
    vault::Vault,
};

const FIELD: &str = "secret_ref";
/// The destination of kinds whose config names none: the token itself decides
/// the account, and it is only ever sent to the platform's fixed host.
const ACCOUNT: &str = "account";

/// The consumer name of a channel kind in a binding.
pub fn consumer(kind: Kind) -> String {
    format!("omni.{kind}")
}

/// The config key that decides where a channel's credentials act.
fn destination_key(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Telegram => Some("chat_id"),
        Kind::Facebook => Some("page_id"),
        Kind::Mastodon => Some("instance_url"),
        Kind::LinkedIn => Some("author"),
        Kind::Zalo => Some("user_id"),
        Kind::CustomHttp => Some("endpoint"),
        Kind::X | Kind::YouTube | Kind::TikTok => None,
    }
}

/// The spelling of `destination` that a normalised channel config has, for a
/// binding of `consumer`. The server's own destination rules (approved
/// endpoints, no private addresses) still apply when a channel is used.
pub fn canonical_destination(consumer: &str, destination: &str) -> Result<String> {
    let kind = consumer
        .strip_prefix("omni.")
        .and_then(Kind::parse)
        .ok_or_else(|| OmniError::invalid("unknown secret consumer"))?;
    let raw = destination.trim();
    if raw.is_empty() || raw.len() > 2048 || raw.chars().any(|c| c.is_whitespace()) {
        return Err(OmniError::invalid("invalid destination"));
    }
    let url = || {
        let url = parse_public_url(raw, true).map_err(OmniError::invalid)?;
        if url.query().is_some() || url.fragment().is_some() {
            return Err(OmniError::invalid(
                "the destination cannot have a query or fragment",
            ));
        }
        Ok(url)
    };
    match kind {
        Kind::CustomHttp => Ok(url()?.to_string()),
        Kind::Mastodon => Ok(origin(&url()?)),
        _ if destination_key(kind).is_none() && raw != ACCOUNT => Err(OmniError::invalid(
            "the destination of this consumer is always 'account'",
        )),
        _ => Ok(raw.to_string()),
    }
}

/// The path in `{"secret_ref": path}`; `None` for any other value.
fn reference(value: &Value) -> Option<&str> {
    let object = value.as_object().filter(|o| o.len() == 1)?;
    object.get(FIELD)?.as_str()
}

/// `credentials` with every reference replaced by its value.
pub(crate) async fn resolve(
    vault: &Vault,
    adapters: &Adapters,
    kind: Kind,
    config: &Value,
    credentials: &Value,
) -> Result<Value> {
    let Some(fields) = credentials.as_object() else {
        return Ok(credentials.clone());
    };
    if !fields.values().any(|v| reference(v).is_some()) {
        return Ok(credentials.clone());
    }
    // The destination comes from the normalised config, the one the adapter
    // will use. Normalising needs credentials, so random text stands in.
    let stand_in: Map<String, Value> = fields
        .iter()
        .map(|(k, v)| match reference(v) {
            Some(_) => (k.clone(), Value::String(Uuid::new_v4().to_string())),
            None => (k.clone(), v.clone()),
        })
        .collect();
    let config = adapters.normalize(kind, config, &Value::Object(stand_in))?;
    let destination = match destination_key(kind) {
        Some(key) => config[key].as_str().unwrap_or_default(),
        None => ACCOUNT,
    };
    let consumer = consumer(kind);
    let mut out = fields.clone();
    for value in out.values_mut() {
        if let Some(path) = reference(value) {
            let secret = vault.bound(path, &consumer, destination).await?;
            // A value piped from a file usually ends with a newline; no
            // platform token does.
            *value = Value::String(secret.trim_end_matches(['\r', '\n']).to_string());
        }
    }
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_have_one_spelling() {
        let ok = |c: &str, d: &str| canonical_destination(c, d).unwrap();
        assert_eq!(
            ok("omni.custom_http", "https://Hooks.Example.com:443/in"),
            "https://hooks.example.com/in"
        );
        assert_eq!(
            ok("omni.mastodon", "https://social.example/@news"),
            "https://social.example"
        );
        assert_eq!(ok("omni.telegram", " @news "), "@news");
        assert_eq!(ok("omni.x", "account"), "account");
    }

    #[test]
    fn unusable_bindings_are_refused() {
        for (c, d) in [
            ("omni.unknown", "a"),
            ("telegram", "@news"),
            ("omni.telegram", ""),
            ("omni.telegram", "a b"),
            ("omni.x", "someone"),
            ("omni.custom_http", "https://h.example/in?to=x"),
            ("omni.custom_http", "https://user:pw@h.example/in"),
            ("omni.mastodon", "social.example"),
        ] {
            assert!(canonical_destination(c, d).is_err(), "{c} {d}");
        }
    }
}
