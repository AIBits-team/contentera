//! Item ids that work with any database (ADR-036).

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value as Json;
use uuid::Uuid;

use crate::error::{QueryError, Result};

/// The id of one item. Our own collections have UUIDs; a connected database
/// may use whole numbers or text.
///
/// JSON: a number for `Int`, a string for the others. A string in the
/// canonical UUID form (lowercase, with hyphens) reads as `Uuid`; every other
/// string stays the text it is, so that the key of a database with text ids
/// is never rewritten.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ItemKey {
    Uuid(Uuid),
    Int(i64),
    Text(String),
}

impl ItemKey {
    /// The key as a UUID, in any of the forms a UUID is written in.
    pub fn as_uuid(&self) -> Option<Uuid> {
        match self {
            ItemKey::Uuid(u) => Some(*u),
            ItemKey::Text(s) => Uuid::parse_str(s).ok(),
            ItemKey::Int(_) => None,
        }
    }

    /// [`as_uuid`](Self::as_uuid) for a collection whose ids are UUIDs.
    pub fn require_uuid(&self) -> Result<Uuid> {
        self.as_uuid()
            .ok_or_else(|| QueryError::invalid_value("id", "item id must be a UUID"))
    }

    /// The key in a row's `id`; `None` for anything that cannot be one.
    pub fn from_json(v: &Json) -> Option<ItemKey> {
        match v {
            Json::String(s) => Some(ItemKey::from(s.as_str())),
            Json::Number(n) => n.as_i64().map(ItemKey::Int),
            _ => None,
        }
    }
}

impl fmt::Display for ItemKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ItemKey::Uuid(u) => u.fmt(f),
            ItemKey::Int(i) => i.fmt(f),
            ItemKey::Text(s) => f.write_str(s),
        }
    }
}

impl From<Uuid> for ItemKey {
    fn from(u: Uuid) -> Self {
        ItemKey::Uuid(u)
    }
}

impl From<&str> for ItemKey {
    fn from(s: &str) -> Self {
        match Uuid::parse_str(s) {
            Ok(u) if u.to_string() == s => ItemKey::Uuid(u),
            _ => ItemKey::Text(s.to_string()),
        }
    }
}

impl Serialize for ItemKey {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            ItemKey::Uuid(u) => s.collect_str(u),
            ItemKey::Int(i) => s.serialize_i64(*i),
            ItemKey::Text(t) => s.serialize_str(t),
        }
    }
}

impl<'de> Deserialize<'de> for ItemKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        ItemKey::from_json(&Json::deserialize(d)?)
            .ok_or_else(|| de::Error::custom("an item id is a string or a whole number"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn json_round_trips_without_rewriting_a_key() {
        let hyphenated = "0190c2c0-1111-7abc-8def-000000000001";
        for (raw, key) in [
            (
                json!(hyphenated),
                ItemKey::Uuid(Uuid::parse_str(hyphenated).unwrap()),
            ),
            (json!(42), ItemKey::Int(42)),
            (json!("42"), ItemKey::Text("42".into())),
            (json!("sku/7"), ItemKey::Text("sku/7".into())),
            // Text ids that only look like a UUID keep their spelling.
            (
                json!("0190c2c011117abc8def000000000001"),
                ItemKey::Text("0190c2c011117abc8def000000000001".into()),
            ),
            (
                json!(hyphenated.to_uppercase()),
                ItemKey::Text(hyphenated.to_uppercase()),
            ),
        ] {
            let k: ItemKey = serde_json::from_value(raw.clone()).unwrap();
            assert_eq!(k, key);
            assert_eq!(serde_json::to_value(&k).unwrap(), raw);
        }
        for bad in [json!(1.5), json!(null), json!({}), json!([1])] {
            assert!(serde_json::from_value::<ItemKey>(bad).is_err());
        }
    }

    #[test]
    fn uuid_collections_accept_every_spelling_and_nothing_else() {
        let id = Uuid::new_v4();
        assert_eq!(ItemKey::from(id).require_uuid().unwrap(), id);
        let simple = ItemKey::from(id.simple().to_string().as_str());
        assert_eq!(simple.require_uuid().unwrap(), id);
        for k in [ItemKey::Int(1), ItemKey::Text("nope".into())] {
            assert_eq!(k.require_uuid().unwrap_err().code(), "invalid_value");
        }
    }
}
