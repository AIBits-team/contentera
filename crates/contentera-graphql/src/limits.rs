//! Query limits, enforced before anything executes: depth, complexity and
//! who may use introspection.
//!
//! The engine's own depth/complexity limits are not used: its depth limit
//! also counts introspection (a stock introspection query is about 14 deep),
//! and its complexity counts each field once, ignoring that a list field
//! returns up to `limit` items. This module computes both on the parsed
//! document (fragments expanded once each, so a fragment bomb costs nothing):
//!
//! * **depth** is the longest chain of fields. `__schema` / `__type` subtrees
//!   are not counted; the engine bounds those with its recursion limit.
//! * **complexity** is one point per field, plus for a field that has a
//!   `limit` argument (every list field) the cost of its `items` multiplied by
//!   that limit (the default 100 when absent, the variable's value when it is
//!   a variable). Nested lists multiply, which is the point: `limit: 1000`
//!   inside `limit: 1000` is a million rows.
//!
//! * **size** is the number of selections after expanding every fragment
//!   spread. It bounds the work the engine's own (unmemoised) validation does
//!   on a fragment bomb (`{ ...A } fragment A on Query { ...B ...B } ...`).
//!
//! The check runs on the parsed document **before** it is handed to the
//! engine ([`check`]), because the engine walks the document naively as part
//! of parsing.
//!
//! Violations are errors with code `query_too_deep` / `query_too_complex`.

use std::collections::{HashMap, HashSet};

use async_graphql::{
    Name, Positioned, Variables,
    parser::types::{
        DocumentOperations, ExecutableDocument, Field, FragmentDefinition, Selection, SelectionSet,
    },
};
use contentera_auth::Accountability;
use contentera_query::DEFAULT_LIMIT;

use crate::{
    backend::GqlError,
    gate::RootMap,
    options::{GraphqlOptions, Introspection},
    relations::Relations,
};

/// Most selections a document may have after fragment expansion.
pub const MAX_EXPANDED_SELECTIONS: u64 = 100_000;

/// What [`measure`] computes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cost {
    pub depth: usize,
    pub complexity: u64,
    /// Selections after fragment expansion.
    pub size: u64,
}

/// The cost of the most expensive operation of `doc`.
pub fn measure(doc: &ExecutableDocument, variables: &Variables) -> Cost {
    let mut m = Measure {
        fragments: &doc.fragments,
        variables,
        memo: HashMap::new(),
        active: HashSet::new(),
    };
    let ops: Vec<&Positioned<_>> = match &doc.operations {
        DocumentOperations::Single(op) => vec![op],
        DocumentOperations::Multiple(map) => map.values().collect(),
    };
    let mut total = Cost::default();
    for op in ops {
        let c = m.child_set(&op.node.selection_set.node, None);
        total.depth = total.depth.max(c.depth);
        total.complexity = total.complexity.max(c.complexity);
        total.size = total.size.max(c.size);
    }
    total
}

struct Measure<'a> {
    fragments: &'a HashMap<Name, Positioned<FragmentDefinition>>,
    variables: &'a Variables,
    /// (fragment name, enclosing list limit) -> cost.
    memo: HashMap<(&'a Name, Option<u64>), Cost>,
    /// Fragments being measured (a cycle is a validation error later, not a loop here).
    active: HashSet<&'a Name>,
}

impl<'a> Measure<'a> {
    /// `limit` is the limit of the list field whose children these are: its
    /// `items` field is paid per row.
    fn child_set(&mut self, set: &'a SelectionSet, limit: Option<u64>) -> Cost {
        let mut total = Cost::default();
        for sel in &set.items {
            let mut c = match &sel.node {
                Selection::Field(f) => {
                    let mut c = self.field(&f.node);
                    // A page's `items` (an object selection, not a scalar field named items).
                    if let (Some(l), "items", false) = (
                        limit,
                        f.node.name.node.as_str(),
                        f.node.selection_set.node.items.is_empty(),
                    ) {
                        c.complexity = c.complexity.saturating_mul(l.max(1));
                    }
                    c
                }
                Selection::InlineFragment(i) => self.child_set(&i.node.selection_set.node, limit),
                Selection::FragmentSpread(s) => self.fragment(&s.node.fragment_name.node, limit),
            };
            c.size = c.size.saturating_add(1);
            total.depth = total.depth.max(c.depth);
            total.complexity = total.complexity.saturating_add(c.complexity);
            total.size = total.size.saturating_add(c.size);
        }
        total
    }

    fn fragment(&mut self, name: &'a Name, limit: Option<u64>) -> Cost {
        if let Some(r) = self.memo.get(&(name, limit)) {
            return *r;
        }
        let Some(def) = self.fragments.get(name) else {
            return Cost::default();
        };
        if !self.active.insert(name) {
            return Cost::default();
        }
        let r = self.child_set(&def.node.selection_set.node, limit);
        self.active.remove(name);
        self.memo.insert((name, limit), r);
        r
    }

    fn field(&mut self, f: &'a Field) -> Cost {
        if f.name.node.starts_with("__") {
            // `__typename` is free, introspection roots cost one.
            return Cost {
                depth: 0,
                complexity: u64::from(f.name.node != "__typename"),
                size: 0,
            };
        }
        // Every field's children are measured as if it were a list: only an
        // `items` child with a selection set is ever multiplied.
        let limit = f
            .arguments
            .iter()
            .find(|(name, _)| name.node == "limit")
            .map_or(u64::from(DEFAULT_LIMIT), |(_, v)| {
                let resolved = v
                    .node
                    .clone()
                    .into_const_with(|name| self.variables.get(&name).cloned().ok_or(()));
                match resolved {
                    Ok(async_graphql::Value::Number(n)) => n.as_u64(),
                    _ => None,
                }
                .unwrap_or(u64::from(DEFAULT_LIMIT))
            });
        let c = self.child_set(&f.selection_set.node, Some(limit));
        Cost {
            depth: c.depth + 1,
            complexity: c.complexity.saturating_add(1),
            size: c.size,
        }
    }
}

/// How many relations the deepest chain of relation fields of `doc` crosses
/// (`article_list { items { author { articles { items { tags { id } } } } } }`
/// crosses three). Root fields are mapped to their collection by `roots`; a
/// field that is a relation of the current collection moves to the related
/// one and counts one; any other field with a selection (a page's `items`, a
/// draft's item) stays on the same collection. Fragments are expanded, with a
/// cycle guard.
pub(crate) fn relation_depth(
    doc: &ExecutableDocument,
    roots: &RootMap,
    relations: &Relations,
) -> usize {
    struct Walk<'a> {
        doc: &'a ExecutableDocument,
        relations: &'a Relations,
        memo: HashMap<(&'a Name, String), usize>,
        active: HashSet<(&'a Name, String)>,
    }
    impl<'a> Walk<'a> {
        fn related(&self, coll: &str, name: &str) -> Option<String> {
            let r = self.relations;
            r.m2o_of(coll)
                .iter()
                .find(|x| x.name == name)
                .map(|x| x.target.clone())
                .or_else(|| {
                    r.m2m_of(coll)
                        .iter()
                        .find(|x| x.name == name)
                        .map(|x| x.target.clone())
                })
                .or_else(|| {
                    r.o2m_of(coll)
                        .iter()
                        .find(|x| x.name == name)
                        .map(|x| x.source.clone())
                })
        }

        fn set(&mut self, set: &'a SelectionSet, coll: &str) -> usize {
            let mut depth = 0;
            for sel in &set.items {
                let d = match &sel.node {
                    Selection::Field(f) => {
                        let f = &f.node;
                        let children = &f.selection_set.node;
                        if children.items.is_empty() {
                            0
                        } else {
                            match self.related(coll, f.name.node.as_str()) {
                                Some(next) => 1 + self.set(children, &next),
                                None => self.set(children, coll),
                            }
                        }
                    }
                    Selection::InlineFragment(i) => self.set(&i.node.selection_set.node, coll),
                    Selection::FragmentSpread(s) => {
                        let name = &s.node.fragment_name.node;
                        let key = (name, coll.to_string());
                        if let Some(d) = self.memo.get(&key) {
                            *d
                        } else if let Some(def) = self.doc.fragments.get(name)
                            && self.active.insert(key.clone())
                        {
                            let d = self.set(&def.node.selection_set.node, coll);
                            self.active.remove(&key);
                            self.memo.insert(key, d);
                            d
                        } else {
                            0
                        }
                    }
                };
                depth = depth.max(d);
            }
            depth
        }
    }
    let mut w = Walk {
        doc,
        relations,
        memo: HashMap::new(),
        active: HashSet::new(),
    };
    let ops: Vec<&Positioned<_>> = match &doc.operations {
        DocumentOperations::Single(op) => vec![op],
        DocumentOperations::Multiple(map) => map.values().collect(),
    };
    let mut depth = 0;
    for op in ops {
        for sel in &op.node.selection_set.node.items {
            // Root fields (fragments on the root type are walked as one).
            let mut stack = vec![sel];
            let mut seen = HashSet::new();
            while let Some(sel) = stack.pop() {
                match &sel.node {
                    Selection::Field(f) => {
                        if let Some(coll) = roots.collection_of(f.node.name.node.as_str()) {
                            depth = depth.max(w.set(&f.node.selection_set.node, coll));
                        }
                    }
                    Selection::InlineFragment(i) => {
                        stack.extend(i.node.selection_set.node.items.iter());
                    }
                    Selection::FragmentSpread(s) => {
                        let name = &s.node.fragment_name.node;
                        if let Some(def) = doc.fragments.get(name)
                            && seen.insert(name)
                        {
                            stack.extend(def.node.selection_set.node.items.iter());
                        }
                    }
                }
            }
        }
    }
    depth
}

/// Names of the root fields of every operation (fragments expanded once each).
fn root_fields(doc: &ExecutableDocument) -> Vec<&str> {
    fn walk<'a>(
        doc: &'a ExecutableDocument,
        set: &'a SelectionSet,
        seen: &mut HashSet<&'a Name>,
        out: &mut Vec<&'a str>,
    ) {
        for sel in &set.items {
            match &sel.node {
                Selection::Field(f) => out.push(f.node.name.node.as_str()),
                Selection::InlineFragment(i) => walk(doc, &i.node.selection_set.node, seen, out),
                Selection::FragmentSpread(s) => {
                    let name = &s.node.fragment_name.node;
                    if let Some(def) = doc.fragments.get(name)
                        && seen.insert(name)
                    {
                        walk(doc, &def.node.selection_set.node, seen, out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    let ops: Vec<&Positioned<_>> = match &doc.operations {
        DocumentOperations::Single(op) => vec![op],
        DocumentOperations::Multiple(map) => map.values().collect(),
    };
    for op in ops {
        walk(
            doc,
            &op.node.selection_set.node,
            &mut HashSet::new(),
            &mut out,
        );
    }
    out
}

/// Enforce the limits and the introspection rule on a parsed request.
/// Called before the document reaches the engine.
pub(crate) fn check(
    doc: &ExecutableDocument,
    variables: &Variables,
    options: &GraphqlOptions,
    who: &Accountability,
) -> Result<(), GqlError> {
    if root_fields(doc)
        .iter()
        .any(|f| *f == "__schema" || *f == "__type")
    {
        match options.introspection {
            Introspection::On => {}
            Introspection::Off => {
                return Err(GqlError::new(
                    403,
                    "forbidden",
                    "introspection is disabled on this server",
                ));
            }
            Introspection::AppAccess => {
                if who.is_anonymous() {
                    return Err(GqlError::new(
                        401,
                        "unauthenticated",
                        "introspection requires authentication",
                    ));
                }
                if !(who.admin || who.app_access) {
                    return Err(GqlError::new(
                        403,
                        "forbidden",
                        "introspection requires a role with app access",
                    ));
                }
            }
        }
    }

    let cost = measure(doc, variables);
    if cost.depth > options.max_depth {
        return Err(GqlError::new(
            400,
            "query_too_deep",
            format!(
                "the query is nested {} levels deep, the limit is {}",
                cost.depth, options.max_depth
            ),
        )
        .with_details(serde_json::json!({ "depth": cost.depth, "max_depth": options.max_depth })));
    }
    if cost.complexity > options.max_complexity as u64 || cost.size > MAX_EXPANDED_SELECTIONS {
        return Err(GqlError::new(
            400,
            "query_too_complex",
            format!(
                "the query has complexity {} (limit {}) and {} selections after expanding fragments (limit {})",
                cost.complexity, options.max_complexity, cost.size, MAX_EXPANDED_SELECTIONS
            ),
        )
        .with_details(serde_json::json!({
            "complexity": cost.complexity,
            "max_complexity": options.max_complexity,
            "selections": cost.size,
            "max_selections": MAX_EXPANDED_SELECTIONS,
        })));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use async_graphql::parser::parse_query;

    use super::*;

    #[test]
    fn relation_depth_counts_relations_only() {
        use contentera_schema::{CollectionDef, FieldDef, FieldType, RelationDef, SchemaSnapshot};
        let person = CollectionDef::new("person", vec![FieldDef::new("name", FieldType::String)]);
        let tag = CollectionDef::new("tag", vec![]);
        let article = CollectionDef::new("article", vec![])
            .with_relation(RelationDef::many_to_one("author", "person").with_inverse("articles"))
            .with_relation(RelationDef::many_to_many("tags", "tag").with_inverse("articles"));
        let snap = SchemaSnapshot::new(1, [person, tag, article]);
        let roots = RootMap::new(&crate::names::Names::for_snapshot(&snap));
        let rel = Relations::new(&snap, false);
        let d = |q: &str| relation_depth(&parse_query(q).unwrap(), &roots, &rel);
        assert_eq!(d("{ article_list { items { id } } }"), 0);
        assert_eq!(d("{ article_list { items { author { name } } } }"), 1);
        assert_eq!(
            d(
                "{ x: article_list { items { author { articles { items { tags { articles { items { id } } } } } } } } }"
            ),
            4
        );
        assert_eq!(
            d(
                "{ tag(id: \"1\") { ...T } } fragment T on Tag { articles { items { author { id } } } }"
            ),
            2
        );
        assert_eq!(d("mutation { create_article { tags { id } } }"), 1);
    }

    fn m(q: &str, vars: serde_json::Value) -> Cost {
        let doc = parse_query(q).unwrap();
        let v = Variables::from_json(vars);
        measure(&doc, &v)
    }

    fn none() -> serde_json::Value {
        serde_json::json!({})
    }

    #[test]
    fn depth_counts_fields_not_introspection() {
        assert_eq!(m("{ a { b { c } } }", none()).depth, 3);
        assert_eq!(
            m("{ a { ...F } } fragment F on T { b { c } }", none()).depth,
            3
        );
        assert_eq!(
            m(
                "{ __schema { types { fields { type { ofType { name } } } } } }",
                none()
            )
            .depth,
            0
        );
        assert_eq!(m("{ __typename a }", none()).depth, 1);
    }

    #[test]
    fn lists_multiply_by_their_limit() {
        // x_list 1 + items 10 * (1 + 2 fields) + total_count 1
        let c = m(
            "{ x_list(limit: 10) { items { id title } total_count } }",
            none(),
        );
        assert_eq!(c.complexity, 1 + 10 * 3 + 1);
        // default limit 100
        assert_eq!(
            m("{ x_list { items { id } } }", none()).complexity,
            1 + 100 * 2
        );
        // nested lists multiply
        let c = m(
            "{ x_list(limit: 10) { items { y_by_x(limit: 5) { items { id } } } } }",
            none(),
        );
        assert_eq!(c.complexity, 1 + 10 * (1 + (1 + 5 * 2)));
        // a scalar field called `items` is not a list
        assert_eq!(m("{ x { items } }", none()).complexity, 2);
        // a spread directly under a list is multiplied too
        let c = m(
            "{ x_list(limit: 10) { ...P } } fragment P on XPage { items { id } }",
            none(),
        );
        assert_eq!(c.complexity, 1 + 10 * 2);
    }

    #[test]
    fn variables_supply_the_limit() {
        let c = m(
            "query($n: Int) { x_list(limit: $n) { items { id } } }",
            serde_json::json!({"n": 7}),
        );
        assert_eq!(c.complexity, 1 + 7 * 2);
    }

    #[test]
    fn fragment_bombs_and_cycles_terminate() {
        let mut q = String::from("{ ...F0 }");
        for i in 0..40 {
            q.push_str(&format!(
                " fragment F{i} on T {{ a {{ ...F{n} ...F{n} }} }}",
                n = i + 1
            ));
        }
        q.push_str(" fragment F40 on T { z }");
        let c = m(&q, none());
        assert!(c.depth >= 40);
        assert!(c.complexity > 1_000_000, "doubles at every level: {c:?}");
        // a bomb of bare spreads has no fields at all, only a huge expansion
        let mut q = String::from("{ ...F0 }");
        for i in 0..40 {
            q.push_str(&format!(
                " fragment F{i} on T {{ ...F{n} ...F{n} }}",
                n = i + 1
            ));
        }
        q.push_str(" fragment F40 on T { __typename }");
        let c = m(&q, none());
        assert!(c.size > MAX_EXPANDED_SELECTIONS, "{c:?}");
        // a cycle does not loop
        let c = m("{ ...A } fragment A on T { a { ...A } }", none());
        assert!(c.depth <= 2);
    }

    #[test]
    fn check_enforces_limits_and_introspection() {
        let opts = GraphqlOptions {
            max_depth: 3,
            max_complexity: 50,
            ..GraphqlOptions::default()
        };
        let anon = Accountability::anonymous();
        let mut admin = Accountability::anonymous();
        admin.admin = true;
        admin.user_id = uuid::Uuid::new_v4();
        let run = |q: &str, who: &Accountability, o: &GraphqlOptions| {
            let doc = parse_query(q).unwrap();
            check(&doc, &Variables::default(), o, who)
        };
        assert!(run("{ a { b } }", &anon, &opts).is_ok());
        assert_eq!(
            run("{ a { b { c { d } } } }", &anon, &opts)
                .unwrap_err()
                .code,
            "query_too_deep"
        );
        assert_eq!(
            run("{ x_list { items { id } } }", &anon, &opts)
                .unwrap_err()
                .code,
            "query_too_complex"
        );
        let intro = "{ __schema { queryType { name } } }";
        assert_eq!(
            run(intro, &anon, &opts).unwrap_err().code,
            "unauthenticated"
        );
        assert!(run(intro, &admin, &opts).is_ok());
        let mut plain = Accountability::anonymous();
        plain.user_id = uuid::Uuid::new_v4();
        assert_eq!(run(intro, &plain, &opts).unwrap_err().code, "forbidden");
        let open = GraphqlOptions {
            introspection: Introspection::On,
            ..opts.clone()
        };
        assert!(run(intro, &anon, &open).is_ok());
        let off = GraphqlOptions {
            introspection: Introspection::Off,
            ..opts
        };
        assert_eq!(run(intro, &admin, &off).unwrap_err().code, "forbidden");
        // `__typename` is not introspection
        assert!(run("{ __typename }", &anon, &off).is_ok());
    }
}
