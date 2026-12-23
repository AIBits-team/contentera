//! Typed relations between collections (ADR-019).
//!
//! A relation is declared on its **source** collection:
//!
//! * `many_to_one`: the source holds a foreign key column `<name>_id`
//!   (a managed `uuid` field) referencing `c_<target>.id`, with an
//!   `ON DELETE` rule. Its inverse, seen from the target, is a one-to-many.
//! * `many_to_many`: a junction table `j_<source>__<name>` holds the pairs
//!   (`source_id`, `target_id`, `position`). The relation has no column; its
//!   value on an item is the ordered list of related ids.
//!
//! Both sides must be typed collections: flex collections keep the
//! convention-only relations of ADR-018. This module holds the definition,
//! its pure validation, the physical names derived from it and the checks
//! that need the whole schema (targets, inverse names, drops).

use std::collections::{BTreeMap, HashMap};

use contentera_core::{Error, Result};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    field::{FieldDef, FieldType},
    ident::{self, MAX_IDENT_LEN, SYSTEM_COLUMNS},
    model::{CollectionDef, SchemaSnapshot},
};

/// Most relations one collection may declare.
pub const MAX_RELATIONS: usize = 64;

/// Prefix of every junction table.
pub const JUNCTION_PREFIX: &str = "j_";
/// Columns of a junction table.
pub const JUNCTION_SOURCE: &str = "source_id";
pub const JUNCTION_TARGET: &str = "target_id";
pub const JUNCTION_POSITION: &str = "position";

/// Suffix of the foreign key column of a many-to-one relation.
pub const FK_SUFFIX: &str = "_id";

/// Longest relation name: `<name>_id` must still be a valid column name.
pub const MAX_RELATION_NAME_LEN: usize = MAX_IDENT_LEN - FK_SUFFIX.len();

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    ManyToOne,
    ManyToMany,
}

impl RelationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RelationKind::ManyToOne => "many_to_one",
            RelationKind::ManyToMany => "many_to_many",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "many_to_one" => Ok(RelationKind::ManyToOne),
            "many_to_many" => Ok(RelationKind::ManyToMany),
            other => Err(Error::validation(format!(
                "unknown relation kind '{other}' (expected 'many_to_one' or 'many_to_many')"
            ))),
        }
    }
}

impl std::fmt::Display for RelationKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What happens to the referencing side when a target item is deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnDelete {
    /// The delete is refused while references exist (`409 relation_restricted`).
    Restrict,
    /// Referencing items (many-to-one) or links (many-to-many) are deleted too.
    Cascade,
    /// The foreign key becomes `null` (many-to-one, optional relations only).
    SetNull,
}

impl OnDelete {
    pub fn as_str(self) -> &'static str {
        match self {
            OnDelete::Restrict => "restrict",
            OnDelete::Cascade => "cascade",
            OnDelete::SetNull => "set_null",
        }
    }

    /// The SQL action. `RESTRICT` (not `NO ACTION`) so the check happens at
    /// once, inside the statement that deletes.
    pub fn sql(self) -> &'static str {
        match self {
            OnDelete::Restrict => "RESTRICT",
            OnDelete::Cascade => "CASCADE",
            OnDelete::SetNull => "SET NULL",
        }
    }
}

impl std::fmt::Display for OnDelete {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A relation declared on its source collection. JSON:
///
/// ```json
/// {"name": "author", "kind": "many_to_one", "target": "person",
///  "on_delete": "restrict", "required": false, "inverse": "articles"}
/// {"name": "tags", "kind": "many_to_many", "target": "tag",
///  "on_delete": "cascade", "inverse": "posts", "junction": "j_post__tags"}
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationDef {
    /// Stable identity. Assigned by the server when absent.
    #[serde(default, skip_serializing_if = "Uuid::is_nil")]
    pub id: Uuid,
    pub name: String,
    pub kind: RelationKind,
    /// The target collection (may be the source itself).
    pub target: String,
    /// Default: `restrict` for many-to-one, `cascade` for many-to-many.
    /// Always present once the server has accepted the definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_delete: Option<OnDelete>,
    /// Many-to-one only: the foreign key is `NOT NULL`.
    #[serde(default)]
    pub required: bool,
    /// Name of the inverse side on the target (one-to-many for a
    /// many-to-one, many-to-many for a many-to-many). Read-only there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverse: Option<String>,
    /// Many-to-many only: the junction table, chosen by the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub junction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_hint: Option<String>,
}

impl RelationDef {
    pub fn many_to_one(name: impl Into<String>, target: impl Into<String>) -> Self {
        RelationDef {
            id: Uuid::nil(),
            name: name.into(),
            kind: RelationKind::ManyToOne,
            target: target.into(),
            on_delete: None,
            required: false,
            inverse: None,
            junction: None,
            description: None,
            agent_hint: None,
        }
    }

    pub fn many_to_many(name: impl Into<String>, target: impl Into<String>) -> Self {
        RelationDef {
            kind: RelationKind::ManyToMany,
            ..RelationDef::many_to_one(name, target)
        }
    }

    pub fn on_delete(mut self, rule: OnDelete) -> Self {
        self.on_delete = Some(rule);
        self
    }

    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    pub fn with_inverse(mut self, inverse: impl Into<String>) -> Self {
        self.inverse = Some(inverse.into());
        self
    }

    pub fn is_many_to_one(&self) -> bool {
        self.kind == RelationKind::ManyToOne
    }

    pub fn is_many_to_many(&self) -> bool {
        self.kind == RelationKind::ManyToMany
    }

    /// The effective `ON DELETE` rule.
    pub fn delete_rule(&self) -> OnDelete {
        self.on_delete.unwrap_or(match self.kind {
            RelationKind::ManyToOne => OnDelete::Restrict,
            RelationKind::ManyToMany => OnDelete::Cascade,
        })
    }

    /// The foreign key column of a many-to-one relation (`<name>_id`).
    pub fn fk_field(&self) -> Option<String> {
        self.is_many_to_one()
            .then(|| format!("{}{FK_SUFFIX}", self.name))
    }

    /// The junction table of a many-to-many relation of `source`.
    pub fn junction_table(&self, source: &str) -> Option<String> {
        self.is_many_to_many().then(|| {
            self.junction
                .clone()
                .unwrap_or_else(|| junction_table_name(source, &self.name))
        })
    }

    /// Fill the defaults the server decides: the delete rule, the junction
    /// name (new relations only), trimmed annotations.
    pub fn normalize(&mut self, source: &str) {
        self.on_delete = Some(self.delete_rule());
        if self.is_many_to_many() && self.junction.is_none() {
            self.junction = Some(junction_table_name(source, &self.name));
        }
        if self.is_many_to_one() {
            self.junction = None;
        }
        crate::annotation::normalize(&mut self.description);
        crate::annotation::normalize(&mut self.agent_hint);
    }

    /// Checks that need nothing but the definition itself.
    pub fn validate(&self) -> Result<()> {
        let what = format!("relation '{}'", self.name);
        ident::validate_field_name(&self.name)
            .map_err(|e| Error::validation(format!("{what}: {e}")))?;
        if self.name.len() > MAX_RELATION_NAME_LEN {
            return Err(Error::validation(format!(
                "{what}: a relation name has at most {MAX_RELATION_NAME_LEN} characters"
            )));
        }
        ident::validate_collection_name(&self.target)
            .map_err(|e| Error::validation(format!("{what}: target: {e}")))?;
        if let Some(inv) = &self.inverse {
            ident::validate_field_name(inv)
                .map_err(|e| Error::validation(format!("{what}: inverse: {e}")))?;
        }
        crate::annotation::validate(&what, "description", self.description.as_deref())?;
        crate::annotation::validate(&what, "agent_hint", self.agent_hint.as_deref())?;
        match self.kind {
            RelationKind::ManyToOne => {
                if self.required && self.delete_rule() == OnDelete::SetNull {
                    return Err(Error::validation(format!(
                        "{what}: on_delete 'set_null' needs an optional relation (required: false)"
                    )));
                }
                if self.junction.is_some() {
                    return Err(Error::validation(format!(
                        "{what}: only a many_to_many relation has a junction table"
                    )));
                }
            }
            RelationKind::ManyToMany => {
                if self.required {
                    return Err(Error::validation(format!(
                        "{what}: 'required' only applies to many_to_one relations"
                    )));
                }
                if self.delete_rule() == OnDelete::SetNull {
                    return Err(Error::validation(format!(
                        "{what}: on_delete of a many_to_many relation is 'cascade' or 'restrict'"
                    )));
                }
                if let Some(j) = &self.junction {
                    check_junction_name(j)?;
                }
            }
        }
        Ok(())
    }

    /// The managed foreign key field of a many-to-one relation, as it is
    /// created when the field does not exist yet.
    pub fn new_fk_field(&self) -> Option<FieldDef> {
        let name = self.fk_field()?;
        let mut f = FieldDef::new(name, FieldType::Uuid).with_description(format!(
            "Id of the related '{}' item (relation '{}').",
            self.target, self.name
        ));
        f.nullable = !self.required;
        Some(f)
    }
}

/// A partial update of a relation; `None` leaves a value alone. The kind, the
/// target and the name cannot change (drop the relation and add it again).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RelationPatch {
    pub on_delete: Option<OnDelete>,
    pub required: Option<bool>,
    /// `Some(None)` removes the inverse.
    #[serde(with = "contentera_core::twice")]
    pub inverse: Option<Option<String>>,
    #[serde(with = "contentera_core::twice")]
    pub description: Option<Option<String>>,
    #[serde(with = "contentera_core::twice")]
    pub agent_hint: Option<Option<String>>,
}

impl RelationPatch {
    pub fn is_empty(&self) -> bool {
        *self == RelationPatch::default()
    }

    pub fn apply(&self, r: &mut RelationDef) {
        if let Some(d) = self.on_delete {
            r.on_delete = Some(d);
        }
        if let Some(q) = self.required {
            r.required = q;
        }
        if let Some(i) = &self.inverse {
            r.inverse = i.clone();
        }
        if let Some(d) = &self.description {
            r.description = d.clone();
        }
        if let Some(h) = &self.agent_hint {
            r.agent_hint = h.clone();
        }
    }
}

/// `j_<source>__<relation>`, shortened with a stable hash when it would
/// not fit in a PostgreSQL identifier.
pub fn junction_table_name(source: &str, relation: &str) -> String {
    ident::fit_ident(&format!("{JUNCTION_PREFIX}{source}__{relation}"), "")
}

fn check_junction_name(j: &str) -> Result<()> {
    let ok = j.starts_with(JUNCTION_PREFIX)
        && j.len() <= MAX_IDENT_LEN
        && j.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if ok {
        Ok(())
    } else {
        Err(Error::validation(format!(
            "invalid junction table name '{}'",
            j.escape_debug()
        )))
    }
}

/// Name of the foreign key constraint of `table.column`.
pub fn fk_constraint(table: &str, column: &str) -> String {
    ident::index_name(table, column, "fkey")
}

/// The checks of a collection's own relations that need no other collection:
/// valid definitions, unique names, no clash with fields, and for every
/// many-to-one its managed foreign key field (`uuid`, nullable unless
/// required, no default).
pub fn validate_own(c: &CollectionDef) -> Result<()> {
    if c.relations.is_empty() {
        return Ok(());
    }
    if c.is_flex() {
        return Err(Error::validation(format!(
            "collection '{}' is a flex collection: typed relations (ADR-019) need typed collections on both sides; \
             flex collections relate by the `<collection>_id` convention (ADR-018)",
            c.name
        )));
    }
    if c.relations.len() > MAX_RELATIONS {
        return Err(Error::validation(format!(
            "a collection can have at most {MAX_RELATIONS} relations"
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for r in &c.relations {
        r.validate()?;
        if !seen.insert(r.name.as_str()) {
            return Err(Error::validation(format!(
                "duplicate relation name '{}'",
                r.name
            )));
        }
        if c.field(&r.name).is_some() {
            return Err(Error::validation(format!(
                "relation '{}' has the name of a field of '{}'",
                r.name, c.name
            )));
        }
        if let Some(fk) = r.fk_field() {
            let Some(f) = c.field(&fk) else {
                return Err(Error::validation(format!(
                    "relation '{}' needs its foreign key field '{fk}'",
                    r.name
                )));
            };
            check_fk_field(r, f)?;
        }
    }
    Ok(())
}

/// The foreign key field must be able to hold the relation.
pub fn check_fk_field(r: &RelationDef, f: &FieldDef) -> Result<()> {
    if f.field_type != FieldType::Uuid {
        return Err(Error::validation(format!(
            "relation '{}': field '{}' must be of type uuid to hold the foreign key (it is {})",
            r.name, f.name, f.field_type
        )));
    }
    if f.default.as_ref().is_some_and(|d| !d.is_null()) {
        return Err(Error::validation(format!(
            "relation '{}': the foreign key field '{}' cannot have a default",
            r.name, f.name
        )));
    }
    if f.nullable == r.required {
        return Err(Error::validation(format!(
            "relation '{}': the foreign key field '{}' must be {} because the relation is {}",
            r.name,
            f.name,
            if r.required { "NOT NULL" } else { "nullable" },
            if r.required { "required" } else { "optional" }
        )));
    }
    Ok(())
}

/// The relation that manages field `field` of `c`, if any.
pub fn managing_relation<'a>(c: &'a CollectionDef, field: &str) -> Option<&'a RelationDef> {
    c.relations
        .iter()
        .find(|r| r.fk_field().as_deref() == Some(field))
}

/// A relation seen from its target: the inverse side.
#[derive(Debug, Clone, PartialEq)]
pub struct Incoming<'a> {
    pub source: &'a str,
    pub relation: &'a RelationDef,
}

/// Every relation whose target is `target`, from every collection of `schema`.
pub fn incoming<'a>(schema: &'a SchemaSnapshot, target: &str) -> Vec<Incoming<'a>> {
    schema
        .collections
        .values()
        .flat_map(|c| {
            c.relations
                .iter()
                .filter(move |r| r.target == target)
                .map(move |r| Incoming {
                    source: c.name.as_str(),
                    relation: r,
                })
        })
        .collect()
}

/// Check the relations around collection `name` in `schema`, the schema as it
/// will be once the change is applied (`name` absent: it is being dropped).
///
/// * every relation of `name` targets an existing typed collection;
/// * a dropped collection is no relation's target (other than its own),
///   `409 conflict`;
/// * on every collection involved, field names, relation names and the
///   inverse names of incoming relations are all different.
pub fn validate_in_schema(schema: &SchemaSnapshot, name: &str) -> Result<()> {
    let Some(c) = schema.collection(name) else {
        let refs: Vec<String> = incoming(schema, name)
            .into_iter()
            .filter(|i| i.source != name)
            .map(|i| format!("'{}.{}'", i.source, i.relation.name))
            .collect();
        if !refs.is_empty() {
            return Err(Error::conflict(format!(
                "collection '{name}' is the target of relation {}: drop {} first",
                refs.join(", "),
                if refs.len() == 1 { "it" } else { "them" }
            )));
        }
        return Ok(());
    };
    let mut namespaces = vec![name.to_string()];
    for r in &c.relations {
        let Some(t) = schema.collection(&r.target) else {
            return Err(Error::validation(format!(
                "relation '{}': target collection '{}' does not exist",
                r.name, r.target
            )));
        };
        if t.is_flex() {
            return Err(Error::validation(format!(
                "relation '{}': target collection '{}' is a flex collection; typed relations need typed \
                 collections on both sides (ADR-019)",
                r.name, r.target
            )));
        }
        if !namespaces.contains(&r.target) {
            namespaces.push(r.target.clone());
        }
    }
    for n in &namespaces {
        check_namespace(schema, n)?;
    }
    Ok(())
}

/// Names visible on the items of `name`: system columns, fields, relations
/// and the inverses of incoming relations must all differ.
fn check_namespace(schema: &SchemaSnapshot, name: &str) -> Result<()> {
    let Some(c) = schema.collection(name) else {
        return Ok(());
    };
    let mut owners: HashMap<&str, String> = HashMap::new();
    for s in SYSTEM_COLUMNS {
        owners.insert(s, "a system column".into());
    }
    for f in &c.fields {
        owners.insert(&f.name, format!("field '{}'", f.name));
    }
    for r in &c.relations {
        owners.insert(&r.name, format!("relation '{}'", r.name));
    }
    let mut incoming: BTreeMap<(&str, &str), &RelationDef> = BTreeMap::new();
    for i in self::incoming(schema, name) {
        incoming.insert((i.source, i.relation.name.as_str()), i.relation);
    }
    for ((source, rel), r) in incoming {
        let Some(inv) = r.inverse.as_deref() else {
            continue;
        };
        let me = format!("the inverse '{inv}' of relation '{source}.{rel}'");
        if let Some(other) = owners.get(inv) {
            return Err(Error::validation(format!(
                "{me} clashes with {other} of '{name}'"
            )));
        }
        owners.insert(inv, me);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coll(name: &str, fields: Vec<FieldDef>, relations: Vec<RelationDef>) -> CollectionDef {
        let mut c = CollectionDef::new(name, fields);
        c.relations = relations;
        c
    }

    fn fk(name: &str) -> FieldDef {
        FieldDef::new(name, FieldType::Uuid)
    }

    #[test]
    fn json_shape_and_defaults() {
        let r: RelationDef =
            serde_json::from_str(r#"{"name":"author","kind":"many_to_one","target":"person"}"#)
                .unwrap();
        assert_eq!(r.delete_rule(), OnDelete::Restrict);
        assert_eq!(r.fk_field().as_deref(), Some("author_id"));
        assert!(!r.required && r.inverse.is_none());
        let mut m: RelationDef =
            serde_json::from_str(r#"{"name":"tags","kind":"many_to_many","target":"tag"}"#)
                .unwrap();
        assert_eq!(m.delete_rule(), OnDelete::Cascade);
        m.normalize("post");
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["on_delete"], "cascade");
        assert_eq!(v["junction"], "j_post__tags");
        assert!(v.get("id").is_none() && v.get("inverse").is_none());
        assert!(
            serde_json::from_str::<RelationDef>(
                r#"{"name":"a","kind":"one_to_many","target":"b"}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<RelationDef>(
                r#"{"name":"a","kind":"many_to_one","target":"b","bogus":1}"#
            )
            .is_err()
        );
    }

    #[test]
    fn definition_rules() {
        RelationDef::many_to_one("author", "person")
            .validate()
            .unwrap();
        let bad = [
            RelationDef::many_to_one("Author", "person"),
            RelationDef::many_to_one("author", "Person"),
            RelationDef::many_to_one("id", "person"),
            RelationDef::many_to_one("a".repeat(61), "person"),
            RelationDef::many_to_one("author", "person")
                .required()
                .on_delete(OnDelete::SetNull),
            RelationDef::many_to_many("tags", "tag").required(),
            RelationDef::many_to_many("tags", "tag").on_delete(OnDelete::SetNull),
            RelationDef::many_to_one("author", "person").with_inverse("Bad"),
        ];
        for b in bad {
            assert!(b.validate().is_err(), "{b:?}");
        }
        RelationDef::many_to_one("a".repeat(60), "person")
            .validate()
            .unwrap();
    }

    #[test]
    fn junction_names_fit() {
        assert_eq!(junction_table_name("post", "tags"), "j_post__tags");
        let long = junction_table_name(&"a".repeat(61), &"b".repeat(60));
        assert!(long.len() <= MAX_IDENT_LEN && long.starts_with("j_aaa"));
        assert_ne!(
            long,
            junction_table_name(&"a".repeat(61), &format!("{}c", "b".repeat(59)))
        );
        check_junction_name(&long).unwrap();
        assert!(check_junction_name("c_post").is_err());
    }

    #[test]
    fn own_relations_need_their_fk_field() {
        let r = RelationDef::many_to_one("author", "person");
        let c = coll("article", vec![], vec![r.clone()]);
        assert!(validate_own(&c).is_err());
        let c = coll("article", vec![fk("author_id")], vec![r.clone()]);
        validate_own(&c).unwrap();
        // nullability must follow `required`
        let c = coll("article", vec![fk("author_id")], vec![r.clone().required()]);
        assert!(validate_own(&c).is_err());
        let c = coll(
            "article",
            vec![FieldDef::new("author_id", FieldType::String)],
            vec![r.clone()],
        );
        assert!(validate_own(&c).is_err());
        // clash with a field name, duplicate names
        let c = coll(
            "article",
            vec![fk("author_id"), FieldDef::new("author", FieldType::String)],
            vec![r.clone()],
        );
        assert!(validate_own(&c).is_err());
        let c = coll("article", vec![fk("author_id")], vec![r.clone(), r.clone()]);
        assert!(validate_own(&c).is_err());
        // flex collections have none
        let mut c = coll("article", vec![fk("author_id")], vec![r]);
        c.mode = crate::CollectionMode::Flex;
        assert!(validate_own(&c).is_err());
    }

    #[test]
    fn schema_checks() {
        let person = coll(
            "person",
            vec![FieldDef::new("name", FieldType::String)],
            vec![],
        );
        let article = coll(
            "article",
            vec![fk("author_id")],
            vec![RelationDef::many_to_one("author", "person").with_inverse("articles")],
        );
        let s = SchemaSnapshot::new(1, [person.clone(), article.clone()]);
        validate_in_schema(&s, "article").unwrap();
        validate_in_schema(&s, "person").unwrap();

        // missing target
        let s2 = SchemaSnapshot::new(1, [article.clone()]);
        assert!(matches!(
            validate_in_schema(&s2, "article"),
            Err(Error::Validation(_))
        ));
        // dropping the target is a conflict
        assert!(matches!(
            validate_in_schema(&s2, "person"),
            Err(Error::Conflict(_))
        ));
        // a self reference does not block the drop
        let node = coll(
            "node",
            vec![fk("parent_id")],
            vec![RelationDef::many_to_one("parent", "node").with_inverse("children")],
        );
        let s3 = SchemaSnapshot::new(1, [node.clone()]);
        validate_in_schema(&s3, "node").unwrap();
        validate_in_schema(&SchemaSnapshot::new(1, [article.clone()]), "node").unwrap();

        // the inverse clashes with a field of the target
        let mut p2 = person.clone();
        p2.fields.push(FieldDef::new("articles", FieldType::Text));
        let s4 = SchemaSnapshot::new(1, [p2, article.clone()]);
        assert!(validate_in_schema(&s4, "article").is_err());
        assert!(validate_in_schema(&s4, "person").is_err());

        // two inverses of one name on one target
        let mut other = article.clone();
        other.name = "review".into();
        let s5 = SchemaSnapshot::new(1, [person.clone(), article.clone(), other]);
        assert!(validate_in_schema(&s5, "review").is_err());

        // flex target
        let mut fp = person.clone();
        fp.mode = crate::CollectionMode::Flex;
        let s6 = SchemaSnapshot::new(1, [fp, article]);
        assert!(validate_in_schema(&s6, "article").is_err());
        // self inverse equal to its own relation name
        let mut n2 = node;
        n2.relations[0].inverse = Some("parent".into());
        assert!(validate_in_schema(&SchemaSnapshot::new(1, [n2]), "node").is_err());
    }

    #[test]
    fn patches_apply() {
        let mut r = RelationDef::many_to_one("author", "person").with_inverse("x");
        let p = RelationPatch {
            on_delete: Some(OnDelete::SetNull),
            inverse: Some(None),
            ..Default::default()
        };
        assert!(!p.is_empty() && RelationPatch::default().is_empty());
        p.apply(&mut r);
        assert_eq!(r.delete_rule(), OnDelete::SetNull);
        assert!(r.inverse.is_none());
    }
}
