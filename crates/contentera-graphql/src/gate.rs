//! Root fields a caller may not use answer like a collection that is hidden
//! from them, whether the collection exists or not.
//!
//! The generated schema holds every collection, so without this gate the
//! engine's validation would tell a caller apart `nope_list` (an unknown
//! field, `invalid_request`) from `secret_list` (a collection the caller may
//! not read, `unauthenticated` / `forbidden`). REST and SOAP check the
//! permission before they look at the collection; this does the same for
//! GraphQL (decision Q2 of the team plan).
//!
//! Before validation, every root field of the operation is checked through
//! [`Backend::authorize`](crate::Backend::authorize) for the collection and
//! action it stands for. A field the caller may not use, or one the schema
//! does not have (its collection is guessed from the name, so the answer is
//! the one a hidden collection of that name gets), is taken out of the
//! document, and its response key becomes `null` with the permission error,
//! exactly as the resolver of a hidden collection answers. Variables and
//! fragments only that field used are dropped with it, so the rest of the
//! document validates and runs as before. Nothing inside a removed field is
//! validated, so its selection cannot be used to probe a hidden collection's
//! fields either.
//!
//! Administrators are not gated: they may use every collection, and a field
//! that does not exist stays a validation error for them.

use std::collections::{HashMap, HashSet};

use async_graphql::{
    Name, Pos, Positioned, ServerError,
    parser::types::{
        Directive, DocumentOperations, ExecutableDocument, OperationDefinition, OperationType,
        Selection, SelectionSet,
    },
};
use async_graphql_value::Value;
use contentera_auth::{Accountability, Action};

use crate::{
    backend::{Backend, GqlError},
    names::Names,
};

/// What a root field needs: the collection and the action checked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Need {
    pub collection: String,
    /// Read, Create, Update, Delete, Publish, or [`Need::EDITOR`].
    pub action: Option<Action>,
}

impl Need {
    /// `None` action: pending draft versions, for callers who may update or
    /// publish (ADR-017).
    const EDITOR: Option<Action> = None;

    fn new(collection: impl Into<String>, action: Option<Action>) -> Self {
        Need {
            collection: collection.into(),
            action,
        }
    }
}

/// Root field name -> what it needs, for every collection of a snapshot.
#[derive(Debug, Default)]
pub(crate) struct RootMap(HashMap<String, Need>);

/// Root fields that belong to no collection.
const FREE: [&str; 4] = ["__typename", "__schema", "__type", "_schema_version"];

impl RootMap {
    pub(crate) fn new(names: &Names) -> Self {
        let mut m = HashMap::new();
        for c in names.collections.values() {
            let need = |a: Option<Action>| Need::new(c.collection.clone(), a);
            for (f, a) in [
                (&c.get, Some(Action::Read)),
                (&c.list, Some(Action::Read)),
                (&c.create, Some(Action::Create)),
                (&c.create_many, Some(Action::Create)),
                (&c.update, Some(Action::Update)),
                (&c.update_many, Some(Action::Update)),
                (&c.delete, Some(Action::Delete)),
                (&c.delete_many, Some(Action::Delete)),
            ] {
                m.insert(f.clone(), need(a));
            }
            if let Some(w) = &c.workflow {
                for f in [
                    &w.publish,
                    &w.publish_many,
                    &w.unpublish,
                    &w.unpublish_many,
                    &w.schedule,
                ] {
                    m.insert(f.clone(), need(Some(Action::Publish)));
                }
                m.insert(w.draft.clone(), need(Need::EDITOR));
                m.insert(w.discard.clone(), need(Need::EDITOR));
            }
        }
        RootMap(m)
    }

    /// The collection of a root field the schema has.
    pub(crate) fn collection_of(&self, field: &str) -> Option<&str> {
        self.0.get(field).map(|n| n.collection.as_str())
    }

    /// What `field` needs; for a field the schema does not have, what it
    /// would need if its collection existed (`None` for the free fields).
    pub(crate) fn need(&self, field: &str) -> Option<Need> {
        if FREE.contains(&field) {
            return None;
        }
        if let Some(n) = self.0.get(field) {
            return Some(n.clone());
        }
        Some(guess(field))
    }
}

/// The collection and action of a root field name the schema does not have,
/// read with the naming rules of [`Names`].
fn guess(field: &str) -> Need {
    const PREFIXES: [(&str, Option<Action>); 8] = [
        ("discard_draft_", Need::EDITOR),
        ("unpublish_", Some(Action::Publish)),
        ("publish_", Some(Action::Publish)),
        ("schedule_", Some(Action::Publish)),
        ("create_", Some(Action::Create)),
        ("update_", Some(Action::Update)),
        ("delete_", Some(Action::Delete)),
        ("", Some(Action::Read)),
    ];
    for (prefix, action) in PREFIXES {
        let Some(rest) = field.strip_prefix(prefix).filter(|r| !r.is_empty()) else {
            continue;
        };
        if prefix.is_empty() {
            for (suffix, action) in [("_list", Some(Action::Read)), ("_draft", Need::EDITOR)] {
                if let Some(c) = rest.strip_suffix(suffix).filter(|c| !c.is_empty()) {
                    return Need::new(c, action);
                }
            }
            return Need::new(rest, action);
        }
        let c = rest
            .strip_suffix("_many")
            .filter(|c| !c.is_empty())
            .unwrap_or(rest);
        return Need::new(c, action);
    }
    Need::new(field, Some(Action::Read))
}

/// A root field taken out of the document: its response key, where it was,
/// and the error it answers with.
pub(crate) struct Denied {
    pub key: Name,
    pub pos: Pos,
    pub error: GqlError,
}

impl Denied {
    pub(crate) fn server_error(&self) -> ServerError {
        let mut e = async_graphql::Error::from(self.error.clone()).into_server_error(self.pos);
        e.path = vec![async_graphql::PathSegment::Field(self.key.to_string())];
        e
    }
}

/// The gate's verdict on a document.
pub(crate) struct Gated {
    /// Removed root fields, in document order.
    pub denied: Vec<Denied>,
    /// Response keys of the operation's root fields, in document order (for
    /// putting the `null`s where the caller expects them).
    pub keys: Vec<Name>,
    /// Whether any root field is left to execute.
    pub rest: bool,
}

/// Check the root fields of the operation `doc` would run and remove those
/// `who` may not use. `None` when nothing was removed (or the operation
/// cannot be found, which the engine reports itself).
pub(crate) async fn check(
    doc: &mut ExecutableDocument,
    operation_name: Option<&str>,
    roots: &RootMap,
    who: &Accountability,
    backend: &dyn Backend,
) -> Option<Gated> {
    if who.admin {
        return None;
    }
    let before = usage(doc, operation_name);
    let mut fragments = std::mem::take(&mut doc.fragments);
    let gated = {
        let op = operation_mut(&mut doc.operations, operation_name)?;
        if !matches!(op.ty, OperationType::Query | OperationType::Mutation) {
            None
        } else {
            let mut cx = Walk {
                roots,
                who,
                backend,
                denied: Vec::new(),
                keys: Vec::new(),
                verdicts: HashMap::new(),
                seen: HashSet::new(),
            };
            cx.root(&mut op.selection_set.node, &mut fragments).await;
            if cx.denied.is_empty() {
                None
            } else {
                Some(Gated {
                    rest: cx.keys.len() > cx.denied.len(),
                    denied: cx.denied,
                    keys: cx.keys,
                })
            }
        }
    };
    doc.fragments = fragments;
    if gated.is_some() {
        prune(doc, operation_name, &before);
    }
    gated
}

fn operation_mut<'a>(
    ops: &'a mut DocumentOperations,
    name: Option<&str>,
) -> Option<&'a mut OperationDefinition> {
    match (ops, name) {
        (DocumentOperations::Single(op), _) => Some(&mut op.node),
        (DocumentOperations::Multiple(map), Some(n)) => map.get_mut(n).map(|op| &mut op.node),
        (DocumentOperations::Multiple(map), None) if map.len() == 1 => {
            map.values_mut().next().map(|op| &mut op.node)
        }
        _ => None,
    }
}

fn operation<'a>(
    ops: &'a DocumentOperations,
    name: Option<&str>,
) -> Option<&'a OperationDefinition> {
    match (ops, name) {
        (DocumentOperations::Single(op), _) => Some(&op.node),
        (DocumentOperations::Multiple(map), Some(n)) => map.get(n).map(|op| &op.node),
        (DocumentOperations::Multiple(map), None) if map.len() == 1 => {
            map.values().next().map(|op| &op.node)
        }
        _ => None,
    }
}

struct Walk<'a> {
    roots: &'a RootMap,
    who: &'a Accountability,
    backend: &'a dyn Backend,
    denied: Vec<Denied>,
    keys: Vec<Name>,
    /// One check per root field name.
    verdicts: HashMap<String, Result<(), GqlError>>,
    /// Fragments already walked (a cycle is the engine's error to report).
    seen: HashSet<Name>,
}

impl Walk<'_> {
    /// Walk a root-level selection set, removing denied fields. Fragments
    /// spread at the root are walked (and edited) in place.
    async fn root(
        &mut self,
        set: &mut SelectionSet,
        fragments: &mut HashMap<Name, Positioned<async_graphql::parser::types::FragmentDefinition>>,
    ) {
        let items = std::mem::take(&mut set.items);
        let mut kept = Vec::with_capacity(items.len());
        for mut item in items {
            match &mut item.node {
                Selection::Field(f) => {
                    let key = f
                        .node
                        .alias
                        .as_ref()
                        .map_or_else(|| f.node.name.node.clone(), |a| a.node.clone());
                    let first = !self.keys.contains(&key);
                    if first {
                        self.keys.push(key.clone());
                    }
                    if let Err(error) = self.verdict(f.node.name.node.as_str()).await {
                        if first && !self.denied.iter().any(|d| d.key == key) {
                            self.denied.push(Denied {
                                key,
                                pos: f.pos,
                                error,
                            });
                        }
                        continue;
                    }
                }
                Selection::InlineFragment(fr) => {
                    Box::pin(self.root(&mut fr.node.selection_set.node, fragments)).await;
                }
                Selection::FragmentSpread(sp) => {
                    let name = sp.node.fragment_name.node.clone();
                    if self.seen.insert(name.clone())
                        && let Some(mut def) = fragments.remove(&name)
                    {
                        Box::pin(self.root(&mut def.node.selection_set.node, fragments)).await;
                        fragments.insert(name, def);
                    }
                }
            }
            kept.push(item);
        }
        set.items = kept;
    }

    async fn verdict(&mut self, field: &str) -> Result<(), GqlError> {
        if let Some(v) = self.verdicts.get(field) {
            return v.clone();
        }
        let v = match self.roots.need(field) {
            None => Ok(()),
            Some(Need { collection, action }) => match action {
                Some(a) => self.backend.authorize(self.who, &collection, a).await,
                // Editors: update, else publish; the first error stands.
                None => match self
                    .backend
                    .authorize(self.who, &collection, Action::Update)
                    .await
                {
                    Ok(()) => Ok(()),
                    Err(first) => self
                        .backend
                        .authorize(self.who, &collection, Action::Publish)
                        .await
                        .map_err(|_| first),
                },
            },
        };
        self.verdicts.insert(field.to_string(), v.clone());
        v
    }
}

/// Fragments and variables an operation uses (through its selection, its
/// fragment spreads and directives).
#[derive(Debug, Default)]
struct Usage {
    fragments: HashSet<Name>,
    variables: HashSet<Name>,
}

fn usage(doc: &ExecutableDocument, operation_name: Option<&str>) -> Usage {
    let mut u = Usage::default();
    let Some(op) = operation(&doc.operations, operation_name) else {
        return u;
    };
    for d in &op.directives {
        directive_vars(&d.node, &mut u.variables);
    }
    let mut stack = vec![&op.selection_set.node];
    while let Some(set) = stack.pop() {
        for item in &set.items {
            match &item.node {
                Selection::Field(f) => {
                    for (_, v) in &f.node.arguments {
                        value_vars(&v.node, &mut u.variables);
                    }
                    for d in &f.node.directives {
                        directive_vars(&d.node, &mut u.variables);
                    }
                    stack.push(&f.node.selection_set.node);
                }
                Selection::InlineFragment(fr) => {
                    for d in &fr.node.directives {
                        directive_vars(&d.node, &mut u.variables);
                    }
                    stack.push(&fr.node.selection_set.node);
                }
                Selection::FragmentSpread(sp) => {
                    for d in &sp.node.directives {
                        directive_vars(&d.node, &mut u.variables);
                    }
                    let name = &sp.node.fragment_name.node;
                    if u.fragments.insert(name.clone())
                        && let Some(def) = doc.fragments.get(name)
                    {
                        for d in &def.node.directives {
                            directive_vars(&d.node, &mut u.variables);
                        }
                        stack.push(&def.node.selection_set.node);
                    }
                }
            }
        }
    }
    u
}

/// After fields were removed: drop the fragments and the variable
/// definitions that only the removed fields used, so the engine does not
/// reject the document for an unused one. What the caller's own document
/// left unused stays, and is reported as before.
fn prune(doc: &mut ExecutableDocument, operation_name: Option<&str>, before: &Usage) {
    let after = usage(doc, operation_name);
    doc.fragments
        .retain(|n, _| !before.fragments.contains(n) || after.fragments.contains(n));
    if let Some(op) = operation_mut(&mut doc.operations, operation_name) {
        op.variable_definitions.retain(|v| {
            let n = &v.node.name.node;
            !before.variables.contains(n) || after.variables.contains(n)
        });
    }
}

fn directive_vars(d: &Directive, out: &mut HashSet<Name>) {
    for (_, v) in &d.arguments {
        value_vars(&v.node, out);
    }
}

fn value_vars(v: &Value, out: &mut HashSet<Name>) {
    match v {
        Value::Variable(n) => {
            out.insert(n.clone());
        }
        Value::List(l) => l.iter().for_each(|v| value_vars(v, out)),
        Value::Object(o) => o.values().for_each(|v| value_vars(v, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use contentera_schema::{CollectionDef, FieldDef, FieldType, SchemaSnapshot};

    use super::*;

    fn need(c: &str, a: Option<Action>) -> Option<Need> {
        Some(Need::new(c, a))
    }

    #[test]
    fn missing_fields_read_like_the_names_of_a_collection() {
        let roots = RootMap::default();
        let r = Some(Action::Read);
        assert_eq!(roots.need("nope"), need("nope", r));
        assert_eq!(roots.need("nope_list"), need("nope", r));
        assert_eq!(roots.need("blog_post_list"), need("blog_post", r));
        assert_eq!(roots.need("nope_draft"), need("nope", Need::EDITOR));
        assert_eq!(
            roots.need("create_nope"),
            need("nope", Some(Action::Create))
        );
        assert_eq!(
            roots.need("create_nope_many"),
            need("nope", Some(Action::Create))
        );
        assert_eq!(
            roots.need("update_nope_many"),
            need("nope", Some(Action::Update))
        );
        assert_eq!(
            roots.need("delete_nope"),
            need("nope", Some(Action::Delete))
        );
        assert_eq!(
            roots.need("unpublish_nope_many"),
            need("nope", Some(Action::Publish))
        );
        assert_eq!(
            roots.need("publish_nope"),
            need("nope", Some(Action::Publish))
        );
        assert_eq!(
            roots.need("schedule_nope"),
            need("nope", Some(Action::Publish))
        );
        assert_eq!(roots.need("discard_draft_nope"), need("nope", Need::EDITOR));
        // a prefix alone is a collection of that name
        assert_eq!(roots.need("create_"), need("create_", r));
        assert_eq!(roots.need("_list"), need("_list", r));
        for free in FREE {
            assert_eq!(roots.need(free), None);
        }
    }

    #[test]
    fn existing_fields_use_the_generated_names() {
        // `a_list` the collection and `a`'s list field clash: the map follows
        // the names the schema really has.
        let snap = SchemaSnapshot::new(
            1,
            ["a", "a_list"]
                .into_iter()
                .map(|n| CollectionDef::new(n, vec![FieldDef::new("t", FieldType::String)])),
        );
        let names = Names::for_snapshot(&snap);
        let roots = RootMap::new(&names);
        for c in names.collections.values() {
            assert_eq!(
                roots.need(&c.list),
                need(&c.collection, Some(Action::Read)),
                "{}",
                c.list
            );
            assert_eq!(roots.need(&c.get), need(&c.collection, Some(Action::Read)));
            assert_eq!(
                roots.need(&c.delete_many),
                need(&c.collection, Some(Action::Delete))
            );
        }
    }
}
