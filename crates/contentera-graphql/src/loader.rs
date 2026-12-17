//! Relation loading without N+1.
//!
//! The SQL compiler reads one collection per statement (`FieldSelector::Nested`
//! is `not_supported` there), so relations are resolved by the adapter,
//! **batched per request and per level** (the keys are collected by
//! [`crate::batch`], which decides what one batch is without any timing):
//!
//! * many-to-one: all foreign keys requested in one resolution round for the
//!   same target collection and selection become one read
//!   `target.id IN (...)`;
//! * one-to-many: all parent ids of one round become one read
//!   `child.fk IN (...)` (paged through the IR's 1000-row limit), grouped per
//!   parent in memory, then each parent's `offset` / `limit` is applied;
//! * the inverse of a many-to-many: the same, with the filter
//!   `<list>.id IN (...)` across the junction, grouped by the ids of each
//!   row's list.
//!
//! Keys are grouped per relation field: the field's path in the response
//! (aliases included, list indexes left out) is part of the key, so each
//! relation field of the document is one batch of its own, whatever else is
//! loaded at the same time.
//!
//! The number of queries therefore depends on the *depth* of the selection and
//! on the data volume (one more query per 1000 child rows), not on the number
//! of parents. Every read goes through the [`Backend`], so the target's read
//! permission, row filter and field allow-list apply to related records
//! exactly as they do to a direct query.
//!
//! The one-to-many cap ([`crate::GraphqlOptions::max_relation_rows`]) bounds the
//! rows a single batched load may read, that is the rows one relation field
//! reads for all its parents of the request. A list of 100 authors with
//! `articles(limit: 5)` reads *all* articles of those authors (the IR has no
//! per-parent limit), so a request that would read more than the cap fails
//! with `limit_exceeded` instead of exhausting memory.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use async_graphql::futures_util::future::join_all;
use contentera_auth::Accountability;
use contentera_query::{Filter, MAX_IN_VALUES, MAX_LIMIT, Record, SortSpec};
use serde_json::{Value as Json, json};
use uuid::Uuid;

use crate::backend::{Backend, GqlError, ReadParams};

/// A page of items: what a list field resolves to.
#[derive(Debug, Default)]
pub(crate) struct Page {
    pub rows: Vec<Arc<Record>>,
    pub total: Option<u64>,
}

/// Everything of a list request that is the same for all parents.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ListShape {
    /// Canonical JSON of the user's filter (`serde_json` keeps keys sorted).
    pub filter: Option<String>,
    pub sort: Vec<(String, bool)>,
    /// Sorted field names to read (always contains the foreign key).
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum RelKey {
    /// The row of `collection` with this id (many-to-one).
    One {
        /// The relation field's path in the response (see the module docs).
        path: Arc<str>,
        collection: String,
        fields: Arc<Vec<String>>,
        id: Uuid,
    },
    /// The rows of `collection` whose `fk` is `parent` (one-to-many), or,
    /// when `linked`, whose many-to-many list `fk` contains `parent` (the
    /// inverse of a many-to-many).
    Many {
        /// The relation field's path in the response (see the module docs).
        path: Arc<str>,
        collection: String,
        fk: String,
        linked: bool,
        shape: Arc<ListShape>,
        limit: u32,
        offset: u64,
        parent: Uuid,
    },
}

#[derive(Debug, Clone)]
pub(crate) enum RelValue {
    One(Option<Arc<Record>>),
    Many(Arc<Page>),
}

/// The outcome of one key. Failures are per key (never the whole batch), so a
/// relation the caller may not read does not fail its siblings.
pub(crate) type RelOutcome = Result<RelValue, Arc<GqlError>>;

type Keyed = Vec<(RelKey, RelOutcome)>;

/// Run two futures concurrently.
async fn futures2<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output) {
    async_graphql::futures_util::future::join(a, b).await
}

pub(crate) struct RelLoader {
    pub backend: Arc<dyn Backend>,
    pub who: Accountability,
    pub max_rows: usize,
}

impl RelLoader {
    /// Load one batch: every key gets its outcome.
    pub(crate) async fn load(&self, keys: &[RelKey]) -> HashMap<RelKey, RelOutcome> {
        type OneGroup = (Arc<str>, String, Arc<Vec<String>>);
        type ManyGroup = (Arc<str>, String, String, bool, Arc<ListShape>);
        let mut ones: HashMap<OneGroup, Vec<&RelKey>> = HashMap::new();
        let mut manys: HashMap<ManyGroup, Vec<&RelKey>> = HashMap::new();
        for k in keys {
            match k {
                RelKey::One {
                    path,
                    collection,
                    fields,
                    ..
                } => ones
                    .entry((path.clone(), collection.clone(), fields.clone()))
                    .or_default()
                    .push(k),
                RelKey::Many {
                    path,
                    collection,
                    fk,
                    linked,
                    shape,
                    ..
                } => manys
                    .entry((
                        path.clone(),
                        collection.clone(),
                        fk.clone(),
                        *linked,
                        shape.clone(),
                    ))
                    .or_default()
                    .push(k),
            }
        }
        let one_futs = ones
            .into_iter()
            .map(|((_, collection, fields), ks)| self.load_one_group(collection, fields, ks));
        let many_futs = manys
            .into_iter()
            .map(|((_, collection, fk, linked, shape), ks)| {
                self.load_many_group(collection, fk, linked, shape, ks)
            });
        let (a, b) = futures2(join_all(one_futs), join_all(many_futs)).await;
        a.into_iter().chain(b).flatten().collect()
    }

    async fn load_one_group(
        &self,
        collection: String,
        fields: Arc<Vec<String>>,
        keys: Vec<&RelKey>,
    ) -> Keyed {
        let mut ids: Vec<Uuid> = Vec::new();
        let mut seen = HashSet::new();
        for k in &keys {
            if let RelKey::One { id, .. } = k
                && seen.insert(*id)
            {
                ids.push(*id);
            }
        }
        let fail = |e: GqlError| -> Keyed {
            let e = Arc::new(e);
            keys.iter()
                .map(|k| ((*k).clone(), Err(e.clone())))
                .collect()
        };
        let mut found: HashMap<String, Arc<Record>> = HashMap::new();
        for chunk in ids.chunks(MAX_IN_VALUES) {
            let filter = match Filter::from_json(&json!({ "id": { "_in": chunk } })) {
                Ok(f) => f,
                Err(e) => return fail(e.into()),
            };
            let params = ReadParams {
                fields: Some(fields.to_vec()),
                filter: Some(filter),
                limit: Some(chunk.len() as u32),
                ..Default::default()
            };
            match self.backend.read(&self.who, &collection, params).await {
                Ok(out) => {
                    for r in out.rows {
                        if let Some(Json::String(id)) = r.get("id") {
                            found.insert(id.clone(), Arc::new(r));
                        }
                    }
                }
                Err(e) => return fail(e),
            }
        }
        keys.iter()
            .map(|k| {
                let RelKey::One { id, .. } = k else {
                    unreachable!("grouped as One")
                };
                (
                    (*k).clone(),
                    Ok(RelValue::One(found.get(&id.to_string()).cloned())),
                )
            })
            .collect()
    }

    async fn load_many_group(
        &self,
        collection: String,
        fk: String,
        linked: bool,
        shape: Arc<ListShape>,
        keys: Vec<&RelKey>,
    ) -> Keyed {
        let fail = |e: GqlError| -> Keyed {
            let e = Arc::new(e);
            keys.iter()
                .map(|k| ((*k).clone(), Err(e.clone())))
                .collect()
        };
        let user_filter = match shape.filter.as_deref() {
            None => None,
            Some(raw) => match serde_json::from_str::<Json>(raw)
                .map_err(|e| GqlError::invalid_request(e.to_string()))
                .and_then(|j| Filter::from_json(&j).map_err(GqlError::from))
            {
                Ok(f) => Some(f),
                Err(e) => return fail(e),
            },
        };
        let sort: Vec<SortSpec> = shape
            .sort
            .iter()
            .map(|(f, desc)| SortSpec {
                field: f.clone(),
                desc: *desc,
            })
            .collect();
        let mut parents: Vec<Uuid> = Vec::new();
        let mut seen = HashSet::new();
        for k in &keys {
            if let RelKey::Many { parent, .. } = k
                && seen.insert(*parent)
            {
                parents.push(*parent);
            }
        }

        let mut by_parent: HashMap<String, Vec<Arc<Record>>> = HashMap::new();
        let mut read = 0usize;
        for chunk in parents.chunks(MAX_IN_VALUES) {
            // A linked (many-to-many inverse) load matches the source items
            // through the junction: any linked item with one of these ids.
            let key = if linked {
                format!("{fk}.id")
            } else {
                fk.clone()
            };
            let in_chunk: HashSet<String> = chunk.iter().map(Uuid::to_string).collect();
            let fk_filter = match Filter::from_json(&json!({ key: { "_in": chunk } })) {
                Ok(f) => f,
                Err(e) => return fail(e.into()),
            };
            let filter = match &user_filter {
                Some(u) => Filter::And(vec![u.clone(), fk_filter]),
                None => fk_filter,
            };
            let mut offset = 0u64;
            loop {
                let params = ReadParams {
                    fields: Some(shape.fields.clone()),
                    filter: Some(filter.clone()),
                    sort: sort.clone(),
                    limit: Some(MAX_LIMIT),
                    offset,
                    total_count: false,
                    ..Default::default()
                };
                let out = match self.backend.read(&self.who, &collection, params).await {
                    Ok(o) => o,
                    Err(e) => return fail(e),
                };
                let n = out.rows.len();
                read += n;
                if read > self.max_rows {
                    return fail(
                        GqlError::limit_exceeded(format!(
                            "resolving '{collection}' by '{fk}' would read more than {} rows in one request; \
                             narrow the parent list, add a filter, or query '{collection}' directly with paging",
                            self.max_rows
                        ))
                        .with_details(json!({ "max_relation_rows": self.max_rows })),
                    );
                }
                for r in out.rows {
                    let parents: Vec<String> = match r.get(&fk) {
                        Some(Json::String(p)) => vec![p.clone()],
                        Some(Json::Array(ids)) if linked => ids
                            .iter()
                            .filter_map(Json::as_str)
                            .filter(|p| in_chunk.contains(*p))
                            .map(str::to_string)
                            .collect(),
                        _ => Vec::new(),
                    };
                    let r = Arc::new(r);
                    for p in parents {
                        by_parent.entry(p).or_default().push(r.clone());
                    }
                }
                if n < MAX_LIMIT as usize {
                    break;
                }
                offset += n as u64;
            }
        }

        keys.iter()
            .map(|k| {
                let RelKey::Many {
                    parent,
                    limit,
                    offset,
                    ..
                } = k
                else {
                    unreachable!("grouped as Many")
                };
                let all = by_parent.get(&parent.to_string());
                let total = all.map_or(0, Vec::len);
                let rows = all
                    .map(|v| {
                        v.iter()
                            .skip(usize::try_from(*offset).unwrap_or(usize::MAX))
                            .take(*limit as usize)
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                (
                    (*k).clone(),
                    Ok(RelValue::Many(Arc::new(Page {
                        rows,
                        total: Some(total as u64),
                    }))),
                )
            })
            .collect()
    }
}
