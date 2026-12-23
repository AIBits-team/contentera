//! The Operation IR: the protocol-independent description of a content
//! operation (ADR-003). Everything here is plain data with a JSON form.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::{Map, Value as Json};

use crate::{filter::Filter, key::ItemKey};

/// A record's data: field name -> JSON value.
pub type Record = Map<String, Json>;

pub const DEFAULT_LIMIT: u32 = 100;
pub const MAX_LIMIT: u32 = 1000;
/// Most items in one `create`, ids in one `Target::Ids`.
pub const MAX_BATCH: usize = 1000;
/// Most sort keys in one read.
pub const MAX_SORT_KEYS: usize = 16;

/// One content operation. JSON: `{"op": "read" | "create" | "update" | "delete", ...}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Operation {
    Read(ReadOp),
    Create(CreateOp),
    Update(UpdateOp),
    Delete(DeleteOp),
}

impl Operation {
    pub fn collection(&self) -> &str {
        match self {
            Operation::Read(o) => &o.collection,
            Operation::Create(o) => &o.collection,
            Operation::Update(o) => &o.collection,
            Operation::Delete(o) => &o.collection,
        }
    }
}

fn default_limit() -> u32 {
    DEFAULT_LIMIT
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadOp {
    pub collection: String,
    /// Fields to return; `None` means every readable field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<FieldSelector>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Filter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sort: Vec<SortSpec>,
    /// 1..=1000, default 100.
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub offset: u64,
    /// Also return the number of rows matching the filter (ignoring limit/offset).
    #[serde(default)]
    pub total_count: bool,
}

impl ReadOp {
    pub fn new(collection: impl Into<String>) -> Self {
        ReadOp {
            collection: collection.into(),
            fields: None,
            filter: None,
            sort: Vec::new(),
            limit: DEFAULT_LIMIT,
            offset: 0,
            total_count: false,
        }
    }
}

/// An entry of `ReadOp::fields`.
///
/// JSON: a plain string selects a field (`"title"`); a single-key object
/// selects fields of related records (`{"author": ["name", "email"]}`).
/// `{"author": ["name"]}` is the dotted path `author.name`
/// ([`FieldSelector::paths`]), which the adapters resolve level by level:
/// each level of relations is one more batched read through the enforcement
/// point with the caller's permissions on the related collection (ADR-019
/// B2, REST `fields=title,author.name`). The SQL compiler reads one
/// collection and answers `not_supported` for a nested selector.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldSelector {
    Field(String),
    Nested {
        field: String,
        fields: Vec<FieldSelector>,
    },
}

impl FieldSelector {
    pub fn field(name: impl Into<String>) -> Self {
        FieldSelector::Field(name.into())
    }

    /// The selection as dotted paths: `"title"` is `title`,
    /// `{"author": ["name", {"org": ["name"]}]}` is `author.name` and
    /// `author.org.name`; an empty nested list selects every field
    /// (`author.*`).
    pub fn paths(&self) -> Vec<String> {
        match self {
            FieldSelector::Field(f) => vec![f.clone()],
            FieldSelector::Nested { field, fields } if fields.is_empty() => {
                vec![format!("{field}.*")]
            }
            FieldSelector::Nested { field, fields } => fields
                .iter()
                .flat_map(FieldSelector::paths)
                .map(|p| format!("{field}.{p}"))
                .collect(),
        }
    }
}

impl From<&str> for FieldSelector {
    fn from(s: &str) -> Self {
        FieldSelector::Field(s.to_string())
    }
}

impl Serialize for FieldSelector {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            FieldSelector::Field(f) => s.serialize_str(f),
            FieldSelector::Nested { field, fields } => {
                use serde::ser::SerializeMap;
                let mut m = s.serialize_map(Some(1))?;
                m.serialize_entry(field, fields)?;
                m.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for FieldSelector {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        fn from_json<E: de::Error>(v: Json, depth: usize) -> Result<FieldSelector, E> {
            if depth > 8 {
                return Err(E::custom("field selection is nested too deeply"));
            }
            match v {
                Json::String(s) => Ok(FieldSelector::Field(s)),
                Json::Object(m) if m.len() == 1 => {
                    let (field, children) = m.into_iter().next().expect("one entry");
                    let Json::Array(items) = children else {
                        return Err(E::custom(format!(
                            "nested selection of '{field}' must be an array of fields"
                        )));
                    };
                    let fields = items
                        .into_iter()
                        .map(|i| from_json(i, depth + 1))
                        .collect::<Result<_, E>>()?;
                    Ok(FieldSelector::Nested { field, fields })
                }
                _ => Err(E::custom(
                    "a field selector is a string or a single-key object like {\"author\": [\"name\"]}",
                )),
            }
        }
        from_json(Json::deserialize(d)?, 0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SortSpec {
    pub field: String,
    #[serde(default)]
    pub desc: bool,
}

impl SortSpec {
    pub fn asc(field: impl Into<String>) -> Self {
        SortSpec {
            field: field.into(),
            desc: false,
        }
    }
    pub fn desc(field: impl Into<String>) -> Self {
        SortSpec {
            field: field.into(),
            desc: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateOp {
    pub collection: String,
    /// 1..=1000 records, inserted atomically (all or none).
    pub items: Vec<Record>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateOp {
    pub collection: String,
    pub target: Target,
    /// Fields to change. Must not be empty.
    pub patch: Record,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteOp {
    pub collection: String,
    pub target: Target,
}

/// Which rows an update or delete applies to. JSON: `{"id": <key>}`,
/// `{"ids": [<key>, ...]}` or `{"filter": {...}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Id(ItemKey),
    Ids(Vec<ItemKey>),
    Filter(Filter),
}

/// Which version of an item a read returns (ADR-017). `Published` is what
/// readers see. `Draft` overlays the pending draft version of items that have
/// one on top of the published item, for callers who may update or publish.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemVersion {
    #[default]
    Published,
    Draft,
}

impl ItemVersion {
    /// `published` or `draft` (case-insensitive).
    pub fn parse(s: &str) -> Option<ItemVersion> {
        match s.trim().to_ascii_lowercase().as_str() {
            "published" => Some(ItemVersion::Published),
            "draft" => Some(ItemVersion::Draft),
            _ => None,
        }
    }
}

/// A step of the content workflow (ADR-013) on the items of a collection that
/// has one. Adapters build it from their protocol's request; the enforcement
/// point checks the `publish` permission and runs it as an update of the
/// managed workflow fields (`status`, `published_at`, `publish_at`,
/// `unpublish_at`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum WorkflowOp {
    /// `status` becomes `published`, `published_at` the current time and a
    /// pending `publish_at` is consumed. An item that is already published
    /// is left alone unless it has a pending draft version (ADR-017), which
    /// then becomes the published content. With `expected_draft_version` the
    /// publish only happens if the item's pending draft still has exactly
    /// that version (`0`: no draft), otherwise it is a `409`; for one item.
    Publish {
        #[serde(default)]
        expected_draft_version: Option<i64>,
    },
    /// A published item goes back to `draft` (or to `archived`); a pending
    /// `unpublish_at` is consumed. Items that are not published are left
    /// alone.
    Unpublish {
        #[serde(default)]
        archive: bool,
    },
    /// Set (`Some(Some(t))`), clear (`Some(None)`) or leave alone (`None`)
    /// the schedule. Timestamps are RFC 3339 and must lie in the future.
    Schedule {
        #[serde(default)]
        publish_at: Option<Option<String>>,
        #[serde(default)]
        unpublish_at: Option<Option<String>>,
    },
}

/// What the caller's permissions allow (produced by the enforcement point).
/// `Scope::default()` allows everything.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    /// Row-level rule, ANDed into read/update/delete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Filter>,
    /// Fields that may be read. `None` = all. System columns are always readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readable_fields: Option<Vec<String>>,
    /// Fields that may be written. `None` = all (system columns never writable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writable_fields: Option<Vec<String>>,
    /// Values forced on create and update (override what the client sent).
    /// May use `$CURRENT_USER`, `$CURRENT_ROLE` and `$NOW`.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub presets: Record,
    /// What the caller may read in the collections a filter reaches through
    /// relations (`{"author.name": ...}`, ADR-019 B2), by collection name:
    /// each entry's `filter` (the row filter, workflow visibility included)
    /// and `readable_fields` apply inside the path, exactly as on a direct
    /// read. `None` leaves related collections unrestricted; with `Some`, a
    /// collection that is not in the map may not be read at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<std::collections::BTreeMap<String, Scope>>,
}

impl Scope {
    /// No restrictions at all.
    pub fn unrestricted() -> Self {
        Scope::default()
    }
}

/// Result of executing an operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Output {
    /// Rows read, created, updated or deleted (as they were returned by
    /// RETURNING for writes), in a stable order.
    pub rows: Vec<Record>,
    /// Number of rows matching the filter, ignoring limit/offset. Only for
    /// reads with `total_count: true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_count: Option<u64>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::*;

    #[test]
    fn nested_selectors_are_dotted_paths() {
        let sel: Vec<FieldSelector> = serde_json::from_value(
            json!(["title", {"author": ["name", {"org": ["name"]}]}, {"tags": []}]),
        )
        .unwrap();
        let paths: Vec<String> = sel.iter().flat_map(FieldSelector::paths).collect();
        assert_eq!(paths, ["title", "author.name", "author.org.name", "tags.*"]);
    }

    #[test]
    fn read_defaults() {
        let op: Operation =
            serde_json::from_value(json!({"op": "read", "collection": "post"})).unwrap();
        let Operation::Read(r) = op else { panic!() };
        assert_eq!(r.limit, 100);
        assert_eq!(r.offset, 0);
        assert!(!r.total_count && r.fields.is_none() && r.filter.is_none() && r.sort.is_empty());
    }

    #[test]
    fn read_full_shape_roundtrips() {
        let src = json!({
            "op": "read",
            "collection": "post",
            "fields": ["title", {"author": ["name"]}],
            "filter": {"title": {"_icontains": "x"}},
            "sort": [{"field": "created_at", "desc": true}, {"field": "title"}],
            "limit": 10,
            "offset": 20,
            "total_count": true
        });
        let op: Operation = serde_json::from_value(src.clone()).unwrap();
        assert_eq!(serde_json::to_value(&op).unwrap(), {
            let mut v = src;
            v["sort"][1]["desc"] = json!(false);
            v
        });
    }

    #[test]
    fn targets_parse() {
        let id = Uuid::new_v4();
        let t: Target = serde_json::from_value(json!({"id": id})).unwrap();
        assert_eq!(t, Target::Id(id.into()));
        let t: Target = serde_json::from_value(json!({"ids": [id]})).unwrap();
        assert_eq!(t, Target::Ids(vec![id.into()]));
        let t: Target = serde_json::from_value(json!({"filter": {"a": 1}})).unwrap();
        assert!(matches!(t, Target::Filter(_)));
        assert!(serde_json::from_value::<Target>(json!({"id": 1.5})).is_err());
        assert!(serde_json::from_value::<Target>(json!({"where": {}})).is_err());
    }

    #[test]
    fn write_ops_parse() {
        let id = Uuid::new_v4();
        let op: Operation = serde_json::from_value(json!({
            "op": "update", "collection": "post", "target": {"id": id}, "patch": {"title": "x"}
        }))
        .unwrap();
        assert!(matches!(op, Operation::Update(_)));
        let op: Operation = serde_json::from_value(json!({
            "op": "create", "collection": "post", "items": [{"title": "a"}, {}]
        }))
        .unwrap();
        assert!(matches!(&op, Operation::Create(c) if c.items.len() == 2));
        let op: Operation = serde_json::from_value(json!({
            "op": "delete", "collection": "post", "target": {"ids": [id]}
        }))
        .unwrap();
        assert_eq!(op.collection(), "post");
    }

    #[test]
    fn unknown_keys_and_ops_are_rejected() {
        assert!(
            serde_json::from_value::<Operation>(
                json!({"op": "read", "collection": "p", "bogus": 1})
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<Operation>(json!({"op": "upsert", "collection": "p"}))
                .is_err()
        );
    }

    #[test]
    fn field_selector_shapes() {
        let v: Vec<FieldSelector> =
            serde_json::from_value(json!(["a", {"b": ["c", {"d": ["e"]}]}])).unwrap();
        assert_eq!(v.len(), 2);
        assert!(serde_json::from_value::<FieldSelector>(json!(5)).is_err());
        assert!(serde_json::from_value::<FieldSelector>(json!({"a": "b"})).is_err());
        assert!(serde_json::from_value::<FieldSelector>(json!({"a": [], "b": []})).is_err());
    }

    #[test]
    fn scope_defaults_to_unrestricted() {
        let s: Scope = serde_json::from_value(json!({})).unwrap();
        assert_eq!(s, Scope::unrestricted());
        let s: Scope = serde_json::from_value(json!({
            "filter": {"author": "$CURRENT_USER"},
            "readable_fields": ["title"],
            "presets": {"author": "$CURRENT_USER"}
        }))
        .unwrap();
        assert!(s.filter.is_some() && s.writable_fields.is_none());
    }
}
