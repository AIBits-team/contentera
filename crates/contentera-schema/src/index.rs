//! Indexes declared in the schema (ADR-027).
//!
//! A collection declares named indexes over one or more of its typed fields,
//! each field ascending or descending (written like a `sort`: `"score"`,
//! `"-score"`), and a field can ask for a single-field index with
//! `indexed: true`. Every list sorts by the requested fields and then by
//! `id ASC`, so a non-unique index ends with `id ASC` as well: the index then
//! has exactly the order a list asks for and PostgreSQL reads the first page
//! from it without sorting.

use std::collections::HashSet;

use contentera_core::{Error, Result};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::{
    field::{FieldDef, FieldStorage, FieldType},
    ident,
    model::{CollectionDef, CollectionMode},
};

/// Most indexes a collection may declare (the `indexed` shortcuts not counted).
pub const MAX_INDEXES: usize = 32;

/// Most fields in one index.
pub const MAX_INDEX_FIELDS: usize = 8;

/// One key of an index: a field and its direction. JSON: `"score"` or
/// `"-score"` (descending), the same form as a list's `sort`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IndexKey {
    pub field: String,
    pub desc: bool,
}

impl IndexKey {
    pub fn asc(field: impl Into<String>) -> Self {
        IndexKey {
            field: field.into(),
            desc: false,
        }
    }

    pub fn desc(field: impl Into<String>) -> Self {
        IndexKey {
            field: field.into(),
            desc: true,
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.strip_prefix('-') {
            Some(f) => IndexKey::desc(f),
            None => IndexKey::asc(s),
        }
    }
}

impl std::fmt::Display for IndexKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.desc {
            f.write_str("-")?;
        }
        f.write_str(&self.field)
    }
}

impl Serialize for IndexKey {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for IndexKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(IndexKey::parse(&String::deserialize(d)?))
    }
}

/// A named index of a collection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexDef {
    /// Stable identity. Assigned by the server when absent.
    #[serde(default, skip_serializing_if = "Uuid::is_nil")]
    pub id: Uuid,
    /// Lower case, letters, digits and `_`; unique within the collection.
    pub name: String,
    /// The keys in order, `"-field"` for descending.
    pub fields: Vec<IndexKey>,
    /// No two items may have the same values in these fields (`NULL`s never
    /// collide, as for a unique field).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unique: bool,
}

impl IndexDef {
    pub fn new(name: impl Into<String>, fields: Vec<IndexKey>) -> Self {
        IndexDef {
            id: Uuid::nil(),
            name: name.into(),
            fields,
            unique: false,
        }
    }

    pub fn unique(mut self) -> Self {
        self.unique = true;
        self
    }

    /// The PostgreSQL index of this declaration on `table`.
    pub fn physical_name(&self, table: &str) -> String {
        ident::index_name(table, &self.name, "ix")
    }

    /// The columns of the PostgreSQL index: the declared keys, then `id ASC`
    /// (the list tie-breaker) for a non-unique index that does not list `id`.
    pub fn columns(&self) -> Vec<IndexKey> {
        with_tie_breaker(self.fields.clone(), self.unique)
    }

    /// The same index under the same name, without its identity (two
    /// declarations are the same index when this is equal).
    pub fn shape(&self) -> (&str, &[IndexKey], bool) {
        (&self.name, &self.fields, self.unique)
    }
}

/// The physical index of a field declared `indexed: true`.
pub fn field_index_name(table: &str, field: &str) -> String {
    ident::index_name(table, field, "idx")
}

/// The columns of a field's `indexed: true` index: the field, then `id`.
pub fn field_index_columns(field: &str) -> Vec<IndexKey> {
    with_tie_breaker(vec![IndexKey::asc(field)], false)
}

fn with_tie_breaker(mut keys: Vec<IndexKey>, unique: bool) -> Vec<IndexKey> {
    if !unique && !keys.iter().any(|k| k.field == "id") {
        keys.push(IndexKey::asc("id"));
    }
    keys
}

/// Field types an index can hold. `text` is excluded because a btree entry
/// is limited to about a third of a page: one long text would make every
/// later write of it fail. `json` has no useful order.
pub fn indexable(t: FieldType) -> bool {
    !matches!(t, FieldType::Text | FieldType::Json)
}

fn check_indexable(what: &str, f: &FieldDef, c: &CollectionDef) -> Result<()> {
    if !indexable(f.field_type) {
        return Err(Error::validation(format!(
            "{what}: field '{}' is of type {} and cannot be indexed (text and json values can be too long \
             for an index entry, and json has no order); use a string field",
            f.name, f.field_type
        )));
    }
    if c.is_hybrid() && f.storage == FieldStorage::Flex {
        return Err(Error::validation(format!(
            "{what}: field '{}' is stored in the flex part, which indexes every attribute by itself; \
             only fields stored in the table (storage: typed) can be in an index",
            f.name
        )));
    }
    Ok(())
}

/// Check the indexes of `c` (called by [`CollectionDef::validate`]).
pub fn validate(c: &CollectionDef) -> Result<()> {
    let wants = !c.indexes.is_empty() || c.fields.iter().any(|f| f.indexed);
    if !wants {
        return Ok(());
    }
    if c.mode == CollectionMode::Flex {
        return Err(Error::validation(format!(
            "'{}' is a flex collection: its values are indexed by the flex engine, one index per attribute \
             type covering filters and sorts; indexes cannot be declared",
            c.name
        )));
    }
    for f in c.fields.iter().filter(|f| f.indexed) {
        check_indexable("indexed", f, c)?;
    }
    if c.indexes.len() > MAX_INDEXES {
        return Err(Error::validation(format!(
            "a collection can declare at most {MAX_INDEXES} indexes"
        )));
    }
    let mut names = HashSet::new();
    for idx in &c.indexes {
        ident::validate_field_name(&idx.name)
            .map_err(|e| Error::validation(format!("index name: {e}")))?;
        if !names.insert(idx.name.as_str()) {
            return Err(Error::validation(format!(
                "duplicate index name '{}'",
                idx.name
            )));
        }
        let what = format!("index '{}'", idx.name);
        if idx.fields.is_empty() || idx.fields.len() > MAX_INDEX_FIELDS {
            return Err(Error::validation(format!(
                "{what}: give between 1 and {MAX_INDEX_FIELDS} fields"
            )));
        }
        let mut seen = HashSet::new();
        for k in &idx.fields {
            if !seen.insert(k.field.as_str()) {
                return Err(Error::validation(format!(
                    "{what}: field '{}' is listed twice",
                    k.field
                )));
            }
            if ident::is_system_column(&k.field) {
                continue;
            }
            match c.field(&k.field) {
                Some(f) => check_indexable(&what, f, c)?,
                None => {
                    return Err(Error::validation(format!(
                        "{what}: '{}' has no field '{}'",
                        c.name, k.field
                    )));
                }
            }
        }
    }
    Ok(())
}

/// The declared indexes that use field `field`.
pub fn using_field<'a>(c: &'a CollectionDef, field: &'a str) -> impl Iterator<Item = &'a IndexDef> {
    c.indexes
        .iter()
        .filter(move |i| i.fields.iter().any(|k| k.field == field))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post() -> CollectionDef {
        CollectionDef::new(
            "post",
            vec![
                FieldDef::new("title", FieldType::String),
                FieldDef::new("score", FieldType::Integer),
                FieldDef::new("body", FieldType::Text),
                FieldDef::new("meta", FieldType::Json),
            ],
        )
    }

    #[test]
    fn keys_read_and_write_like_a_sort() {
        let i: IndexDef = serde_json::from_value(
            serde_json::json!({"name": "top", "fields": ["-score", "title"]}),
        )
        .unwrap();
        assert_eq!(
            i.fields,
            vec![IndexKey::desc("score"), IndexKey::asc("title")]
        );
        assert!(!i.unique);
        let v = serde_json::to_value(&i).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"name": "top", "fields": ["-score", "title"]})
        );
        assert!(
            serde_json::from_value::<IndexDef>(
                serde_json::json!({"name": "x", "fields": [], "bogus": 1})
            )
            .is_err()
        );
    }

    #[test]
    fn non_unique_indexes_end_with_the_tie_breaker() {
        let i = IndexDef::new("top", vec![IndexKey::desc("score")]);
        assert_eq!(
            i.columns(),
            vec![IndexKey::desc("score"), IndexKey::asc("id")]
        );
        assert_eq!(i.clone().unique().columns(), vec![IndexKey::desc("score")]);
        let with_id = IndexDef::new("x", vec![IndexKey::asc("score"), IndexKey::desc("id")]);
        assert_eq!(with_id.columns(), with_id.fields);
        assert_eq!(i.physical_name("c_post"), "c_post_top_ix");
        assert_eq!(field_index_name("c_post", "score"), "c_post_score_idx");
        assert_eq!(field_index_columns("score").len(), 2);
    }

    #[test]
    fn validation() {
        let ok = |idx: IndexDef| {
            let mut c = post();
            c.indexes.push(idx);
            c.validate()
        };
        ok(IndexDef::new(
            "top",
            vec![IndexKey::desc("score"), IndexKey::asc("created_at")],
        ))
        .unwrap();
        ok(IndexDef::new("t", vec![IndexKey::asc("title")]).unique()).unwrap();
        for bad in [
            IndexDef::new("top", vec![]),
            IndexDef::new("top", vec![IndexKey::asc("nope")]),
            IndexDef::new("top", vec![IndexKey::asc("body")]),
            IndexDef::new("top", vec![IndexKey::asc("meta")]),
            IndexDef::new("top", vec![IndexKey::asc("score"), IndexKey::desc("score")]),
            IndexDef::new("Top", vec![IndexKey::asc("score")]),
            IndexDef::new("id", vec![IndexKey::asc("score")]),
            IndexDef::new(
                "t",
                (0..9).map(|i| IndexKey::asc(format!("f{i}"))).collect(),
            ),
        ] {
            assert!(ok(bad.clone()).is_err(), "{bad:?}");
        }
        let mut c = post();
        c.indexes
            .push(IndexDef::new("a", vec![IndexKey::asc("score")]));
        c.indexes
            .push(IndexDef::new("a", vec![IndexKey::asc("title")]));
        assert!(c.validate().is_err(), "duplicate name");

        // the shortcut
        let mut c = post();
        c.fields[1].indexed = true;
        c.validate().unwrap();
        c.fields[2].indexed = true;
        assert!(c.validate().is_err(), "text");

        // flex collections index every attribute themselves
        let mut f = post();
        f.mode = CollectionMode::Flex;
        f.fields.truncate(2);
        f.validate().unwrap();
        f.fields[1].indexed = true;
        assert!(f.validate().is_err());

        // hybrid: typed fields only
        let mut h = post();
        h.mode = CollectionMode::Hybrid;
        h.fields[1] = FieldDef::new("score", FieldType::Integer).flex();
        h.validate().unwrap();
        h.indexes
            .push(IndexDef::new("top", vec![IndexKey::desc("score")]));
        assert!(h.validate().is_err());
        h.indexes[0].fields = vec![IndexKey::asc("title")];
        h.validate().unwrap();
    }
}
