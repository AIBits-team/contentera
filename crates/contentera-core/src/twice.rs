//! `Option<Option<T>>` in a form that keeps "clear it" (`Some(None)`) apart
//! from "leave it alone" (`None`): a list with one entry or none. For
//! `#[serde(with = "contentera_core::twice")]`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub fn serialize<S: Serializer, T: Serialize>(
    value: &Option<Option<T>>,
    s: S,
) -> Result<S::Ok, S::Error> {
    s.collect_seq(value)
}

pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Ok(Vec::deserialize(d)?.pop())
}
