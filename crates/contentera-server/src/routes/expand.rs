//! `?expand=` on `GET /items/{collection}` and `GET /items/{collection}/{id}`:
//! related items embedded in the answer.
//!
//! Relations are the ones the GraphQL adapter knows
//! ([`contentera_graphql::relations`]): typed relations (ADR-019) and the
//! convention (a `uuid` field `<collection>_id` references that collection).
//! `expand=author` (many-to-one, the related item or `null`),
//! `expand=articles` / `expand=post_by_author_id` (one-to-many, an array) and
//! `expand=tags` (many-to-many: the id list is replaced by the items, in link
//! order, leaving out those the caller may not see). They work the same
//! whichever store (typed table or flex, ADR-008) either side lives in, because
//! every related read is one more read through the enforcement point with the
//! caller's own permissions, field list, row filter and workflow visibility on
//! the *related* collection. A relation the caller may not read fails the
//! request (REST has no per-field errors; GraphQL reports it on the field).
//!
//! The loads are batched: one read per expanded relation per request, never
//! one per row. One level only; no nested expansion.

use std::collections::{BTreeSet, HashMap};

use contentera_auth::Accountability;
use contentera_graphql::relations::Relations;
use contentera_query::{Filter, MAX_IN_VALUES, MAX_LIMIT, QueryError, Record, SortSpec};
use serde_json::{Value, json};

use crate::{enforce::ReadParams, error::ApiError, state::AppState};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expansion {
    /// `source.fk` references `target.id`; the answer key is `name` (= target).
    ToOne {
        name: String,
        fk: String,
        target: String,
    },
    /// `source.fk` (on `source`) references this collection's `id`.
    ToMany {
        name: String,
        source: String,
        fk: String,
    },
    /// The id list under `name` (a many-to-many relation) is replaced by the
    /// `target` items.
    ToList { name: String, target: String },
}

impl Expansion {
    pub fn name(&self) -> &str {
        match self {
            Expansion::ToOne { name, .. }
            | Expansion::ToMany { name, .. }
            | Expansion::ToList { name, .. } => name,
        }
    }

    /// The field of the parent row the load needs.
    fn join_field(&self) -> &str {
        match self {
            Expansion::ToOne { fk, .. } => fk,
            Expansion::ToMany { .. } => "id",
            Expansion::ToList { name, .. } => name,
        }
    }
}

/// Resolve the names of `expand=a,b` against the relations of `collection`.
pub fn parse(st: &AppState, collection: &str, raw: &str) -> Result<Vec<Expansion>, ApiError> {
    let names: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let snapshot = st.schema.snapshot();
    let relations = Relations::new(&snapshot, st.graphql.options().infer_relations);
    let mut out: Vec<Expansion> = Vec::new();
    for n in names {
        let found = relations
            .m2o_of(collection)
            .iter()
            .find(|r| r.name == n)
            .map(|r| Expansion::ToOne {
                name: r.name.clone(),
                fk: r.fk.clone(),
                target: r.target.clone(),
            })
            .or_else(|| {
                relations
                    .o2m_of(collection)
                    .iter()
                    .find(|r| r.name == n)
                    .map(|r| Expansion::ToMany {
                        name: r.name.clone(),
                        source: r.source.clone(),
                        fk: r.fk.clone(),
                    })
            })
            .or_else(|| {
                relations
                    .m2m_of(collection)
                    .iter()
                    .find(|r| r.name == n)
                    .map(|r| Expansion::ToList {
                        name: r.name.clone(),
                        target: r.target.clone(),
                    })
            });
        let Some(e) = found else {
            let known: Vec<&str> = relations
                .m2o_of(collection)
                .iter()
                .map(|r| r.name.as_str())
                .chain(relations.o2m_of(collection).iter().map(|r| r.name.as_str()))
                .chain(relations.m2m_of(collection).iter().map(|r| r.name.as_str()))
                .collect();
            return Err(ApiError::BadRequest(format!(
                "unknown relation '{n}' of '{collection}' (expandable: {})",
                if known.is_empty() {
                    "none".to_string()
                } else {
                    known.join(", ")
                }
            )));
        };
        if !out.iter().any(|x| x.name() == e.name()) {
            out.push(e);
        }
    }
    Ok(out)
}

/// The `fields` to read for the parent so that every join key is there, and
/// the join keys the caller did not ask for (removed again after loading).
pub fn plan_fields(
    fields: Option<Vec<String>>,
    exps: &[Expansion],
) -> (Option<Vec<String>>, Vec<String>) {
    let Some(mut fields) = fields else {
        return (None, Vec::new());
    };
    let mut extra = Vec::new();
    for e in exps {
        let j = e.join_field();
        if !fields.iter().any(|f| f == j) {
            fields.push(j.to_string());
            // A many-to-many list is replaced by its items under the same key.
            if j != e.name() {
                extra.push(j.to_string());
            }
        }
    }
    (Some(fields), extra)
}

fn in_filter(field: &str, values: &[String]) -> Result<Filter, ApiError> {
    Ok(Filter::from_json(&json!({ field: { "_in": values } }))?)
}

/// The items of `target` with these ids that the caller may read, by id
/// (one read per 1000 ids).
async fn load_by_id(
    st: &AppState,
    who: &Accountability,
    target: &str,
    ids: &[String],
) -> Result<HashMap<String, Record>, ApiError> {
    let mut found: HashMap<String, Record> = HashMap::new();
    for chunk in ids.chunks(MAX_IN_VALUES) {
        let out = st
            .enforcer()
            .read(
                who,
                target,
                ReadParams {
                    filter: Some(in_filter("id", chunk)?),
                    limit: Some(u32::try_from(chunk.len()).unwrap_or(MAX_LIMIT)),
                    ..Default::default()
                },
            )
            .await?;
        for r in out.rows {
            if let Some(Value::String(id)) = r.get("id") {
                found.insert(id.clone(), r);
            }
        }
    }
    Ok(found)
}

/// Load every expansion for `rows` and embed it; then drop the `extra` join
/// keys the caller did not ask for.
pub async fn apply(
    st: &AppState,
    who: &Accountability,
    rows: &mut [Record],
    exps: &[Expansion],
    extra: &[String],
) -> Result<(), ApiError> {
    let max_rows = st.graphql.options().max_relation_rows;
    for e in exps {
        // distinct join values, in first-seen order
        let mut keys: Vec<String> = Vec::new();
        let mut seen = BTreeSet::new();
        for r in rows.iter() {
            let values: Vec<&str> = match r.get(e.join_field()) {
                Some(Value::String(v)) => vec![v.as_str()],
                Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
                _ => continue,
            };
            for v in values {
                if seen.insert(v.to_string()) {
                    keys.push(v.to_string());
                }
            }
        }
        match e {
            Expansion::ToList { name, target } => {
                let found = load_by_id(st, who, target, &keys).await?;
                for r in rows.iter_mut() {
                    let items: Vec<Value> = match r.get(name.as_str()) {
                        Some(Value::Array(ids)) => ids
                            .iter()
                            .filter_map(|id| id.as_str().and_then(|id| found.get(id)))
                            .cloned()
                            .map(Value::Object)
                            .collect(),
                        _ => continue,
                    };
                    r.insert(name.clone(), Value::Array(items));
                }
            }
            Expansion::ToOne { name, target, .. } => {
                let found = load_by_id(st, who, target, &keys).await?;
                for r in rows.iter_mut() {
                    let rel = match r.get(e.join_field()) {
                        Some(Value::String(v)) => found.get(v).cloned().map(Value::Object),
                        _ => None,
                    };
                    r.insert(name.clone(), rel.unwrap_or(Value::Null));
                }
            }
            Expansion::ToMany {
                name, source, fk, ..
            } => {
                let mut grouped: HashMap<String, Vec<Value>> = HashMap::new();
                let mut total = 0usize;
                for chunk in keys.chunks(MAX_IN_VALUES) {
                    let mut offset = 0u64;
                    loop {
                        let out = st
                            .enforcer()
                            .read(
                                who,
                                source,
                                ReadParams {
                                    filter: Some(in_filter(fk, chunk)?),
                                    sort: vec![SortSpec::asc("created_at"), SortSpec::asc("id")],
                                    limit: Some(MAX_LIMIT),
                                    offset,
                                    ..Default::default()
                                },
                            )
                            .await?;
                        let n = out.rows.len();
                        total += n;
                        if total > max_rows {
                            return Err(QueryError::LimitExceeded(format!(
                                "expanding '{name}' would read more than {max_rows} related items (CONTENTERA_GRAPHQL_MAX_RELATION_ROWS)"
                            ))
                            .into());
                        }
                        for r in out.rows {
                            if let Some(Value::String(parent)) = r.get(fk.as_str()) {
                                grouped
                                    .entry(parent.clone())
                                    .or_default()
                                    .push(Value::Object(r));
                            }
                        }
                        if n < MAX_LIMIT as usize {
                            break;
                        }
                        offset += n as u64;
                    }
                }
                for r in rows.iter_mut() {
                    let list = match r.get("id") {
                        Some(Value::String(id)) => grouped.get(id).cloned().unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    r.insert(name.clone(), Value::Array(list));
                }
            }
        }
    }
    for r in rows.iter_mut() {
        for f in extra {
            r.remove(f);
        }
    }
    Ok(())
}
