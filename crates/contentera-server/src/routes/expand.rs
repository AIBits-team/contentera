//! Related items in REST answers: `?expand=` and dotted `?fields=` on
//! `GET /items/{collection}` and `GET /items/{collection}/{id}` (ADR-019 B2).
//!
//! Relations are the ones the GraphQL adapter knows
//! ([`contentera_graphql::relations`]): typed relations (ADR-019) and the
//! convention (a `uuid` field `<collection>_id` references that collection).
//! `expand=author` (many-to-one, the related item or `null`),
//! `expand=articles` / `expand=post_by_author_id` (one-to-many, an array),
//! `expand=tags` (many-to-many: the id list is replaced by the items, in link
//! order, leaving out those the caller may not see) and the declared inverse
//! of a many-to-many (`expand=articles` on `tag`, an array).
//!
//! Paths nest: `expand=author,author.articles,author.articles.tags`, and a
//! dotted field selects fields of related items and expands the relations on
//! its way (`fields=title,author.name` embeds `author` with `name` only). A
//! path may cross at most `CONTENTERA_MAX_EXPAND_DEPTH` relations (default 3;
//! deeper is `400 expand_too_deep`).
//!
//! Every related read is one more read through the enforcement point with the
//! caller's own permissions, field list, row filter and workflow visibility on
//! the *related* collection, so they work the same whichever store (typed or
//! flex) either side lives in. A relation the caller may not read fails the
//! request (REST has no per-field errors; GraphQL reports it on the field).
//!
//! The loads are batched level by level: one read per expanded relation per
//! level of the tree (more only past 1000 keys or 1000 related rows), never
//! one per row, whatever the number of parents.

use std::{
    collections::{BTreeSet, HashMap},
    future::Future,
    pin::Pin,
};

use axum::http::StatusCode;
use contentera_auth::Accountability;
use contentera_graphql::relations::Relations;
use contentera_query::{Filter, MAX_IN_VALUES, MAX_LIMIT, QueryError, Record, SortSpec};
use serde_json::{Value, json};

use crate::{enforce::ReadParams, error::ApiError, state::AppState};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expansion {
    /// `source.fk` references `target.id`; the answer key is `name`.
    ToOne {
        name: String,
        fk: String,
        target: String,
    },
    /// `source.fk` (on `source`) references this collection's `id`; when
    /// `linked`, `fk` is the many-to-many list of `source` that contains it.
    ToMany {
        name: String,
        source: String,
        fk: String,
        linked: bool,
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

    /// The collection of the related items.
    fn related(&self) -> &str {
        match self {
            Expansion::ToOne { target, .. } | Expansion::ToList { target, .. } => target,
            Expansion::ToMany { source, .. } => source,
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

/// What a level of the answer selects.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sel {
    /// Only expanded, never named in `fields`: every readable field.
    Default,
    /// `*`: every readable field.
    All,
    /// These fields (plus the relations below).
    List(Vec<String>),
}

/// One level of the answer: the fields to read in `collection` and the
/// relations to embed in its items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    collection: String,
    sel: Sel,
    children: Vec<(Expansion, Node)>,
}

impl Node {
    fn new(collection: &str, sel: Sel) -> Node {
        Node {
            collection: collection.to_string(),
            sel,
            children: Vec::new(),
        }
    }

    /// The fields asked for at this level (`None`: every readable field).
    fn asked(&self) -> Option<&[String]> {
        match &self.sel {
            Sel::List(l) => Some(l),
            Sel::Default | Sel::All => None,
        }
    }

    /// The fields to read for this level: those asked for plus the join key
    /// of every relation below (`None`: every readable field).
    pub fn read_fields(&self) -> Option<Vec<String>> {
        let mut fields = self.asked()?.to_vec();
        for (e, _) in &self.children {
            let j = e.join_field();
            if !fields.iter().any(|f| f == j) {
                fields.push(j.to_string());
            }
        }
        Some(fields)
    }

    /// Join keys read for the relations below that the caller did not ask
    /// for (removed once they are embedded). A many-to-many list is replaced
    /// by its items under the same key, so it is never removed.
    fn extra(&self) -> Vec<String> {
        let Some(asked) = self.asked() else {
            return Vec::new();
        };
        let mut out: Vec<String> = Vec::new();
        for (e, _) in &self.children {
            let j = e.join_field();
            if j != e.name() && !asked.iter().any(|f| f == j) && !out.iter().any(|f| f == j) {
                out.push(j.to_string());
            }
        }
        out
    }

    /// Whether anything is embedded.
    pub fn expands(&self) -> bool {
        !self.children.is_empty()
    }

    fn child(&mut self, e: Expansion, sel: Sel) -> &mut Node {
        let i = match self.children.iter().position(|(x, _)| x.name() == e.name()) {
            Some(i) => i,
            None => {
                let related = e.related().to_string();
                self.children.push((e, Node::new(&related, sel)));
                self.children.len() - 1
            }
        };
        &mut self.children[i].1
    }
}

fn split(raw: &str) -> impl Iterator<Item = &str> {
    raw.split(',').map(str::trim).filter(|s| !s.is_empty())
}

fn too_deep(path: &str, max: usize) -> ApiError {
    ApiError::http(
        StatusCode::BAD_REQUEST,
        "expand_too_deep",
        format!("'{path}' crosses more than {max} relations (CONTENTERA_MAX_EXPAND_DEPTH)"),
    )
    .with_details(json!({ "path": path, "max_depth": max }))
}

/// Resolve one relation name of `collection`.
fn resolve(relations: &Relations, collection: &str, n: &str) -> Result<Expansion, ApiError> {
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
                    linked: r.linked,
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
    found.ok_or_else(|| {
        let known: Vec<&str> = relations
            .m2o_of(collection)
            .iter()
            .map(|r| r.name.as_str())
            .chain(relations.o2m_of(collection).iter().map(|r| r.name.as_str()))
            .chain(relations.m2m_of(collection).iter().map(|r| r.name.as_str()))
            .collect();
        ApiError::BadRequest(format!(
            "unknown relation '{n}' of '{collection}' (expandable: {})",
            if known.is_empty() {
                "none".to_string()
            } else {
                known.join(", ")
            }
        ))
    })
}

/// The answer tree of a read of `collection` with these `fields` and
/// `expand` parameters.
pub fn plan(
    st: &AppState,
    collection: &str,
    fields: Option<&str>,
    expand: Option<&str>,
) -> Result<Node, ApiError> {
    let snapshot = st.schema.snapshot();
    let options = st.graphql.options();
    let relations = Relations::new(&snapshot, options.infer_relations);
    plan_with(
        &relations,
        options.max_expand_depth,
        collection,
        fields,
        expand,
    )
}

fn plan_with(
    relations: &Relations,
    max_depth: usize,
    collection: &str,
    fields: Option<&str>,
    expand: Option<&str>,
) -> Result<Node, ApiError> {
    let mut root = Node::new(collection, Sel::All);
    if fields.is_some() {
        root.sel = Sel::List(Vec::new());
    }
    // Paths through relations, `(relations, leaf field)`.
    let mut paths: Vec<(Vec<&str>, Option<&str>)> = Vec::new();
    for f in fields.map(split).into_iter().flatten() {
        match f.rsplit_once('.') {
            None => paths.push((Vec::new(), Some(f))),
            Some((rels, leaf)) => paths.push((rels.split('.').collect(), Some(leaf))),
        }
    }
    for e in expand.map(split).into_iter().flatten() {
        paths.push((e.split('.').collect(), None));
    }
    for (rels, leaf) in paths {
        if rels.len() > max_depth {
            let path = match leaf {
                Some(l) => format!("{}.{l}", rels.join(".")),
                None => rels.join("."),
            };
            return Err(too_deep(&path, max_depth));
        }
        let selected = leaf.is_some();
        let mut node = &mut root;
        for r in rels {
            if r.is_empty() {
                return Err(ApiError::BadRequest(
                    "empty relation name in a dotted path".into(),
                ));
            }
            let e = resolve(relations, &node.collection, r)?;
            // A `fields` path names the fields of every level it crosses.
            let sel = if selected {
                Sel::List(Vec::new())
            } else {
                Sel::Default
            };
            node = node.child(e, sel.clone());
            if selected && node.sel == Sel::Default {
                node.sel = sel;
            }
        }
        match leaf {
            None => {}
            Some("*") => node.sel = Sel::All,
            Some(l) => {
                if let Sel::List(list) = &mut node.sel
                    && !list.iter().any(|f| f == l)
                {
                    list.push(l.to_string());
                }
            }
        }
    }
    Ok(root)
}

fn in_filter(field: &str, values: &[String]) -> Result<Filter, ApiError> {
    Ok(Filter::from_json(&json!({ field: { "_in": values } }))?)
}

/// The items of `target` with these ids that the caller may read (one read
/// per 1000 ids).
async fn load_by_id(
    st: &AppState,
    who: &Accountability,
    target: &str,
    ids: &[String],
    fields: Option<Vec<String>>,
) -> Result<Vec<Record>, ApiError> {
    let mut found = Vec::new();
    for chunk in ids.chunks(MAX_IN_VALUES) {
        let out = st
            .enforcer()
            .read(
                who,
                target,
                ReadParams {
                    fields: fields.clone(),
                    filter: Some(in_filter("id", chunk)?),
                    limit: Some(u32::try_from(chunk.len()).unwrap_or(MAX_LIMIT)),
                    ..Default::default()
                },
            )
            .await?;
        found.extend(out.rows);
    }
    Ok(found)
}

/// The items of `source` related to these parent ids through `fk` (a key,
/// or a many-to-many list when `linked`), each with the parents it belongs
/// to, in `created_at, id` order.
#[allow(clippy::too_many_arguments)]
async fn load_related(
    st: &AppState,
    who: &Accountability,
    name: &str,
    source: &str,
    fk: &str,
    linked: bool,
    parents: &[String],
    fields: Option<Vec<String>>,
) -> Result<(Vec<Record>, Vec<Vec<String>>), ApiError> {
    let max_rows = st.graphql.options().max_relation_rows;
    let fields = fields.map(|mut f| {
        if !f.iter().any(|x| x == fk) {
            f.push(fk.to_string());
        }
        f
    });
    // A linked load crosses the junction: any linked item with one of these ids.
    let key = if linked {
        format!("{fk}.id")
    } else {
        fk.to_string()
    };
    let mut rows = Vec::new();
    let mut owners = Vec::new();
    for chunk in parents.chunks(MAX_IN_VALUES) {
        let in_chunk: BTreeSet<&str> = chunk.iter().map(String::as_str).collect();
        let mut offset = 0u64;
        loop {
            let out = st
                .enforcer()
                .read(
                    who,
                    source,
                    ReadParams {
                        fields: fields.clone(),
                        filter: Some(in_filter(&key, chunk)?),
                        sort: vec![SortSpec::asc("created_at"), SortSpec::asc("id")],
                        limit: Some(MAX_LIMIT),
                        offset,
                        ..Default::default()
                    },
                )
                .await?;
            let n = out.rows.len();
            if rows.len() + n > max_rows {
                return Err(QueryError::LimitExceeded(format!(
                    "expanding '{name}' would read more than {max_rows} related items (CONTENTERA_GRAPHQL_MAX_RELATION_ROWS)"
                ))
                .into());
            }
            for r in out.rows {
                let of: Vec<String> = match r.get(fk) {
                    Some(Value::String(p)) => vec![p.clone()],
                    Some(Value::Array(ids)) if linked => ids
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|p| in_chunk.contains(p))
                        .map(str::to_string)
                        .collect(),
                    _ => Vec::new(),
                };
                rows.push(r);
                owners.push(of);
            }
            if n < MAX_LIMIT as usize {
                break;
            }
            offset += n as u64;
        }
    }
    Ok((rows, owners))
}

type Fut<'a> = Pin<Box<dyn Future<Output = Result<(), ApiError>> + Send + 'a>>;

/// Embed every relation of `node` in `rows` (the items of `node`'s level),
/// level by level, then drop the join keys the caller did not ask for.
pub fn apply<'a>(
    st: &'a AppState,
    who: &'a Accountability,
    rows: &'a mut [Record],
    node: &'a Node,
) -> Fut<'a> {
    Box::pin(async move {
        for (e, child) in &node.children {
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
                Expansion::ToOne { name, .. } | Expansion::ToList { name, .. } => {
                    // The items are found by id, whatever the caller asked for.
                    let fields = child.read_fields().map(|mut f| {
                        if !f.iter().any(|x| x == "id") {
                            f.push("id".to_string());
                        }
                        f
                    });
                    let mut related = load_by_id(st, who, e.related(), &keys, fields).await?;
                    let ids: Vec<Option<String>> = related
                        .iter()
                        .map(|r| r.get("id").and_then(Value::as_str).map(str::to_string))
                        .collect();
                    apply(st, who, &mut related, child).await?;
                    let drop_id = child.asked().is_some_and(|a| !a.iter().any(|f| f == "id"));
                    let found: HashMap<String, Value> = ids
                        .into_iter()
                        .zip(related)
                        .filter_map(|(id, mut r)| {
                            if drop_id {
                                r.remove("id");
                            }
                            Some((id?, Value::Object(r)))
                        })
                        .collect();
                    for r in rows.iter_mut() {
                        let embedded = match (e, r.get(e.join_field())) {
                            (Expansion::ToList { .. }, Some(Value::Array(ids))) => Value::Array(
                                ids.iter()
                                    .filter_map(|id| id.as_str().and_then(|id| found.get(id)))
                                    .cloned()
                                    .collect(),
                            ),
                            (Expansion::ToList { .. }, _) => continue,
                            (_, Some(Value::String(v))) => {
                                found.get(v).cloned().unwrap_or(Value::Null)
                            }
                            _ => Value::Null,
                        };
                        r.insert(name.clone(), embedded);
                    }
                }
                Expansion::ToMany {
                    name,
                    source,
                    fk,
                    linked,
                } => {
                    let (mut related, owners) = load_related(
                        st,
                        who,
                        name,
                        source,
                        fk,
                        *linked,
                        &keys,
                        child.read_fields(),
                    )
                    .await?;
                    apply(st, who, &mut related, child).await?;
                    let drop_fk = child.asked().is_some_and(|a| !a.iter().any(|f| f == fk));
                    let mut grouped: HashMap<String, Vec<Value>> = HashMap::new();
                    for (mut r, of) in related.into_iter().zip(owners) {
                        if drop_fk {
                            r.remove(fk.as_str());
                        }
                        let v = Value::Object(r);
                        for p in of {
                            grouped.entry(p).or_default().push(v.clone());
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
        let extra = node.extra();
        if !extra.is_empty() {
            for r in rows.iter_mut() {
                for f in &extra {
                    r.remove(f);
                }
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use contentera_schema::{CollectionDef, FieldDef, FieldType, RelationDef, SchemaSnapshot};

    use super::*;

    fn relations() -> Relations {
        let person = CollectionDef::new("person", vec![FieldDef::new("name", FieldType::String)]);
        let tag = CollectionDef::new("tag", vec![FieldDef::new("label", FieldType::String)]);
        let article =
            CollectionDef::new("article", vec![FieldDef::new("title", FieldType::String)])
                .with_relation(
                    RelationDef::many_to_one("author", "person").with_inverse("articles"),
                )
                .with_relation(RelationDef::many_to_many("tags", "tag").with_inverse("articles"));
        Relations::new(&SchemaSnapshot::new(1, [person, tag, article]), false)
    }

    fn p(fields: Option<&str>, expand: Option<&str>) -> Result<Node, ApiError> {
        plan_with(&relations(), 3, "article", fields, expand)
    }

    #[test]
    fn fields_parameter() {
        let f = |raw: &str| p(Some(raw), None).unwrap().read_fields();
        assert_eq!(f("title, views ,,id").unwrap(), ["title", "views", "id"]);
        assert_eq!(f("*"), None, "star means every readable field");
        assert_eq!(f("title,*"), None);
        assert_eq!(
            f("").unwrap(),
            Vec::<String>::new(),
            "rejected later as an empty selection"
        );
        assert_eq!(p(None, None).unwrap().read_fields(), None);
    }

    #[test]
    fn plain_fields_and_expand() {
        let n = p(Some("title"), Some("author,tags")).unwrap();
        assert_eq!(n.read_fields().unwrap(), ["title", "author_id", "tags"]);
        assert_eq!(n.extra(), ["author_id"]);
        assert_eq!(n.children.len(), 2);
        // expanded only: every readable field of the related items
        assert_eq!(n.children[0].1.read_fields(), None);
        let n = p(None, Some("author")).unwrap();
        assert_eq!(n.read_fields(), None);
        assert!(n.extra().is_empty());
    }

    #[test]
    fn dotted_fields_select_and_expand() {
        let n = p(Some("title,author.name,author.articles.tags.label"), None).unwrap();
        let (e, author) = &n.children[0];
        assert_eq!(e.name(), "author");
        assert_eq!(author.read_fields().unwrap(), ["name", "id"]);
        let (e, articles) = &author.children[0];
        assert!(matches!(e, Expansion::ToMany { linked: false, .. }));
        assert_eq!(articles.read_fields().unwrap(), ["tags"]);
        let (_, tags) = &articles.children[0];
        assert_eq!(tags.read_fields().unwrap(), ["label"]);
        // `*` and expand-only levels read every field
        let n = p(Some("title,author.*"), Some("tags")).unwrap();
        assert_eq!(n.children[0].1.read_fields(), None);
        assert_eq!(n.children[1].1.read_fields(), None);
        // expand and fields on one level: fields win
        let n = p(Some("title,author.name"), Some("author")).unwrap();
        assert_eq!(n.children.len(), 1);
        assert_eq!(n.children[0].1.read_fields().unwrap(), ["name"]);
        // the many-to-many inverse
        let n = plan_with(&relations(), 3, "tag", None, Some("articles.author")).unwrap();
        assert!(matches!(
            &n.children[0].0,
            Expansion::ToMany { linked: true, fk, .. } if fk == "tags"
        ));
    }

    #[test]
    fn depth_and_unknown_relations() {
        assert!(p(None, Some("author.articles.author")).is_ok());
        let e = p(None, Some("author.articles.author.articles")).unwrap_err();
        assert!(
            matches!(
                e,
                ApiError::Http {
                    code: "expand_too_deep",
                    ..
                }
            ),
            "{e:?}"
        );
        let e = p(Some("author.articles.author.articles.title"), None).unwrap_err();
        assert!(
            matches!(
                e,
                ApiError::Http {
                    code: "expand_too_deep",
                    ..
                }
            ),
            "{e:?}"
        );
        assert!(p(Some("author.articles.author.name"), None).is_ok());
        assert!(matches!(
            p(None, Some("author.nope")).unwrap_err(),
            ApiError::BadRequest(_)
        ));
        assert!(matches!(
            p(Some("nope.name"), None).unwrap_err(),
            ApiError::BadRequest(_)
        ));
        let n = plan_with(&relations(), 1, "article", None, Some("author")).unwrap();
        assert!(n.expands());
        assert!(plan_with(&relations(), 1, "article", None, Some("author.articles")).is_err());
    }
}
