//! A requested schema change, and what it makes of a collection. Nothing here
//! knows a database: Database Connect loads the current definition, stores the
//! new one and runs the plan.

use contentera_core::{Error, Result, Value};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    field::{FieldDef, FieldStorage, FieldType, validate_default},
    index::IndexDef,
    model::{CollectionDef, CollectionMode, FlexSettings, WorkflowMode},
    planner::{CompiledOp, OpClass},
    relation::{self, RelationDef, RelationPatch},
    workflow,
};

/// A collection before and after a change (`None` on create and drop).
pub type Derived = (Option<CollectionDef>, Option<CollectionDef>);

/// A requested schema change.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Change {
    CreateCollection(CollectionDef),
    DropCollection {
        collection: String,
    },
    /// Change collection-level metadata: annotations (any collection) and
    /// flex settings (flex collections only). Never DDL.
    UpdateCollection {
        collection: String,
        patch: CollectionPatch,
    },
    AddField {
        collection: String,
        field: FieldDef,
    },
    UpdateField {
        collection: String,
        field: String,
        patch: FieldPatch,
    },
    DropField {
        collection: String,
        field: String,
    },
    /// Declare a relation on `collection` (ADR-019). A many-to-one also adds
    /// its foreign key field `<name>_id`, or adopts an existing `uuid` field
    /// of that name.
    AddRelation {
        collection: String,
        relation: RelationDef,
    },
    UpdateRelation {
        collection: String,
        relation: String,
        patch: RelationPatch,
    },
    /// Remove a relation. A many-to-one keeps its foreign key column (with
    /// its data) as an ordinary `uuid` field; a many-to-many drops its
    /// junction table.
    DropRelation {
        collection: String,
        relation: String,
    },
    /// Declare a named index on `collection` (ADR-027). On an existing table
    /// the schema service builds it `CONCURRENTLY` before the registry
    /// transaction (see `SchemaService::apply_with`); inside a
    /// change set's transaction it is built in it.
    AddIndex {
        collection: String,
        index: IndexDef,
    },
    DropIndex {
        collection: String,
        index: String,
    },
}

impl Change {
    /// The collection the change applies to.
    pub fn collection(&self) -> &str {
        match self {
            Change::CreateCollection(def) => &def.name,
            Change::DropCollection { collection }
            | Change::UpdateCollection { collection, .. }
            | Change::AddField { collection, .. }
            | Change::UpdateField { collection, .. }
            | Change::DropField { collection, .. }
            | Change::AddRelation { collection, .. }
            | Change::UpdateRelation { collection, .. }
            | Change::DropRelation { collection, .. }
            | Change::AddIndex { collection, .. }
            | Change::DropIndex { collection, .. } => collection,
        }
    }

    /// Stable name of the change kind (`create_collection`, `add_field`, ...).
    pub fn name(&self) -> &'static str {
        match self {
            Change::CreateCollection(_) => "create_collection",
            Change::DropCollection { .. } => "drop_collection",
            Change::UpdateCollection { .. } => "update_collection",
            Change::AddField { .. } => "add_field",
            Change::UpdateField { .. } => "update_field",
            Change::DropField { .. } => "drop_field",
            Change::AddRelation { .. } => "add_relation",
            Change::UpdateRelation { .. } => "update_relation",
            Change::DropRelation { .. } => "drop_relation",
            Change::AddIndex { .. } => "add_index",
            Change::DropIndex { .. } => "drop_index",
        }
    }

    /// The change may build an index on an existing table, which
    /// `SchemaService::apply_with` does `CONCURRENTLY`, outside the
    /// registry transaction: a new declared index, or `indexed: true` on a
    /// field that keeps its name and type.
    pub fn builds_index(&self) -> bool {
        match self {
            Change::AddIndex { .. } => true,
            Change::UpdateField { patch, .. } => {
                patch.indexed == Some(true) && patch.name.is_none() && patch.field_type.is_none()
            }
            _ => false,
        }
    }
}

/// Partial update of a field. `default: Some(None)` clears the default,
/// `None` leaves it alone.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FieldPatch {
    pub name: Option<String>,
    pub field_type: Option<FieldType>,
    pub nullable: Option<bool>,
    pub unique: Option<bool>,
    #[serde(with = "contentera_core::twice")]
    pub default: Option<Option<Value>>,
    /// `Some(None)` clears the description, `None` leaves it alone.
    #[serde(with = "contentera_core::twice")]
    pub description: Option<Option<String>>,
    /// `Some(None)` clears the agent hint, `None` leaves it alone.
    #[serde(with = "contentera_core::twice")]
    pub agent_hint: Option<Option<String>>,
    /// Hybrid collections: `typed` promotes a flex field to a column of the
    /// table (ADR-023), copying its values. A `rewrite` change that cannot be
    /// combined with others; the other direction is refused.
    pub storage: Option<FieldStorage>,
    /// Keep (or drop) the field's index `(field, id)` (ADR-027).
    pub indexed: Option<bool>,
}

/// Partial update of a collection; `None` leaves a value alone. The
/// annotations use the same `Option<Option<_>>` convention as [`FieldPatch`]
/// (`Some(None)` clears). The flex settings only exist on flex collections.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CollectionPatch {
    /// The name people see; `Some(None)` (or an empty text) goes back to the
    /// one generated from the collection's name.
    #[serde(with = "contentera_core::twice")]
    pub display_name: Option<Option<String>>,
    pub show_in_menu: Option<bool>,
    #[serde(with = "contentera_core::twice")]
    pub description: Option<Option<String>>,
    #[serde(with = "contentera_core::twice")]
    pub agent_hint: Option<Option<String>>,
    pub infer_attributes: Option<bool>,
    pub max_attributes: Option<u32>,
    /// Turn the draft / publish workflow on or off (ADR-013). Turning it on
    /// adds the managed fields (existing items become `published`); turning it
    /// off drops them, which is `destructive` and needs `confirm`.
    pub workflow: Option<WorkflowMode>,
    /// Promote a flex collection to `typed` (ADR-018): a `rewrite` change that
    /// creates the table and copies the items. The other direction is refused,
    /// and so is combining this with any other change.
    pub mode: Option<CollectionMode>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct ApplyOptions {
    /// Compute and return the plan without executing anything.
    pub dry_run: bool,
    /// Allow Rewrite / Destructive operations.
    pub confirm: bool,
}

/// What happened (or would happen) for a change.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeReport {
    /// The change was executed and committed.
    pub applied: bool,
    pub dry_run: bool,
    /// The plan contains Rewrite/Destructive steps and `confirm` was not set;
    /// nothing was executed.
    pub confirmation_required: bool,
    /// Schema version after the change (current version if nothing was applied).
    pub version: i64,
    /// Most dangerous class in the plan.
    pub class: OpClass,
    pub operations: Vec<CompiledOp>,
    /// Resulting definition of the affected collection (`None` after a drop).
    pub collection: Option<CollectionDef>,
}

impl Change {
    /// Validation that needs no database.
    pub fn check(&self) -> Result<()> {
        check(self)
    }

    /// The collection as it is and as it will be. `current` is the stored
    /// definition of [`collection`](Self::collection), if there is one.
    pub fn derive(&self, current: Option<CollectionDef>) -> Result<Derived> {
        derive(self, current)
    }
}

/// Validation that needs no database.
fn check(change: &Change) -> Result<()> {
    match change {
        Change::CreateCollection(c) => {
            // The managed workflow fields are added when the change is
            // resolved; validate the definition as it will then be.
            let mut c = c.clone();
            if c.has_workflow() {
                add_workflow_fields(&mut c)?;
            }
            server_assigned_junctions(&mut c);
            attach_fk_fields(&mut c);
            c.validate()
        }
        Change::AddField { collection, field } => {
            crate::ident::validate_collection_name(collection)?;
            field.validate()
        }
        Change::UpdateField {
            collection,
            field,
            patch,
        } => {
            crate::ident::validate_collection_name(collection)?;
            crate::ident::validate_field_name(field)?;
            if let Some(n) = &patch.name {
                crate::ident::validate_field_name(n)?;
            }
            Ok(())
        }
        Change::DropField { collection, field } => {
            crate::ident::validate_collection_name(collection)?;
            crate::ident::validate_field_name(field)
        }
        Change::DropCollection { collection } | Change::UpdateCollection { collection, .. } => {
            crate::ident::validate_collection_name(collection)
        }
        Change::AddRelation {
            collection,
            relation,
        } => {
            crate::ident::validate_collection_name(collection)?;
            relation.validate()
        }
        Change::UpdateRelation {
            collection,
            relation,
            patch,
        } => {
            crate::ident::validate_collection_name(collection)?;
            crate::ident::validate_field_name(relation)?;
            if patch.is_empty() {
                return Err(Error::validation(
                    "nothing to change: give on_delete, required, inverse, description and/or agent_hint",
                ));
            }
            Ok(())
        }
        Change::DropRelation {
            collection,
            relation,
        } => {
            crate::ident::validate_collection_name(collection)?;
            crate::ident::validate_field_name(relation)
        }
        Change::AddIndex { collection, index } => {
            crate::ident::validate_collection_name(collection)?;
            crate::ident::validate_field_name(&index.name)
                .map_err(|e| Error::validation(format!("index name: {e}")))
        }
        Change::DropIndex { collection, index } => {
            crate::ident::validate_collection_name(collection)?;
            crate::ident::validate_field_name(index)
                .map_err(|e| Error::validation(format!("index name: {e}")))
        }
    }
}

fn derive(change: &Change, current: Option<CollectionDef>) -> Result<Derived> {
    let not_found = |c: &str| Error::not_found(format!("collection '{c}' does not exist"));
    match change {
        Change::CreateCollection(def) => {
            if current.is_some() {
                return Err(Error::conflict(format!(
                    "collection '{}' already exists",
                    def.name
                )));
            }
            let mut new = def.clone();
            server_assigned_junctions(&mut new);
            new.normalize_annotations();
            if new.has_workflow() {
                add_workflow_fields(&mut new)?;
            }
            attach_fk_fields(&mut new);
            new.validate()?;
            new.assign_ids();
            Ok((None, Some(new)))
        }
        Change::DropCollection { collection } => {
            let old = current.ok_or_else(|| not_found(collection))?;
            Ok((Some(old), None))
        }
        Change::UpdateCollection { collection, patch } => {
            let old = current.ok_or_else(|| not_found(collection))?;
            let wants_flex = patch.infer_attributes.is_some() || patch.max_attributes.is_some();
            if wants_flex && !old.has_flex_part() {
                return Err(Error::validation(format!(
                    "'{collection}' is a typed collection: infer_attributes and max_attributes only exist on flex and hybrid collections"
                )));
            }
            let mut new = old.clone();
            if let Some(mode) = patch.mode.filter(|m| *m != old.mode) {
                if old.mode != CollectionMode::Flex || mode != CollectionMode::Typed {
                    return Err(Error::validation(format!(
                        "cannot change the mode of '{collection}' from {} to {mode}: only a flex collection can be promoted to typed",
                        old.mode
                    )));
                }
                if wants_flex
                    || patch.display_name.is_some()
                    || patch.show_in_menu.is_some()
                    || patch.description.is_some()
                    || patch.agent_hint.is_some()
                    || patch.workflow.is_some()
                {
                    return Err(Error::validation(
                        "promoting a collection to typed cannot be combined with other changes",
                    ));
                }
                new.mode = CollectionMode::Typed;
                new.flex = FlexSettings::default();
                new.validate()?;
                return Ok((Some(old), Some(new)));
            }
            if let Some(i) = patch.infer_attributes {
                new.flex.infer_attributes = i;
            }
            if let Some(m) = patch.max_attributes {
                new.flex.max_attributes = m;
            }
            if let Some(n) = &patch.display_name {
                new.custom_display_name = n.clone();
            }
            if let Some(s) = patch.show_in_menu {
                new.show_in_menu = s;
            }
            if let Some(d) = &patch.description {
                new.description = d.clone();
            }
            if let Some(h) = &patch.agent_hint {
                new.agent_hint = h.clone();
            }
            match patch.workflow {
                Some(WorkflowMode::DraftPublish) if !old.has_workflow() => {
                    new.workflow = WorkflowMode::DraftPublish;
                    add_workflow_fields(&mut new)?;
                }
                Some(WorkflowMode::None) if old.has_workflow() => {
                    new.workflow = WorkflowMode::None;
                    new.fields.retain(|f| !workflow::is_managed(&f.name));
                }
                _ => {}
            }
            new.normalize_annotations();
            new.validate()?;
            Ok((Some(old), Some(new)))
        }
        Change::AddField { collection, field } => {
            let old = current.ok_or_else(|| not_found(collection))?;
            if old.field(&field.name).is_some() {
                return Err(Error::conflict(format!(
                    "field '{}' already exists in '{collection}'",
                    field.name
                )));
            }
            let mut new = old.clone();
            let mut f = field.clone();
            f.id = Uuid::new_v4();
            f.normalize_annotations();
            new.fields.push(f);
            new.validate()?;
            Ok((Some(old), Some(new)))
        }
        Change::UpdateField {
            collection,
            field,
            patch,
        } => {
            let old = current.ok_or_else(|| not_found(collection))?;
            let idx = old
                .fields
                .iter()
                .position(|f| &f.name == field)
                .ok_or_else(|| {
                    Error::not_found(format!("field '{field}' does not exist in '{collection}'"))
                })?;
            refuse_managed(&old, field)?;
            refuse_fk_field(&old, field, patch)?;
            check_storage_patch(&old, &old.fields[idx], patch)?;
            let mut new = old.clone();
            apply_patch(&mut new.fields[idx], patch);
            new.fields[idx].normalize_annotations();
            // The declared indexes follow a renamed field.
            let renamed = new.fields[idx].name.clone();
            for k in new.indexes.iter_mut().flat_map(|i| i.fields.iter_mut()) {
                if &k.field == field {
                    k.field = renamed.clone();
                }
            }
            new.validate()?;
            Ok((Some(old), Some(new)))
        }
        Change::DropField { collection, field } => {
            let old = current.ok_or_else(|| not_found(collection))?;
            if old.field(field).is_none() {
                return Err(Error::not_found(format!(
                    "field '{field}' does not exist in '{collection}'"
                )));
            }
            refuse_managed(&old, field)?;
            refuse_fk_field(&old, field, &FieldPatch::default())?;
            if let Some(i) = crate::index::using_field(&old, field).next() {
                return Err(Error::validation(format!(
                    "field '{field}' is in index '{}' of '{collection}': drop the index first",
                    i.name
                )));
            }
            let mut new = old.clone();
            new.fields.retain(|f| &f.name != field);
            Ok((Some(old), Some(new)))
        }
        Change::AddRelation {
            collection,
            relation,
        } => {
            let old = current.ok_or_else(|| not_found(collection))?;
            if old.relation(&relation.name).is_some() {
                return Err(Error::conflict(format!(
                    "relation '{}' already exists in '{collection}'",
                    relation.name
                )));
            }
            let mut new = old.clone();
            let mut r = relation.clone();
            r.id = Uuid::new_v4();
            r.junction = None;
            r.normalize(collection);
            new.relations.push(r);
            attach_fk_fields(&mut new);
            new.validate()?;
            new.assign_ids();
            Ok((Some(old), Some(new)))
        }
        Change::UpdateRelation {
            collection,
            relation,
            patch,
        } => {
            let old = current.ok_or_else(|| not_found(collection))?;
            let idx = old
                .relations
                .iter()
                .position(|r| &r.name == relation)
                .ok_or_else(|| relation_not_found(collection, relation))?;
            let mut new = old.clone();
            patch.apply(&mut new.relations[idx]);
            new.relations[idx].normalize(collection);
            new.relations[idx].validate()?;
            attach_fk_fields(&mut new);
            new.validate()?;
            Ok((Some(old), Some(new)))
        }
        Change::DropRelation {
            collection,
            relation,
        } => {
            let old = current.ok_or_else(|| not_found(collection))?;
            if old.relation(relation).is_none() {
                return Err(relation_not_found(collection, relation));
            }
            let mut new = old.clone();
            new.relations.retain(|r| &r.name != relation);
            Ok((Some(old), Some(new)))
        }
        Change::AddIndex { collection, index } => {
            let old = current.ok_or_else(|| not_found(collection))?;
            if old.index(&index.name).is_some() {
                return Err(Error::conflict(format!(
                    "index '{}' already exists in '{collection}'",
                    index.name
                )));
            }
            let mut new = old.clone();
            let mut i = index.clone();
            i.id = Uuid::new_v4();
            new.indexes.push(i);
            new.validate()?;
            Ok((Some(old), Some(new)))
        }
        Change::DropIndex { collection, index } => {
            let old = current.ok_or_else(|| not_found(collection))?;
            if old.index(index).is_none() {
                return Err(Error::not_found(format!(
                    "index '{index}' does not exist in '{collection}'"
                )));
            }
            let mut new = old.clone();
            new.indexes.retain(|i| &i.name != index);
            Ok((Some(old), Some(new)))
        }
    }
}

fn relation_not_found(collection: &str, relation: &str) -> Error {
    Error::not_found(format!(
        "relation '{relation}' does not exist in '{collection}'"
    ))
}

/// The junction tables of a new collection are named by the server: a name
/// sent by the client (for example a definition copied from `GET /schema`)
/// is ignored.
fn server_assigned_junctions(def: &mut CollectionDef) {
    let source = def.name.clone();
    for r in &mut def.relations {
        r.junction = None;
        r.normalize(&source);
    }
}

/// Give every many-to-one relation of `def` its foreign key field: an
/// existing field of that name is adopted (its nullability follows
/// `required`; a wrong type is refused by validation), otherwise a new
/// nullable or `NOT NULL` `uuid` field is added.
fn attach_fk_fields(def: &mut CollectionDef) {
    let mut add = Vec::new();
    for r in def.relations.iter().filter(|r| r.is_many_to_one()) {
        let fk = r.fk_field().expect("many_to_one");
        match def.fields.iter_mut().find(|f| f.name == fk) {
            Some(f) => f.nullable = !r.required,
            None => add.push(r.new_fk_field().expect("many_to_one")),
        }
    }
    for mut f in add {
        f.id = Uuid::new_v4();
        def.fields.push(f);
    }
}

/// The foreign key field of a many-to-one relation is managed by it: only
/// its annotations can be changed directly (`required` is the relation's).
fn refuse_fk_field(c: &CollectionDef, field: &str, patch: &FieldPatch) -> Result<()> {
    let Some(r) = relation::managing_relation(c, field) else {
        return Ok(());
    };
    // Its annotations, and whether it has an `indexed` index (the relation
    // already gives it a plain one; a second is the caller's choice).
    let annotations_only = patch.name.is_none()
        && patch.field_type.is_none()
        && patch.nullable.is_none()
        && patch.unique.is_none()
        && patch.default.is_none()
        && patch.storage.is_none()
        && (patch.description.is_some() || patch.agent_hint.is_some() || patch.indexed.is_some());
    if annotations_only {
        return Ok(());
    }
    Err(Error::validation(format!(
        "field '{field}' is the foreign key of relation '{}' of '{}': change the relation instead \
         (drop the relation to turn the field into an ordinary uuid field)",
        r.name, c.name
    )))
}

/// The managed workflow fields cannot be changed or dropped one by one.
fn refuse_managed(c: &CollectionDef, field: &str) -> Result<()> {
    if c.has_workflow() && workflow::is_managed(field) {
        return Err(Error::validation(format!(
            "field '{field}' is managed by the workflow of '{}': turn the workflow off to remove it",
            c.name
        )));
    }
    Ok(())
}

/// Add the managed workflow fields to `def` (see [`workflow`]). If the
/// definition already carries all of them (re-creating a collection from its
/// stored definition) it is left alone; a partial or clashing set is refused
/// so a user's own `status` field is never silently reinterpreted.
fn add_workflow_fields(def: &mut CollectionDef) -> Result<()> {
    let have: Vec<&str> = workflow::FIELDS
        .into_iter()
        .filter(|n| def.field(n).is_some())
        .collect();
    if have.len() == workflow::FIELDS.len() {
        return Ok(());
    }
    if let Some(n) = have.first() {
        return Err(Error::conflict(format!(
            "collection '{}' already has a field '{n}', a name the draft / publish workflow manages itself: rename or drop that field first",
            def.name
        )));
    }
    def.fields
        .extend(workflow::fields().into_iter().map(|mut f| {
            f.id = Uuid::new_v4();
            f
        }));
    Ok(())
}

/// Apply a patch to a field. When the type changes and no new default is given,
/// the old default is kept only if it is still valid for the new type.
fn apply_patch(f: &mut FieldDef, patch: &FieldPatch) {
    if let Some(n) = &patch.name {
        f.name = n.clone();
    }
    if let Some(t) = patch.field_type {
        f.field_type = t;
        if patch.default.is_none()
            && let Some(d) = &f.default
            && validate_default(t, d).is_err()
        {
            f.default = None;
        }
    }
    if let Some(n) = patch.nullable {
        f.nullable = n;
    }
    if let Some(u) = patch.unique {
        f.unique = u;
    }
    if let Some(d) = &patch.default {
        f.default = d.clone().filter(|v| !v.is_null());
    }
    if let Some(d) = &patch.description {
        f.description = d.clone();
    }
    if let Some(h) = &patch.agent_hint {
        f.agent_hint = h.clone();
    }
    if let Some(st) = patch.storage {
        f.storage = st;
    }
    if let Some(i) = patch.indexed {
        f.indexed = i;
    }
}

/// A change of a field's `storage`: only a flex field of a hybrid collection
/// can move, only to the table, and only on its own (ADR-023).
fn check_storage_patch(c: &CollectionDef, f: &FieldDef, patch: &FieldPatch) -> Result<()> {
    let Some(to) = patch.storage.filter(|s| *s != f.storage) else {
        return Ok(());
    };
    if !c.is_hybrid() {
        return Err(Error::validation(format!(
            "'{}' is a {} collection: storage applies to the fields of hybrid collections",
            c.name, c.mode
        )));
    }
    if to == FieldStorage::Flex {
        return Err(Error::validation(format!(
            "field '{}' is stored in the table: moving a typed field to the flex part is not supported",
            f.name
        )));
    }
    let other = patch.name.is_some()
        || patch.field_type.is_some()
        || patch.nullable.is_some()
        || patch.unique.is_some()
        || patch.default.is_some()
        || patch.description.is_some()
        || patch.agent_hint.is_some()
        || patch.indexed.is_some();
    if other {
        return Err(Error::validation(
            "promoting a field to the table cannot be combined with other changes",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note() -> CollectionDef {
        CollectionDef::new(
            "note",
            vec![
                FieldDef::new("title", FieldType::String),
                FieldDef::new("views", FieldType::Integer),
            ],
        )
    }

    fn with_index(field: &str) -> CollectionDef {
        let mut def = note();
        def.indexes.push(IndexDef {
            id: Uuid::new_v4(),
            name: "by_it".into(),
            fields: serde_json::from_value(serde_json::json!([field])).unwrap(),
            unique: false,
        });
        def
    }

    #[test]
    fn a_name_is_free_or_taken() {
        let create = Change::CreateCollection(note());
        let (old, new) = create.derive(None).unwrap();
        assert!(old.is_none());
        assert_eq!(new.unwrap().fields.len(), 2);
        assert!(matches!(
            create.derive(Some(note())),
            Err(Error::Conflict(_))
        ));
        let drop = Change::DropCollection {
            collection: "note".into(),
        };
        assert!(matches!(drop.derive(None), Err(Error::NotFound(_))));
        assert!(drop.derive(Some(note())).unwrap().1.is_none());
    }

    #[test]
    fn an_index_follows_its_renamed_field_and_keeps_it_from_being_dropped() {
        let rename = Change::UpdateField {
            collection: "note".into(),
            field: "views".into(),
            patch: FieldPatch {
                name: Some("reads".into()),
                ..FieldPatch::default()
            },
        };
        let (_, new) = rename.derive(Some(with_index("views"))).unwrap();
        assert_eq!(new.unwrap().indexes[0].fields[0].field, "reads");
        let drop = Change::DropField {
            collection: "note".into(),
            field: "views".into(),
        };
        assert!(matches!(
            drop.derive(Some(with_index("views"))),
            Err(Error::Validation(_))
        ));
        let (_, new) = drop.derive(Some(with_index("title"))).unwrap();
        assert!(new.unwrap().field("views").is_none());
    }

    #[test]
    fn a_workflow_brings_its_fields_and_takes_them_away() {
        let turn = |workflow| Change::UpdateCollection {
            collection: "note".into(),
            patch: CollectionPatch {
                workflow: Some(workflow),
                ..CollectionPatch::default()
            },
        };
        let (_, on) = turn(WorkflowMode::DraftPublish)
            .derive(Some(note()))
            .unwrap();
        let on = on.unwrap();
        assert!(workflow::FIELDS.iter().all(|f| on.field(f).is_some()));
        let drop = Change::DropField {
            collection: "note".into(),
            field: workflow::STATUS.into(),
        };
        assert!(matches!(
            drop.derive(Some(on.clone())),
            Err(Error::Validation(_))
        ));
        let (_, off) = turn(WorkflowMode::None).derive(Some(on)).unwrap();
        assert_eq!(off.unwrap().fields.len(), 2);
    }

    #[test]
    fn only_a_flex_collection_can_become_a_table() {
        let change = Change::UpdateCollection {
            collection: "note".into(),
            patch: CollectionPatch {
                mode: Some(CollectionMode::Typed),
                ..CollectionPatch::default()
            },
        };
        let mut flex = note();
        flex.mode = CollectionMode::Flex;
        let (_, new) = change.derive(Some(flex)).unwrap();
        assert_eq!(new.unwrap().mode, CollectionMode::Typed);
        let mut hybrid = note();
        hybrid.mode = CollectionMode::Hybrid;
        assert!(matches!(
            change.derive(Some(hybrid)),
            Err(Error::Validation(_))
        ));
    }
}
