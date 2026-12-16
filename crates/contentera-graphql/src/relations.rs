//! Relations between collections, derived from the snapshot.
//!
//! Two sources, in this order:
//!
//! * **typed relations** (ADR-019), declared in the schema: a `many_to_one`
//!   gives a field `<relation>` on the source (the referenced item, through
//!   its key `<relation>_id`) and a one-to-many on the target, named by the
//!   relation's `inverse` or, without one, `<source>_by_<relation>_id`; a
//!   `many_to_many` gives a field `<relation>` on the source (the linked
//!   items, in link order) and, when it names an `inverse`, a `linked`
//!   one-to-many on the target. These are always present.
//! * **the convention** of ADR-006 / ADR-018, when enabled: a `uuid` field
//!   called `<collection>_id` that no typed relation manages, where
//!   `<collection>` is an existing collection, is a many-to-one reference to
//!   that collection's `id`; it gives a field `<collection>` on the source and
//!   `<source>_by_<fk field>` on the target. Flex collections relate only
//!   this way.
//!
//! This is the only place that decides what a relation is; REST `expand`
//! uses it too.

use std::collections::{BTreeMap, HashSet};

use contentera_schema::{FieldType, SchemaSnapshot, relation::managing_relation};

/// Many-to-one: `source.fk` references `target.id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManyToOne {
    /// GraphQL field name on the source type (the relation name, or the
    /// target collection's name for the convention).
    pub name: String,
    pub source: String,
    pub fk: String,
    pub target: String,
}

/// One-to-many: the reverse of a [`ManyToOne`], on the target type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneToMany {
    /// GraphQL field name on the target type: the relation's inverse, or
    /// `<source>_by_<fk>`.
    pub name: String,
    /// The collection that holds the foreign key.
    pub source: String,
    /// The key field on `source`; for a `linked` relation, the
    /// many-to-many list field of `source`.
    pub fk: String,
    /// The collection the field is on.
    pub target: String,
    /// The inverse of a many-to-many (ADR-019 B2): the `source` items whose
    /// list `fk` contains this item's id.
    pub linked: bool,
}

/// A typed many-to-many relation: the item field `name` of `source` holds
/// the ids of the linked `target` items, in link order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManyToMany {
    pub name: String,
    pub source: String,
    pub target: String,
}

#[derive(Debug, Clone, Default)]
pub struct Relations {
    /// By source collection.
    pub many_to_one: BTreeMap<String, Vec<ManyToOne>>,
    /// By target collection (the type the field is added to).
    pub one_to_many: BTreeMap<String, Vec<OneToMany>>,
    /// By source collection.
    pub many_to_many: BTreeMap<String, Vec<ManyToMany>>,
}

impl Relations {
    /// Typed relations and the convention.
    pub fn derive(snapshot: &SchemaSnapshot) -> Relations {
        Relations::new(snapshot, true)
    }

    /// Typed relations, plus the convention when `convention` is set
    /// (`CONTENTERA_GRAPHQL_INFER_RELATIONS`).
    pub fn new(snapshot: &SchemaSnapshot, convention: bool) -> Relations {
        let mut rel = Relations::default();
        // Field names already used on each type: real fields, the system
        // columns and relations derived so far. A relation whose name is
        // taken is skipped, so the generated schema is always valid.
        let mut used: BTreeMap<&str, HashSet<String>> = snapshot
            .collections
            .values()
            .map(|c| {
                let mut names: HashSet<String> = c.fields.iter().map(|f| f.name.clone()).collect();
                names.extend(
                    contentera_schema::ident::SYSTEM_COLUMNS
                        .iter()
                        .map(|s| s.to_string()),
                );
                (c.name.as_str(), names)
            })
            .collect();
        // Typed relations first: their names were checked by the registry.
        for source in snapshot.collections.values() {
            for r in &source.relations {
                if snapshot.collection(&r.target).is_none() {
                    continue;
                }
                used.get_mut(source.name.as_str())
                    .expect("source")
                    .insert(r.name.clone());
                let Some(fk) = r.fk_field() else {
                    rel.many_to_many
                        .entry(source.name.clone())
                        .or_default()
                        .push(ManyToMany {
                            name: r.name.clone(),
                            source: source.name.clone(),
                            target: r.target.clone(),
                        });
                    // The read side of a many-to-many inverse exists only
                    // under its declared name.
                    if let Some(inverse) = &r.inverse {
                        used.get_mut(r.target.as_str())
                            .expect("target")
                            .insert(inverse.clone());
                        rel.one_to_many
                            .entry(r.target.clone())
                            .or_default()
                            .push(OneToMany {
                                name: inverse.clone(),
                                source: source.name.clone(),
                                fk: r.name.clone(),
                                target: r.target.clone(),
                                linked: true,
                            });
                    }
                    continue;
                };
                let reverse = r
                    .inverse
                    .clone()
                    .unwrap_or_else(|| format!("{}_by_{fk}", source.name));
                rel.many_to_one
                    .entry(source.name.clone())
                    .or_default()
                    .push(ManyToOne {
                        name: r.name.clone(),
                        source: source.name.clone(),
                        fk: fk.clone(),
                        target: r.target.clone(),
                    });
                let target_used = used.get_mut(r.target.as_str()).expect("target");
                if r.inverse.is_some() || !target_used.contains(&reverse) {
                    target_used.insert(reverse.clone());
                    rel.one_to_many
                        .entry(r.target.clone())
                        .or_default()
                        .push(OneToMany {
                            name: reverse,
                            source: source.name.clone(),
                            fk,
                            target: r.target.clone(),
                            linked: false,
                        });
                }
            }
        }
        if !convention {
            return rel;
        }
        for source in snapshot.collections.values() {
            for f in &source.fields {
                if f.field_type != FieldType::Uuid || managing_relation(source, &f.name).is_some() {
                    continue;
                }
                let Some(target_name) = f.name.strip_suffix("_id").filter(|t| !t.is_empty()) else {
                    continue;
                };
                let Some(target) = snapshot.collection(target_name) else {
                    continue;
                };
                let reverse = format!("{}_by_{}", source.name, f.name);
                // A real field (or an earlier relation) of that name wins.
                if used[source.name.as_str()].contains(target_name)
                    || used[target.name.as_str()].contains(&reverse)
                {
                    continue;
                }
                used.get_mut(source.name.as_str())
                    .expect("source")
                    .insert(target_name.to_string());
                used.get_mut(target.name.as_str())
                    .expect("target")
                    .insert(reverse.clone());
                rel.many_to_one
                    .entry(source.name.clone())
                    .or_default()
                    .push(ManyToOne {
                        name: target_name.to_string(),
                        source: source.name.clone(),
                        fk: f.name.clone(),
                        target: target_name.to_string(),
                    });
                rel.one_to_many
                    .entry(target.name.clone())
                    .or_default()
                    .push(OneToMany {
                        name: reverse,
                        source: source.name.clone(),
                        fk: f.name.clone(),
                        target: target.name.clone(),
                        linked: false,
                    });
            }
        }
        rel
    }

    pub fn m2o_of(&self, collection: &str) -> &[ManyToOne] {
        self.many_to_one.get(collection).map_or(&[], Vec::as_slice)
    }

    pub fn o2m_of(&self, collection: &str) -> &[OneToMany] {
        self.one_to_many.get(collection).map_or(&[], Vec::as_slice)
    }

    pub fn m2m_of(&self, collection: &str) -> &[ManyToMany] {
        self.many_to_many.get(collection).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use contentera_schema::{CollectionDef, FieldDef};

    use super::*;

    fn coll(name: &str, fields: &[(&str, FieldType)]) -> CollectionDef {
        CollectionDef::new(
            name,
            fields.iter().map(|(n, t)| FieldDef::new(*n, *t)).collect(),
        )
    }

    #[test]
    fn derives_from_the_naming_convention_only() {
        let snap = SchemaSnapshot::new(
            1,
            [
                coll("author", &[("name", FieldType::String)]),
                coll(
                    "article",
                    &[
                        ("author_id", FieldType::Uuid),
                        ("editor_id", FieldType::Uuid), // no `editor` collection
                        ("category_id", FieldType::String), // not a uuid
                        ("owner", FieldType::Uuid),     // not `_id`
                    ],
                ),
            ],
        );
        let r = Relations::derive(&snap);
        let m2o = r.m2o_of("article");
        assert_eq!(m2o.len(), 1);
        assert_eq!(
            (m2o[0].name.as_str(), m2o[0].fk.as_str()),
            ("author", "author_id")
        );
        let o2m = r.o2m_of("author");
        assert_eq!(o2m.len(), 1);
        assert_eq!(o2m[0].name, "article_by_author_id");
        assert!(r.o2m_of("article").is_empty() && r.m2o_of("author").is_empty());
    }

    #[test]
    fn a_real_field_wins_over_a_derived_one() {
        let snap = SchemaSnapshot::new(
            1,
            [
                coll("author", &[]),
                coll(
                    "article",
                    &[
                        ("author_id", FieldType::Uuid),
                        ("author", FieldType::String),
                    ],
                ),
            ],
        );
        assert!(Relations::derive(&snap).m2o_of("article").is_empty());
    }

    #[test]
    fn a_taken_name_skips_the_relation() {
        // `id` collides with the system column, and `author` (the m2o name)
        // with a collection called `post_by_author_id` having a field `author`... keep it simple:
        // a collection named like the derived reverse field's owner field.
        let snap = SchemaSnapshot::new(
            1,
            [
                coll("id", &[]),
                coll("thing", &[("id_id", FieldType::Uuid)]),
                coll("author", &[("post_by_author_id", FieldType::String)]),
                coll("post", &[("author_id", FieldType::Uuid)]),
            ],
        );
        let r = Relations::derive(&snap);
        assert!(r.m2o_of("thing").is_empty(), "`id` is a system column");
        assert!(r.o2m_of("author").is_empty(), "taken by a real field");
        assert!(r.m2o_of("post").is_empty());
    }

    #[test]
    fn self_reference_by_convention() {
        let snap = SchemaSnapshot::new(1, [coll("node", &[("node_id", FieldType::Uuid)])]);
        let r = Relations::derive(&snap);
        assert_eq!(r.m2o_of("node")[0].name, "node");
        assert_eq!(r.o2m_of("node")[0].name, "node_by_node_id");
    }

    #[test]
    fn typed_relations_win_over_the_convention() {
        use contentera_schema::RelationDef;
        let person = coll("person", &[]);
        let tag = coll("tag", &[]);
        let article = coll("article", &[("person_id", FieldType::Uuid)])
            .with_relation(RelationDef::many_to_one("author", "person").with_inverse("articles"))
            .with_relation(RelationDef::many_to_one("editor", "person"))
            .with_relation(RelationDef::many_to_many("tags", "tag"));
        let snap = SchemaSnapshot::new(1, [person, tag, article]);
        let r = Relations::new(&snap, false);
        let m2o: Vec<(&str, &str)> = r
            .m2o_of("article")
            .iter()
            .map(|m| (m.name.as_str(), m.fk.as_str()))
            .collect();
        assert_eq!(m2o, [("author", "author_id"), ("editor", "editor_id")]);
        let o2m: Vec<&str> = r.o2m_of("person").iter().map(|o| o.name.as_str()).collect();
        assert_eq!(o2m, ["articles", "article_by_editor_id"]);
        assert_eq!(r.m2m_of("article")[0].target, "tag");
        // a many-to-many inverse has a read side only when it is named
        assert!(r.o2m_of("tag").is_empty());
        let tag = coll("tag", &[]);
        let post = coll("post", &[])
            .with_relation(RelationDef::many_to_many("tags", "tag").with_inverse("posts"));
        let r = Relations::new(&SchemaSnapshot::new(1, [tag, post]), false);
        let o2m = &r.o2m_of("tag")[0];
        assert_eq!(
            (
                o2m.name.as_str(),
                o2m.source.as_str(),
                o2m.fk.as_str(),
                o2m.linked
            ),
            ("posts", "post", "tags", true)
        );
        // the convention adds `person` for the plain field, nothing for the
        // managed keys
        let r = Relations::derive(&snap);
        let m2o: Vec<&str> = r
            .m2o_of("article")
            .iter()
            .map(|m| m.name.as_str())
            .collect();
        assert_eq!(m2o, ["author", "editor", "person"]);
    }
}
