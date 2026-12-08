//! Opaque keyset cursors for the protocol adapters.
//!
//! A cursor says "continue after the row with these order-key values". It is
//! the base64url of `{"o": ["views-", "id+"], "v": [<values>]}`: the order it
//! belongs to (the sort keys and the implicit `id` tie-break, with direction)
//! and the values of the last row of the previous page. A cursor taken from
//! another sort is refused instead of silently paging in the wrong order.
//!
//! Cursors are **not signed**: they hold nothing but values of fields the
//! caller sorted by (and therefore may read), and the only thing a forged one
//! can do is start the page elsewhere in rows the caller could filter to
//! anyway. Permissions never depend on them.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value as Json, json};

use crate::{
    error::{QueryError, Result},
    ir::SortSpec,
};

/// Longest cursor string accepted.
pub const MAX_CURSOR_LEN: usize = 4096;

/// The order a read with `sort` really has: the sort keys, then `id` ascending
/// unless `id` is already a key. Each entry is `field` plus `+` / `-`.
pub fn signature(sort: &[SortSpec]) -> Vec<String> {
    let mut sig: Vec<String> = sort
        .iter()
        .map(|s| format!("{}{}", s.field, if s.desc { '-' } else { '+' }))
        .collect();
    if !sort.iter().any(|s| s.field == "id") {
        sig.push("id+".to_string());
    }
    sig
}

/// The cursor string for the page after the one that ended at `values`
/// (`Output::next`) of a read with `sort`.
pub fn encode(sort: &[SortSpec], values: &[Json]) -> String {
    let doc = json!({ "o": signature(sort), "v": values });
    URL_SAFE_NO_PAD.encode(doc.to_string())
}

/// The `ReadOp::after` values of `token`, for a read with `sort`.
pub fn decode(token: &str, sort: &[SortSpec]) -> Result<Vec<Json>> {
    let bad = |why: &str| QueryError::InvalidOperation(format!("invalid cursor: {why}"));
    if token.len() > MAX_CURSOR_LEN {
        return Err(bad("too long"));
    }
    let raw = URL_SAFE_NO_PAD
        .decode(token.trim())
        .map_err(|_| bad("not a cursor"))?;
    let doc: Json = serde_json::from_slice(&raw).map_err(|_| bad("not a cursor"))?;
    let order = doc.get("o").and_then(Json::as_array);
    let values = doc.get("v").and_then(Json::as_array);
    let (Some(order), Some(values)) = (order, values) else {
        return Err(bad("not a cursor"));
    };
    let want = signature(sort);
    let same = order.len() == want.len()
        && order
            .iter()
            .zip(&want)
            .all(|(a, b)| a.as_str() == Some(b.as_str()));
    if !same {
        return Err(bad(
            "it belongs to a different sort order; start again without 'after'",
        ));
    }
    if values.len() != want.len() {
        return Err(bad("not a cursor"));
    }
    Ok(values.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_order_check() {
        let sort = vec![SortSpec::desc("views")];
        let vals = vec![json!(7), json!("0194c0de-0000-7000-8000-000000000001")];
        let t = encode(&sort, &vals);
        assert_eq!(decode(&t, &sort).unwrap(), vals);
        // another sort, or the same field the other way round, is refused
        assert!(decode(&t, &[SortSpec::asc("views")]).is_err());
        assert!(decode(&t, &[]).is_err());
        // garbage
        assert!(decode("%%%", &sort).is_err());
        assert!(decode(&URL_SAFE_NO_PAD.encode("{}"), &sort).is_err());
    }

    #[test]
    fn id_in_the_sort_is_not_repeated() {
        assert_eq!(signature(&[]), vec!["id+"]);
        assert_eq!(signature(&[SortSpec::desc("id")]), vec!["id-"]);
        assert_eq!(
            signature(&[SortSpec::asc("a"), SortSpec::desc("b")]),
            vec!["a+", "b-", "id+"]
        );
    }
}
