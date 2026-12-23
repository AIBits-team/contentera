//! Migration planner: diffs an old collection definition against a new one
//! and produces typed [`Operation`]s, each classified by how dangerous it is.
//!
//! The planner is pure (no I/O). It cannot know whether a table is populated,
//! so classification is deliberately conservative: anything that *may* rewrite
//! the table or fail on existing data is `Rewrite`.

use std::collections::HashSet;

use contentera_core::{Error, Result, Value};
use serde::{Deserialize, Serialize};

use crate::{
    ddl,
    field::{FieldDef, FieldType},
    index::{self, IndexKey},
    model::{CollectionDef, CollectionMode},
    relation::{self, OnDelete, RelationDef},
    workflow,
};

/// How disruptive a migration step is. Ordered: `Instant < Rewrite <
/// Destructive < Security < Code`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpClass {
    /// Metadata-only on PostgreSQL 11+: create table, add nullable column,
    /// add column with constant default, rename. Executed without confirmation.
    Instant,
    /// May rewrite or fully scan the table, take long locks, or fail on
    /// existing data: type change, set NOT NULL, index on existing data.
    Rewrite,
    /// Loses data: drop column / drop table.
    Destructive,
    /// Changes who may do what or how callers authenticate: roles, users,
    /// agents, auth settings (ADR-020). Never delegated: an administrator
    /// who is a person approves it at every autonomy level.
    Security,
    /// Executable plugin installation or removal. Never delegated.
    Code,
}

impl OpClass {
    pub fn as_str(self) -> &'static str {
        match self {
            OpClass::Instant => "instant",
            OpClass::Rewrite => "rewrite",
            OpClass::Destructive => "destructive",
            OpClass::Security => "security",
            OpClass::Code => "code",
        }
    }
}

/// A single schema operation on one physical table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operation {
    CreateTable {
        table: String,
        columns: Vec<FieldDef>,
    },
    AddColumn {
        table: String,
        field: FieldDef,
    },
    RenameColumn {
        table: String,
        from: String,
        to: String,
        /// The column has a unique index whose name is derived from the column
        /// name and must be renamed with it.
        unique: bool,
        /// The column is `indexed`: that index is named after the column too.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        indexed: bool,
    },
    AlterColumnType {
        table: String,
        column: String,
        from: FieldType,
        to: FieldType,
        /// The old column had a default (dropped before the type change,
        /// because it may not be castable).
        had_default: bool,
        /// Default to install after the type change.
        new_default: Option<Value>,
    },
    SetNotNull {
        table: String,
        column: String,
    },
    DropNotNull {
        table: String,
        column: String,
    },
    SetDefault {
        table: String,
        column: String,
        field_type: FieldType,
        /// `None` drops the default.
        default: Option<Value>,
    },
    AddIndex {
        table: String,
        column: String,
        unique: bool,
    },
    DropIndex {
        table: String,
        column: String,
        unique: bool,
    },
    /// A declared index or a field's `indexed` index (ADR-027), named
    /// `index`, with its columns in order and their direction.
    /// `concurrent`: every column existed before the change, so the index can
    /// be built with `CREATE INDEX CONCURRENTLY` before the registry
    /// transaction when the schema service owns it.
    CreateIndex {
        table: String,
        index: String,
        columns: Vec<IndexKey>,
        unique: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        concurrent: bool,
    },
    /// Drop the index named `index` (a declared index or an `indexed` field's).
    RemoveIndex {
        table: String,
        index: String,
    },
    DropColumn {
        table: String,
        column: String,
    },
    DropTable {
        table: String,
    },
    /// Change the `description` / `agent_hint` of the collection (`field`
    /// absent) or of one field; for a collection also its `display_name` and
    /// `show_in_menu`. Registry metadata only: compiles to no SQL.
    SetAnnotations {
        table: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        display_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        show_in_menu: Option<bool>,
        description: Option<String>,
        agent_hint: Option<String>,
    },
    /// Change the settings of a flex collection (registry only, never DDL).
    SetFlexOptions {
        collection: String,
        infer_attributes: bool,
        max_attributes: u32,
    },
    /// Move a flex collection into a typed table (ADR-018). Always followed by
    /// the typed operations that create the table and its indexes; the copy of
    /// the items runs after them, inside the same registry transaction, by the
    /// flex hook. The removal of the flex data happens after the commit.
    PromoteCollection {
        collection: String,
    },
    /// Move a flex field of a hybrid collection into the table (ADR-023): the
    /// column is added as a plain nullable column, the flex hook copies the
    /// values in the registry transaction and then installs what the field
    /// declares (default, `NOT NULL`, unique index); the flex values are
    /// removed after the commit.
    PromoteField {
        table: String,
        field: FieldDef,
    },
    /// A many-to-one foreign key (ADR-019). `validate: false` adds it
    /// `NOT VALID`: used for a column created in the same change, which holds
    /// only NULLs, so nothing needs to be checked and no table scan happens.
    AddForeignKey {
        table: String,
        column: String,
        constraint: String,
        target_table: String,
        on_delete: OnDelete,
        validate: bool,
    },
    DropForeignKey {
        table: String,
        constraint: String,
    },
    /// Change the `ON DELETE` rule: the constraint is dropped and added again
    /// `NOT VALID` in one statement (the data were valid under the old one).
    AlterForeignKey {
        table: String,
        column: String,
        constraint: String,
        target_table: String,
        on_delete: OnDelete,
    },
    /// The junction table of a many-to-many relation.
    CreateJunctionTable {
        table: String,
        source_table: String,
        target_table: String,
        on_delete: OnDelete,
    },
    DropJunctionTable {
        table: String,
    },
    /// Change the inverse name or the annotations of a relation. Registry
    /// metadata only: compiles to no SQL.
    SetRelationMeta {
        table: String,
        relation: String,
        inverse: Option<String>,
        description: Option<String>,
        agent_hint: Option<String>,
    },
}

impl Operation {
    pub fn kind(&self) -> &'static str {
        match self {
            Operation::CreateTable { .. } => "create_table",
            Operation::AddColumn { .. } => "add_column",
            Operation::RenameColumn { .. } => "rename_column",
            Operation::AlterColumnType { .. } => "alter_column_type",
            Operation::SetNotNull { .. } => "set_not_null",
            Operation::DropNotNull { .. } => "drop_not_null",
            Operation::SetDefault { .. } => "set_default",
            Operation::AddIndex { .. } => "add_index",
            Operation::DropIndex { .. } => "drop_index",
            Operation::CreateIndex { .. } => "create_index",
            Operation::RemoveIndex { .. } => "remove_index",
            Operation::DropColumn { .. } => "drop_column",
            Operation::DropTable { .. } => "drop_table",
            Operation::SetAnnotations { .. } => "set_annotations",
            Operation::SetFlexOptions { .. } => "set_flex_options",
            Operation::PromoteCollection { .. } => "promote_collection",
            Operation::PromoteField { .. } => "promote_field",
            Operation::AddForeignKey { .. } => "add_foreign_key",
            Operation::DropForeignKey { .. } => "drop_foreign_key",
            Operation::AlterForeignKey { .. } => "alter_foreign_key",
            Operation::CreateJunctionTable { .. } => "create_junction_table",
            Operation::DropJunctionTable { .. } => "drop_junction_table",
            Operation::SetRelationMeta { .. } => "set_relation_meta",
        }
    }

    /// Human readable one-liner for UIs and logs.
    pub fn description(&self) -> String {
        match self {
            Operation::CreateTable { table, columns } => {
                format!("create table {table} with {} field(s)", columns.len())
            }
            Operation::AddColumn { table, field } => {
                format!("add column {}.{} ({})", table, field.name, field.field_type)
            }
            Operation::RenameColumn {
                table, from, to, ..
            } => {
                format!("rename column {table}.{from} to {to}")
            }
            Operation::AlterColumnType {
                table,
                column,
                from,
                to,
                ..
            } => {
                format!("change type of {table}.{column} from {from} to {to}")
            }
            Operation::SetNotNull { table, column } => format!("set {table}.{column} NOT NULL"),
            Operation::DropNotNull { table, column } => format!("allow NULL in {table}.{column}"),
            Operation::SetDefault {
                table,
                column,
                default,
                ..
            } => match default {
                Some(_) => format!("set default of {table}.{column}"),
                None => format!("drop default of {table}.{column}"),
            },
            Operation::AddIndex {
                table,
                column,
                unique,
            } => format!(
                "add {}index on {table}.{column}",
                if *unique { "unique " } else { "" }
            ),
            Operation::DropIndex {
                table,
                column,
                unique,
            } => format!(
                "drop {}index on {table}.{column}",
                if *unique { "unique " } else { "" }
            ),
            Operation::CreateIndex {
                table,
                index,
                columns,
                unique,
                ..
            } => format!(
                "create {}index {index} on {table} ({})",
                if *unique { "unique " } else { "" },
                columns
                    .iter()
                    .map(|k| format!("{} {}", k.field, if k.desc { "DESC" } else { "ASC" }))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Operation::RemoveIndex { table, index } => format!("drop index {index} of {table}"),
            Operation::DropColumn { table, column } => format!("drop column {table}.{column}"),
            Operation::DropTable { table } => format!("drop table {table}"),
            Operation::SetAnnotations {
                table,
                field: Some(f),
                ..
            } => format!("update annotations of {table}.{f} (metadata only)"),
            Operation::SetAnnotations { table, .. } => {
                format!("update annotations of {table} (metadata only)")
            }
            Operation::SetFlexOptions {
                collection,
                infer_attributes,
                max_attributes,
            } => format!(
                "set flex options of {collection}: infer_attributes={infer_attributes}, \
                 max_attributes={max_attributes}"
            ),
            Operation::PromoteCollection { collection } => format!(
                "promote flex collection {collection} to typed: create table c_{collection}, copy \
                 every item with its id and timestamps in the same transaction, then remove the \
                 flex data after the commit"
            ),
            Operation::PromoteField { table, field } => format!(
                "promote flex field {table}.{name} ({ty}) to a column: add the column, copy every value \
                 from the flex part in the same transaction{constraints}, then remove the flex values after \
                 the commit",
                name = field.name,
                ty = field.field_type,
                constraints = promoted_constraints(field),
            ),
            Operation::AddForeignKey {
                table,
                column,
                target_table,
                on_delete,
                validate,
                ..
            } => format!(
                "add foreign key {table}.{column} -> {target_table}.id on delete {on_delete}{}",
                if *validate {
                    " (checks the existing rows)"
                } else {
                    " (new column, nothing to check)"
                }
            ),
            Operation::DropForeignKey { table, constraint } => {
                format!("drop foreign key {constraint} of {table} (the column and its data stay)")
            }
            Operation::AlterForeignKey {
                table,
                column,
                on_delete,
                ..
            } => format!("set on delete {on_delete} for foreign key {table}.{column}"),
            Operation::CreateJunctionTable {
                table,
                source_table,
                target_table,
                on_delete,
            } => format!(
                "create junction table {table} ({source_table} <-> {target_table}, on delete of a target: {on_delete})"
            ),
            Operation::DropJunctionTable { table } => {
                format!("drop junction table {table} with every link it holds")
            }
            Operation::SetRelationMeta {
                table, relation, ..
            } => format!("update relation {table}.{relation} (metadata only)"),
        }
    }
}

/// What a promoted field installs after its values are copied, for the plan's
/// description.
fn promoted_constraints(f: &FieldDef) -> String {
    let mut parts = Vec::new();
    if f.default.is_some() {
        parts.push("set its default");
    }
    if !f.nullable {
        parts.push("set NOT NULL");
    }
    if f.unique {
        parts.push("add its unique index");
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(", {}", parts.join(", "))
    }
}

/// The operations that give a promoted field, copied into a plain nullable
/// column, what it declares (run by the flex hook after the copy).
pub fn promotion_constraints(table: &str, f: &FieldDef) -> Vec<Operation> {
    let mut ops = Vec::new();
    if f.default.is_some() {
        ops.push(Operation::SetDefault {
            table: table.to_string(),
            column: f.name.clone(),
            field_type: f.field_type,
            default: f.default.clone(),
        });
    }
    if !f.nullable {
        ops.push(Operation::SetNotNull {
            table: table.to_string(),
            column: f.name.clone(),
        });
    }
    if f.unique {
        ops.push(Operation::AddIndex {
            table: table.to_string(),
            column: f.name.clone(),
            unique: true,
        });
    }
    ops
}

/// An operation together with its classification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedOp {
    #[serde(flatten)]
    pub operation: Operation,
    pub class: OpClass,
    /// The operation changes a flex collection: it only edits the registry and
    /// the flex attributes, there is no SQL for it in the main database.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flex: bool,
}

/// An ordered list of operations produced by one diff.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub operations: Vec<PlannedOp>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.operations.is_empty()
    }

    /// The most dangerous class in the plan (`Instant` for an empty plan).
    pub fn class(&self) -> OpClass {
        self.operations
            .iter()
            .map(|o| o.class)
            .max()
            .unwrap_or(OpClass::Instant)
    }

    /// Instant plans run without confirmation; anything else needs `confirm`.
    pub fn requires_confirmation(&self) -> bool {
        self.class() > OpClass::Instant
    }

    /// Compile to SQL, one [`CompiledOp`] per operation, every statement
    /// meant for one transaction.
    pub fn compile(&self) -> Result<Vec<CompiledOp>> {
        self.compile_with(false)
    }

    /// [`compile`](Self::compile); with `concurrently`, the indexes that can
    /// be built `CONCURRENTLY` are (outside any transaction, before it, see
    /// [`CompiledOp::concurrently`]).
    pub fn compile_with(&self, concurrently: bool) -> Result<Vec<CompiledOp>> {
        self.operations
            .iter()
            .map(|p| {
                let mut built_concurrently = None;
                let (description, sql) =
                    if p.flex && !matches!(p.operation, Operation::PromoteCollection { .. }) {
                        (
                            format!("flex, no DDL: {}", p.operation.description()),
                            Vec::new(),
                        )
                    } else if let (true, Some((name, sql))) =
                        (concurrently, ddl::create_index_concurrently(&p.operation))
                    {
                        built_concurrently = Some(name);
                        (
                            format!(
                                "{} (built concurrently: reads and writes go on meanwhile)",
                                p.operation.description()
                            ),
                            vec![sql],
                        )
                    } else {
                        (p.operation.description(), ddl::compile(&p.operation)?)
                    };
                Ok(CompiledOp {
                    kind: p.operation.kind().to_string(),
                    class: p.class,
                    description,
                    sql,
                    concurrently: built_concurrently.is_some(),
                    index: built_concurrently,
                })
            })
            .collect()
    }

    pub fn push(&mut self, operation: Operation, class: OpClass) {
        self.operations.push(PlannedOp {
            operation,
            class,
            flex: false,
        });
    }

    /// Mark every operation as flex (registry only, no DDL).
    fn into_flex(mut self) -> Plan {
        for op in &mut self.operations {
            op.flex = true;
        }
        self
    }
}

/// An operation rendered to SQL: the unit that is journaled and shown in
/// dry-run responses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledOp {
    pub kind: String,
    pub class: OpClass,
    pub description: String,
    pub sql: Vec<String>,
    /// The index is built with `CREATE INDEX CONCURRENTLY` before the
    /// registry transaction, not inside it (ADR-027).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub concurrently: bool,
    /// The name of the index built concurrently (to clean it up if the
    /// registry transaction fails).
    #[serde(skip)]
    pub index: Option<String>,
}

/// Diff `old` against `new` (either may be absent: creation / removal).
///
/// Fields are matched by their stable `id`; a field without an id (nil) is
/// matched by name. A matched field whose name differs is a rename, not a
/// drop + add — that is what keeps the data.
pub fn diff(old: Option<&CollectionDef>, new: Option<&CollectionDef>) -> Result<Plan> {
    if let (Some(o), Some(n)) = (old, new)
        && o.mode != n.mode
    {
        return promotion_plan(o, n);
    }
    if new.or(old).is_some_and(CollectionDef::is_hybrid) {
        return diff_hybrid(old, new);
    }
    let flex = new.or(old).is_some_and(CollectionDef::is_flex);
    let mut plan = diff_typed(old, new)?;
    if flex {
        plan = plan.into_flex();
        if let (Some(o), Some(n)) = (old, new)
            && o.flex != n.flex
        {
            plan.operations.push(PlannedOp {
                operation: Operation::SetFlexOptions {
                    collection: n.name.clone(),
                    infer_attributes: n.flex.infer_attributes,
                    max_attributes: n.flex.max_attributes,
                },
                class: OpClass::Instant,
                flex: true,
            });
        }
    }
    Ok(plan)
}

/// A hybrid collection: the table part is planned like a typed collection,
/// changes of flex fields are flex operations (no DDL), and a flex field that
/// becomes typed is a [`Operation::PromoteField`] (ADR-023).
fn diff_hybrid(old: Option<&CollectionDef>, new: Option<&CollectionDef>) -> Result<Plan> {
    use crate::field::FieldStorage;
    let same = |a: &FieldDef, b: &FieldDef| {
        if b.id.is_nil() {
            a.name == b.name
        } else {
            a.id == b.id
        }
    };
    // Flex fields of `old` that are typed in `new`.
    let promoted: Vec<&FieldDef> = match (old, new) {
        (Some(o), Some(n)) => n
            .fields
            .iter()
            .filter(|nf| {
                nf.storage == FieldStorage::Typed
                    && o.fields
                        .iter()
                        .any(|of| of.storage == FieldStorage::Flex && same(of, nf))
            })
            .collect(),
        _ => Vec::new(),
    };
    let typed_view = |c: &CollectionDef, skip: &[&FieldDef]| {
        let mut t = c.typed_part();
        t.fields.retain(|f| !skip.iter().any(|p| p.id == f.id));
        t
    };
    let old_t = old.map(|o| typed_view(o, &[]));
    let new_t = new.map(|n| typed_view(n, &promoted));
    let mut plan = diff_typed(old_t.as_ref(), new_t.as_ref())?;
    for f in &promoted {
        plan.operations.push(PlannedOp {
            operation: Operation::PromoteField {
                table: f_table(new),
                field: (*f).clone(),
            },
            class: OpClass::Rewrite,
            flex: false,
        });
    }
    match (old, new) {
        (Some(o), Some(n)) => {
            let flex_view = |c: &CollectionDef| {
                let mut v = c.clone();
                v.fields.retain(|f| {
                    f.storage == FieldStorage::Flex && !promoted.iter().any(|p| p.id == f.id)
                });
                v.relations.clear();
                v
            };
            let mut flex = Plan::default();
            diff_fields(&mut flex, &flex_view(o), &flex_view(n))?;
            plan.operations.extend(flex.into_flex().operations);
            if o.flex != n.flex {
                plan.operations.push(PlannedOp {
                    operation: Operation::SetFlexOptions {
                        collection: n.name.clone(),
                        infer_attributes: n.flex.infer_attributes,
                        max_attributes: n.flex.max_attributes,
                    },
                    class: OpClass::Instant,
                    flex: true,
                });
            }
        }
        (None, Some(n)) => {
            // The flex part is created with its attributes by the flex hook.
            plan.operations.push(PlannedOp {
                operation: Operation::SetFlexOptions {
                    collection: n.name.clone(),
                    infer_attributes: n.flex.infer_attributes,
                    max_attributes: n.flex.max_attributes,
                },
                class: OpClass::Instant,
                flex: true,
            });
        }
        _ => {}
    }
    Ok(plan)
}

fn f_table(c: Option<&CollectionDef>) -> String {
    c.map(CollectionDef::table_name).unwrap_or_default()
}

/// Flex to typed: the table is created like a new collection's, and the items
/// are copied by the flex hook. Everything else (the other direction, or a
/// promotion combined with other changes) is refused.
fn promotion_plan(old: &CollectionDef, new: &CollectionDef) -> Result<Plan> {
    if old.mode != CollectionMode::Flex || new.mode != CollectionMode::Typed {
        return Err(Error::validation(format!(
            "cannot change the mode of '{}' from {} to {}: only a flex collection can be promoted to typed",
            old.name, old.mode, new.mode
        )));
    }
    if old.name != new.name || old.fields != new.fields || old.workflow != new.workflow {
        return Err(Error::validation(
            "promoting a collection to typed cannot be combined with other changes",
        ));
    }
    let mut plan = Plan::default();
    plan.operations.push(PlannedOp {
        operation: Operation::PromoteCollection {
            collection: new.name.clone(),
        },
        class: OpClass::Rewrite,
        flex: true,
    });
    plan.operations
        .extend(diff_typed(None, Some(new))?.operations);
    Ok(plan)
}

fn diff_typed(old: Option<&CollectionDef>, new: Option<&CollectionDef>) -> Result<Plan> {
    let mut plan = Plan::default();
    match (old, new) {
        (None, None) => {}
        (None, Some(new)) => {
            let table = new.table_name();
            plan.push(
                Operation::CreateTable {
                    table: table.clone(),
                    columns: new.fields.clone(),
                },
                OpClass::Instant,
            );
            // The table is brand new and empty: building the indexes is instant.
            for f in new.fields.iter().filter(|f| f.unique) {
                plan.push(
                    Operation::AddIndex {
                        table: table.clone(),
                        column: f.name.clone(),
                        unique: true,
                    },
                    OpClass::Instant,
                );
            }
            if new.has_workflow() {
                plan.push(status_index(&table), OpClass::Instant);
            }
            for f in new.fields.iter().filter(|f| f.indexed) {
                plan.push(field_index(&table, &f.name, false), OpClass::Instant);
            }
            for i in &new.indexes {
                plan.push(declared_index(&table, i, false), OpClass::Instant);
            }
            // The table is empty: the foreign keys check nothing.
            for r in &new.relations {
                add_relation(&mut plan, new, r, true, true);
            }
        }
        (Some(old), None) => {
            for r in old.relations.iter().filter(|r| r.is_many_to_many()) {
                plan.push(
                    Operation::DropJunctionTable {
                        table: r.junction_table(&old.name).expect("many_to_many"),
                    },
                    OpClass::Destructive,
                );
            }
            plan.push(
                Operation::DropTable {
                    table: old.table_name(),
                },
                OpClass::Destructive,
            );
        }
        (Some(old), Some(new)) => {
            if old.name != new.name {
                return Err(Error::validation(
                    "renaming a collection is not supported yet",
                ));
            }
            let added = drop_relations(&mut plan, old, new)?;
            let added_indexes = drop_indexes(&mut plan, old, new);
            diff_fields(&mut plan, old, new)?;
            for i in added_indexes {
                // Built concurrently when every column is already there.
                let existing = i.fields.iter().all(|k| {
                    crate::ident::is_system_column(&k.field) || old.field(&k.field).is_some()
                });
                plan.push(
                    declared_index(&new.table_name(), i, existing),
                    OpClass::Rewrite,
                );
            }
            for r in added {
                // A foreign key column added by this change holds only NULLs.
                let fresh = r.fk_field().is_some_and(|fk| old.field(&fk).is_none());
                add_relation(&mut plan, new, r, fresh, false);
            }
            if !old.has_workflow() && new.has_workflow() {
                enable_workflow(&mut plan, &new.table_name());
            }
            if old.description != new.description
                || old.agent_hint != new.agent_hint
                || old.custom_display_name != new.custom_display_name
                || old.show_in_menu != new.show_in_menu
            {
                plan.push(
                    Operation::SetAnnotations {
                        table: new.table_name(),
                        field: None,
                        display_name: Some(new.display_name()),
                        show_in_menu: Some(new.show_in_menu),
                        description: new.description.clone(),
                        agent_hint: new.agent_hint.clone(),
                    },
                    OpClass::Instant,
                );
            }
        }
    }
    Ok(plan)
}

/// Plan a new relation of `c`. `fresh`: its foreign key column is new (or the
/// whole table is), so adding the constraint and its index checks nothing;
/// otherwise both scan existing rows and the constraint fails on an id that
/// has no target item (`rewrite`). `new_table`: the table is created by the
/// same plan.
fn add_relation(plan: &mut Plan, c: &CollectionDef, r: &RelationDef, fresh: bool, new_table: bool) {
    let table = c.table_name();
    let target_table = crate::ident::table_name(&r.target);
    let class = if fresh {
        OpClass::Instant
    } else {
        OpClass::Rewrite
    };
    match r.fk_field() {
        Some(fk) => {
            plan.push(
                Operation::AddForeignKey {
                    table: table.clone(),
                    column: fk.clone(),
                    constraint: relation::fk_constraint(&table, &fk),
                    target_table,
                    on_delete: r.delete_rule(),
                    // NOT VALID only where there is something to skip.
                    validate: !fresh || new_table,
                },
                class,
            );
            // A unique field already has an index that serves the key.
            if !c.field(&fk).is_some_and(|f| f.unique) {
                plan.push(
                    Operation::AddIndex {
                        table,
                        column: fk,
                        unique: false,
                    },
                    class,
                );
            }
        }
        None => plan.push(
            Operation::CreateJunctionTable {
                table: r.junction_table(&c.name).expect("many_to_many"),
                source_table: table,
                target_table,
                on_delete: r.delete_rule(),
            },
            OpClass::Instant,
        ),
    }
}

/// Diff the relations of two versions of a collection. Removals and changes
/// are planned at once (before the field changes, so a foreign key is gone
/// before anything touches its column); the added relations are returned,
/// to be planned after the fields (their foreign key column must exist).
fn drop_relations<'a>(
    plan: &mut Plan,
    old: &CollectionDef,
    new: &'a CollectionDef,
) -> Result<Vec<&'a RelationDef>> {
    let table = new.table_name();
    for o in &old.relations {
        if new.relations.iter().any(|x| same_relation(x, o)) {
            continue;
        }
        match o.fk_field() {
            Some(fk) => {
                plan.push(
                    Operation::DropForeignKey {
                        table: table.clone(),
                        constraint: relation::fk_constraint(&table, &fk),
                    },
                    OpClass::Instant,
                );
                if !old.field(&fk).is_some_and(|f| f.unique) {
                    plan.push(
                        Operation::DropIndex {
                            table: table.clone(),
                            column: fk,
                            unique: false,
                        },
                        OpClass::Instant,
                    );
                }
            }
            None => plan.push(
                Operation::DropJunctionTable {
                    table: o.junction_table(&old.name).expect("many_to_many"),
                },
                OpClass::Destructive,
            ),
        }
    }
    let mut added = Vec::new();
    for n in &new.relations {
        let Some(o) = old.relations.iter().find(|x| same_relation(x, n)) else {
            added.push(n);
            continue;
        };
        if o.name != n.name || o.kind != n.kind || o.target != n.target {
            return Err(Error::validation(format!(
                "the name, kind and target of relation '{}' cannot change: drop the relation and add it again",
                o.name
            )));
        }
        if o.junction_table(&old.name) != n.junction_table(&new.name) {
            return Err(Error::validation(format!(
                "the junction table of relation '{}' cannot change",
                o.name
            )));
        }
        if o.delete_rule() != n.delete_rule() {
            let target_table = crate::ident::table_name(&n.target);
            let (t, column) = match n.fk_field() {
                Some(fk) => (table.clone(), fk),
                None => (
                    n.junction_table(&new.name).expect("many_to_many"),
                    relation::JUNCTION_TARGET.to_string(),
                ),
            };
            plan.push(
                Operation::AlterForeignKey {
                    constraint: relation::fk_constraint(&t, &column),
                    table: t,
                    column,
                    target_table,
                    on_delete: n.delete_rule(),
                },
                OpClass::Instant,
            );
        }
        if o.inverse != n.inverse || o.description != n.description || o.agent_hint != n.agent_hint
        {
            plan.push(
                Operation::SetRelationMeta {
                    table: table.clone(),
                    relation: n.name.clone(),
                    inverse: n.inverse.clone(),
                    description: n.description.clone(),
                    agent_hint: n.agent_hint.clone(),
                },
                OpClass::Instant,
            );
        }
    }
    Ok(added)
}

/// Relations are matched by their stable id, or by name when one has none.
fn same_relation(a: &RelationDef, b: &RelationDef) -> bool {
    if a.id.is_nil() || b.id.is_nil() {
        a.name == b.name
    } else {
        a.id == b.id
    }
}

/// The index of a field declared `indexed: true`.
fn field_index(table: &str, field: &str, concurrent: bool) -> Operation {
    Operation::CreateIndex {
        table: table.to_string(),
        index: index::field_index_name(table, field),
        columns: index::field_index_columns(field),
        unique: false,
        concurrent,
    }
}

fn declared_index(table: &str, i: &crate::index::IndexDef, concurrent: bool) -> Operation {
    Operation::CreateIndex {
        table: table.to_string(),
        index: i.physical_name(table),
        columns: i.columns(),
        unique: i.unique,
        concurrent,
    }
}

/// Diff the declared indexes: removed and changed ones are dropped at once
/// (before the field changes), the new and changed ones are returned to be
/// created after them. Indexes are matched by id (by name when one has
/// none); a field renamed by the same change is followed.
fn drop_indexes<'a>(
    plan: &mut Plan,
    old: &CollectionDef,
    new: &'a CollectionDef,
) -> Vec<&'a crate::index::IndexDef> {
    let table = new.table_name();
    // old field name -> new field name, for fields renamed by this change
    let renamed = |name: &str| -> String {
        old.field(name)
            .and_then(|of| {
                new.fields
                    .iter()
                    .find(|nf| nf.id == of.id && !of.id.is_nil())
            })
            .map_or_else(|| name.to_string(), |nf| nf.name.clone())
    };
    let same = |a: &crate::index::IndexDef, b: &crate::index::IndexDef| {
        if a.id.is_nil() || b.id.is_nil() {
            a.name == b.name
        } else {
            a.id == b.id
        }
    };
    let mut added = Vec::new();
    for o in &old.indexes {
        let unchanged = new.indexes.iter().find(|n| same(o, n)).is_some_and(|n| {
            let mut moved = o.clone();
            for k in &mut moved.fields {
                k.field = renamed(&k.field);
            }
            moved.shape() == n.shape()
        });
        if !unchanged {
            plan.push(
                Operation::RemoveIndex {
                    table: table.clone(),
                    index: o.physical_name(&table),
                },
                OpClass::Instant,
            );
        }
    }
    for n in &new.indexes {
        let kept = old.indexes.iter().find(|o| same(o, n)).is_some_and(|o| {
            let mut moved = o.clone();
            for k in &mut moved.fields {
                k.field = renamed(&k.field);
            }
            moved.shape() == n.shape()
        });
        if !kept {
            added.push(n);
        }
    }
    added
}

/// The index that serves "only published items" reads.
fn status_index(table: &str) -> Operation {
    Operation::AddIndex {
        table: table.to_string(),
        column: workflow::STATUS.to_string(),
        unique: false,
    }
}

/// Turning the workflow on for an existing collection: the items that are
/// already there stay visible, so the `status` column is added with the
/// default `published` and only afterwards switched to the default `draft`
/// that new items get. Every step is metadata-only (a constant default is not
/// a table rewrite on PostgreSQL 11+); the index on an existing table is a
/// `rewrite` step because it scans the rows.
fn enable_workflow(plan: &mut Plan, table: &str) {
    for op in &mut plan.operations {
        if let Operation::AddColumn { field, .. } = &mut op.operation
            && field.name == workflow::STATUS
        {
            field.default = Some(Value::String(workflow::PUBLISHED.into()));
        }
    }
    plan.push(
        Operation::SetDefault {
            table: table.to_string(),
            column: workflow::STATUS.to_string(),
            field_type: FieldType::String,
            default: Some(Value::String(workflow::DRAFT.into())),
        },
        OpClass::Instant,
    );
    plan.push(status_index(table), OpClass::Rewrite);
}

fn diff_fields(plan: &mut Plan, old: &CollectionDef, new: &CollectionDef) -> Result<()> {
    let table = new.table_name();

    // Match new fields to old ones.
    let mut matched: Vec<(&FieldDef, &FieldDef)> = Vec::new(); // (old, new)
    let mut added: Vec<&FieldDef> = Vec::new();
    for nf in &new.fields {
        let found = old.fields.iter().find(|of| {
            if nf.id.is_nil() {
                of.name == nf.name
            } else {
                of.id == nf.id
            }
        });
        match found {
            Some(of) => matched.push((of, nf)),
            None => added.push(nf),
        }
    }
    let matched_old: HashSet<&str> = matched.iter().map(|(o, _)| o.name.as_str()).collect();

    // 1. Drops first, so a dropped name can be re-used in the same change.
    for of in old
        .fields
        .iter()
        .filter(|o| !matched_old.contains(o.name.as_str()))
    {
        plan.push(
            Operation::DropColumn {
                table: table.clone(),
                column: of.name.clone(),
            },
            OpClass::Destructive,
        );
    }

    // 2. Renames. Sequential renames cannot express swaps or chains, so a
    //    rename onto the (old) name of another kept field is rejected.
    for (of, nf) in &matched {
        if of.name != nf.name {
            if matched_old.contains(nf.name.as_str()) {
                return Err(Error::conflict(format!(
                    "cannot rename '{}' to '{}': another field currently has that name",
                    of.name, nf.name
                )));
            }
            plan.push(
                Operation::RenameColumn {
                    table: table.clone(),
                    from: of.name.clone(),
                    to: nf.name.clone(),
                    unique: of.unique,
                    indexed: of.indexed,
                },
                OpClass::Instant,
            );
        }
    }

    // 3. In-place changes, using the (possibly renamed) new column name.
    for (of, nf) in &matched {
        let col = nf.name.clone();
        let type_changed = of.field_type != nf.field_type;
        if type_changed {
            // Fail early if no sane conversion exists.
            ddl::using_expr(of.field_type, nf.field_type, &col)?;
            plan.push(
                Operation::AlterColumnType {
                    table: table.clone(),
                    column: col.clone(),
                    from: of.field_type,
                    to: nf.field_type,
                    had_default: of.default.is_some(),
                    new_default: nf.default.clone(),
                },
                OpClass::Rewrite,
            );
        }
        if of.nullable && !nf.nullable {
            plan.push(
                Operation::SetNotNull {
                    table: table.clone(),
                    column: col.clone(),
                },
                OpClass::Rewrite, // full scan to verify, fails if NULLs exist
            );
        } else if !of.nullable && nf.nullable {
            plan.push(
                Operation::DropNotNull {
                    table: table.clone(),
                    column: col.clone(),
                },
                OpClass::Instant,
            );
        }
        // A type change already re-installs the default.
        if !type_changed && of.default != nf.default {
            plan.push(
                Operation::SetDefault {
                    table: table.clone(),
                    column: col.clone(),
                    field_type: nf.field_type,
                    default: nf.default.clone(),
                },
                OpClass::Instant,
            );
        }
        if !of.unique && nf.unique {
            plan.push(
                Operation::AddIndex {
                    table: table.clone(),
                    column: col.clone(),
                    unique: true,
                },
                OpClass::Rewrite, // scans existing rows, fails on duplicates
            );
        } else if of.unique && !nf.unique {
            plan.push(
                Operation::DropIndex {
                    table: table.clone(),
                    column: col.clone(),
                    unique: true,
                },
                OpClass::Instant,
            );
        }
        if !of.indexed && nf.indexed {
            // Concurrently only when the column keeps its name and type.
            let concurrent = of.name == nf.name && !type_changed;
            plan.push(field_index(&table, &col, concurrent), OpClass::Rewrite);
        } else if of.indexed && !nf.indexed {
            plan.push(
                Operation::RemoveIndex {
                    table: table.clone(),
                    index: index::field_index_name(&table, &col),
                },
                OpClass::Instant,
            );
        }
        if of.description != nf.description || of.agent_hint != nf.agent_hint {
            plan.push(
                Operation::SetAnnotations {
                    table: table.clone(),
                    field: Some(col.clone()),
                    display_name: None,
                    show_in_menu: None,
                    description: nf.description.clone(),
                    agent_hint: nf.agent_hint.clone(),
                },
                OpClass::Instant,
            );
        }
    }

    // 4. New columns.
    for f in added {
        // A NOT NULL column without default cannot be added to a populated
        // table; whether it is populated is unknown here, so be conservative.
        let class = if !f.nullable && f.default.is_none() {
            OpClass::Rewrite
        } else {
            OpClass::Instant
        };
        plan.push(
            Operation::AddColumn {
                table: table.clone(),
                field: f.clone(),
            },
            class,
        );
        if f.unique {
            // All-NULL new column: the index cannot see duplicates. With a
            // constant default every existing row would collide.
            let class = if f.default.is_none() {
                OpClass::Instant
            } else {
                OpClass::Rewrite
            };
            plan.push(
                Operation::AddIndex {
                    table: table.clone(),
                    column: f.name.clone(),
                    unique: true,
                },
                class,
            );
        }
        if f.indexed {
            // The column is new: built in the transaction (it still scans
            // every row of a populated table).
            plan.push(field_index(&table, &f.name, false), OpClass::Rewrite);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FlexSettings;
    use uuid::Uuid;

    fn coll(fields: Vec<FieldDef>) -> CollectionDef {
        let mut c = CollectionDef::new("post", fields);
        c.assign_ids();
        c
    }

    fn classes(p: &Plan) -> Vec<(&'static str, OpClass)> {
        p.operations
            .iter()
            .map(|o| (o.operation.kind(), o.class))
            .collect()
    }

    #[test]
    fn create_collection_is_instant() {
        let new = coll(vec![
            FieldDef::new("title", FieldType::String).not_null(),
            FieldDef::new("slug", FieldType::String).unique(),
        ]);
        let plan = diff(None, Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("create_table", OpClass::Instant),
                ("add_index", OpClass::Instant)
            ]
        );
        assert_eq!(plan.class(), OpClass::Instant);
        assert!(!plan.requires_confirmation());
    }

    #[test]
    fn a_new_workflow_collection_is_instant_and_gets_a_status_index() {
        let new = coll(vec![FieldDef::new("title", FieldType::String)]).with_workflow();
        let plan = diff(None, Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("create_table", OpClass::Instant),
                ("add_index", OpClass::Instant)
            ]
        );
        assert!(!plan.requires_confirmation());
    }

    #[test]
    fn enabling_the_workflow_keeps_existing_items_published_and_indexes_by_rewrite() {
        let old = coll(vec![FieldDef::new("title", FieldType::String)]);
        let new = old.clone().with_workflow();
        let plan = diff(Some(&old), Some(&new)).unwrap();
        // four metadata-only columns, the default switch, and a scan for the index
        assert_eq!(
            classes(&plan),
            vec![
                ("add_column", OpClass::Instant),
                ("add_column", OpClass::Instant),
                ("add_column", OpClass::Instant),
                ("add_column", OpClass::Instant),
                ("set_default", OpClass::Instant),
                ("add_index", OpClass::Rewrite),
            ]
        );
        assert!(plan.requires_confirmation(), "the index scan is a rewrite");
        // the status column is added with the default `published` (so old
        // rows are published) and then switched to `draft` for new rows
        let added = plan.operations.iter().find_map(|o| match &o.operation {
            Operation::AddColumn { field, .. } if field.name == workflow::STATUS => {
                Some(field.default.clone())
            }
            _ => None,
        });
        assert_eq!(added, Some(Some(Value::String("published".into()))));
        let switched = plan.operations.iter().find_map(|o| match &o.operation {
            Operation::SetDefault { default, .. } => Some(default.clone()),
            _ => None,
        });
        assert_eq!(switched, Some(Some(Value::String("draft".into()))));
    }

    #[test]
    fn disabling_the_workflow_drops_its_columns_destructively() {
        let old = coll(vec![FieldDef::new("title", FieldType::String)]).with_workflow();
        let mut new = old.clone();
        new.workflow = crate::model::WorkflowMode::None;
        new.fields.retain(|f| !workflow::is_managed(&f.name));
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert!(
            plan.operations
                .iter()
                .all(|o| o.operation.kind() == "drop_column")
        );
        assert_eq!(plan.class(), OpClass::Destructive);
        assert!(plan.requires_confirmation());
    }

    #[test]
    fn drop_table_is_destructive() {
        let old = coll(vec![]);
        let plan = diff(Some(&old), None).unwrap();
        assert_eq!(classes(&plan), vec![("drop_table", OpClass::Destructive)]);
        assert!(plan.requires_confirmation());
    }

    #[test]
    fn add_nullable_column_and_default_column_are_instant() {
        let old = coll(vec![FieldDef::new("title", FieldType::String)]);
        let mut new = old.clone();
        new.fields.push(FieldDef::new("note", FieldType::Text));
        new.fields.push(
            FieldDef::new("views", FieldType::Integer)
                .not_null()
                .with_default(Value::Int(0)),
        );
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(plan.class(), OpClass::Instant);
        assert_eq!(plan.operations.len(), 2);
    }

    #[test]
    fn add_not_null_without_default_is_rewrite() {
        let old = coll(vec![]);
        let mut new = old.clone();
        new.fields
            .push(FieldDef::new("title", FieldType::String).not_null());
        assert_eq!(
            diff(Some(&old), Some(&new)).unwrap().class(),
            OpClass::Rewrite
        );
    }

    #[test]
    fn add_unique_column_is_instant_but_unique_on_existing_is_rewrite() {
        let old = coll(vec![FieldDef::new("slug", FieldType::String)]);
        let mut new = old.clone();
        new.fields
            .push(FieldDef::new("code", FieldType::String).unique());
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(plan.class(), OpClass::Instant);

        let mut new2 = old.clone();
        new2.fields[0].unique = true;
        let plan = diff(Some(&old), Some(&new2)).unwrap();
        assert_eq!(classes(&plan), vec![("add_index", OpClass::Rewrite)]);
    }

    #[test]
    fn rename_by_id_is_instant_and_keeps_data() {
        let old = coll(vec![FieldDef::new("title", FieldType::String).unique()]);
        let mut new = old.clone();
        new.fields[0].name = "headline".into();
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(classes(&plan), vec![("rename_column", OpClass::Instant)]);
        assert!(matches!(
            &plan.operations[0].operation,
            Operation::RenameColumn { from, to, unique: true, .. } if from == "title" && to == "headline"
        ));
    }

    #[test]
    fn different_id_with_new_name_is_drop_plus_add() {
        let old = coll(vec![FieldDef::new("title", FieldType::String)]);
        let mut new = old.clone();
        new.fields[0].id = Uuid::new_v4();
        new.fields[0].name = "headline".into();
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("drop_column", OpClass::Destructive),
                ("add_column", OpClass::Instant)
            ]
        );
    }

    #[test]
    fn nil_id_matches_by_name() {
        let old = coll(vec![FieldDef::new("title", FieldType::String)]);
        let new = CollectionDef::new("post", vec![FieldDef::new("title", FieldType::String)]);
        assert!(diff(Some(&old), Some(&new)).unwrap().is_empty());
    }

    #[test]
    fn type_change_is_rewrite_and_not_null_is_rewrite() {
        let old = coll(vec![FieldDef::new("n", FieldType::Integer)]);
        let mut new = old.clone();
        new.fields[0].field_type = FieldType::Bigint;
        new.fields[0].nullable = false;
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("alter_column_type", OpClass::Rewrite),
                ("set_not_null", OpClass::Rewrite)
            ]
        );
        assert_eq!(plan.class(), OpClass::Rewrite);
    }

    #[test]
    fn unsupported_conversion_is_rejected() {
        let old = coll(vec![FieldDef::new("u", FieldType::Uuid)]);
        let mut new = old.clone();
        new.fields[0].field_type = FieldType::Timestamp;
        assert!(diff(Some(&old), Some(&new)).is_err());
    }

    #[test]
    fn drop_column_is_destructive_and_ordered_first() {
        let old = coll(vec![
            FieldDef::new("a", FieldType::String),
            FieldDef::new("b", FieldType::String),
        ]);
        let mut new = old.clone();
        new.fields.remove(0);
        new.fields.push(FieldDef::new("c", FieldType::String));
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(plan.operations[0].operation.kind(), "drop_column");
        assert_eq!(plan.class(), OpClass::Destructive);
    }

    #[test]
    fn nullability_default_and_unique_toggles() {
        let old = coll(vec![
            FieldDef::new("a", FieldType::String)
                .not_null()
                .unique()
                .with_default(Value::String("x".into())),
        ]);
        let mut new = old.clone();
        new.fields[0].nullable = true;
        new.fields[0].unique = false;
        new.fields[0].default = None;
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("drop_not_null", OpClass::Instant),
                ("set_default", OpClass::Instant),
                ("drop_index", OpClass::Instant)
            ]
        );
    }

    #[test]
    fn rename_collisions_are_rejected() {
        let old = coll(vec![
            FieldDef::new("a", FieldType::String),
            FieldDef::new("b", FieldType::String),
        ]);
        let mut new = old.clone();
        new.fields[0].name = "b".into();
        new.fields[1].name = "a".into(); // swap
        assert!(diff(Some(&old), Some(&new)).is_err());
    }

    #[test]
    fn identical_definitions_produce_empty_plan() {
        let c = coll(vec![FieldDef::new("a", FieldType::String)]);
        assert!(diff(Some(&c), Some(&c)).unwrap().is_empty());
        assert_eq!(Plan::default().class(), OpClass::Instant);
    }

    fn flex_coll(fields: Vec<FieldDef>) -> CollectionDef {
        let mut c = CollectionDef::new_flex("post", fields, FlexSettings::default());
        c.assign_ids();
        c
    }

    #[test]
    fn flex_collections_plan_registry_only_operations() {
        let new = flex_coll(vec![FieldDef::new("title", FieldType::String).not_null()]);
        let plan = diff(None, Some(&new)).unwrap();
        assert!(!plan.is_empty());
        assert!(plan.operations.iter().all(|o| o.flex));
        // compiled: described as flex, no SQL anywhere
        let compiled = plan.compile().unwrap();
        for op in &compiled {
            assert!(op.sql.is_empty(), "{op:?}");
            assert!(op.description.starts_with("flex, no DDL"), "{op:?}");
        }
        // typed plans are untouched
        let typed = diff(
            None,
            Some(&coll(vec![FieldDef::new("t", FieldType::String)])),
        )
        .unwrap();
        assert!(typed.operations.iter().all(|o| !o.flex));
        assert!(typed.compile().unwrap().iter().all(|o| !o.sql.is_empty()));
    }

    #[test]
    fn flex_field_changes_keep_their_classes() {
        let old = flex_coll(vec![FieldDef::new("n", FieldType::Integer)]);
        let mut new = old.clone();
        new.fields[0].field_type = FieldType::Bigint;
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(
            plan.class(),
            OpClass::Rewrite,
            "a conversion needs confirmation"
        );
        let mut new = old.clone();
        new.fields.clear();
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(plan.class(), OpClass::Destructive);
        assert!(plan.operations.iter().all(|o| o.flex));
    }

    #[test]
    fn flex_settings_are_a_registry_only_operation() {
        let old = flex_coll(vec![]);
        let mut new = old.clone();
        new.flex.infer_attributes = true;
        new.flex.max_attributes = 10;
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(classes(&plan), vec![("set_flex_options", OpClass::Instant)]);
        assert!(plan.operations[0].flex);
        assert!(plan.compile().unwrap()[0].sql.is_empty());
        assert!(diff(Some(&old), Some(&old)).unwrap().is_empty());
    }

    fn hybrid(fields: Vec<FieldDef>) -> CollectionDef {
        let mut c = coll(fields);
        c.mode = crate::model::CollectionMode::Hybrid;
        c
    }

    #[test]
    fn a_hybrid_collection_creates_a_table_of_its_typed_fields() {
        let c = hybrid(vec![
            FieldDef::new("a", FieldType::String),
            FieldDef::new("b", FieldType::Integer).flex(),
        ]);
        let plan = diff(None, Some(&c)).unwrap();
        let compiled = plan.compile().unwrap();
        let sql = compiled
            .iter()
            .flat_map(|o| o.sql.iter())
            .cloned()
            .collect::<Vec<_>>()
            .join(";");
        assert!(sql.contains("\"a\""), "{sql}");
        assert!(!sql.contains("\"b\""), "a flex field is no column: {sql}");
        assert!(plan.operations.iter().any(|o| o.flex));
    }

    #[test]
    fn flex_fields_of_a_hybrid_collection_need_no_ddl() {
        let old = hybrid(vec![FieldDef::new("a", FieldType::String)]);
        let mut new = old.clone();
        new.fields
            .push(FieldDef::new("b", FieldType::Integer).flex());
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert!(!plan.is_empty());
        assert!(plan.operations.iter().all(|o| o.flex), "{plan:?}");
        assert!(plan.compile().unwrap().iter().all(|o| o.sql.is_empty()));
        // a typed field is a column
        let mut typed = old.clone();
        typed.fields.push(FieldDef::new("c", FieldType::Integer));
        let plan = diff(Some(&old), Some(&typed)).unwrap();
        assert_eq!(classes(&plan), vec![("add_column", OpClass::Instant)]);
    }

    #[test]
    fn promoting_a_flex_field_is_a_rewrite_that_adds_a_plain_column() {
        let old = hybrid(vec![
            FieldDef::new("a", FieldType::String),
            FieldDef::new("b", FieldType::String).unique().flex(),
        ]);
        let mut new = old.clone();
        new.fields[1].storage = crate::field::FieldStorage::Typed;
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(classes(&plan), vec![("promote_field", OpClass::Rewrite)]);
        assert!(plan.requires_confirmation());
        let compiled = plan.compile().unwrap();
        // the column comes plain; the unique index follows the copy
        assert_eq!(compiled[0].sql.len(), 1, "{compiled:?}");
        assert!(
            compiled[0].sql[0].contains("ADD COLUMN \"b\" varchar(255)"),
            "{compiled:?}"
        );
        assert!(!compiled[0].sql[0].contains("UNIQUE"));
        let after = promotion_constraints("c_x", &new.fields[1]);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].kind(), "add_index");
    }

    #[test]
    fn a_typed_collection_cannot_become_flex() {
        let typed = coll(vec![FieldDef::new("a", FieldType::String)]);
        let mut flex = typed.clone();
        flex.mode = crate::model::CollectionMode::Flex;
        let e = diff(Some(&typed), Some(&flex)).unwrap_err();
        assert!(
            e.to_string()
                .contains("only a flex collection can be promoted")
        );
    }

    #[test]
    fn promoting_a_flex_collection_is_a_rewrite_that_creates_the_table() {
        let mut flex = coll(vec![
            FieldDef::new("a", FieldType::String).unique(),
            FieldDef::new("b", FieldType::Integer),
        ]);
        flex.mode = crate::model::CollectionMode::Flex;
        let mut typed = flex.clone();
        typed.mode = crate::model::CollectionMode::Typed;
        let plan = diff(Some(&flex), Some(&typed)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("promote_collection", OpClass::Rewrite),
                ("create_table", OpClass::Instant),
                ("add_index", OpClass::Instant),
            ]
        );
        assert!(plan.requires_confirmation());
        assert!(plan.operations[0].flex && !plan.operations[1].flex);
        let compiled = plan.compile().unwrap();
        assert!(compiled[0].sql.is_empty());
        assert!(!compiled[0].description.starts_with("flex, no DDL"));
        assert!(compiled[1].sql[0].starts_with("CREATE TABLE"));
        // combined with another change: refused
        typed.fields.push(FieldDef::new("c", FieldType::Text));
        assert!(diff(Some(&flex), Some(&typed)).is_err());
    }

    #[test]
    fn annotation_changes_are_instant_and_compile_to_no_sql() {
        let old = coll(vec![FieldDef::new("title", FieldType::String)]);
        let mut new = old.clone();
        new.description = Some("Blog posts".into());
        new.fields[0].agent_hint = Some("Keep it under 60 characters".into());
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("set_annotations", OpClass::Instant),
                ("set_annotations", OpClass::Instant)
            ]
        );
        assert_eq!(plan.class(), OpClass::Instant);
        assert!(!plan.requires_confirmation());
        let compiled = plan.compile().unwrap();
        assert!(compiled.iter().all(|c| c.sql.is_empty()), "{compiled:?}");
        // annotations on a brand-new collection travel with create_table
        let created = diff(None, Some(&new)).unwrap();
        assert_eq!(classes(&created), vec![("create_table", OpClass::Instant)]);
        // unchanged annotations produce nothing
        assert!(diff(Some(&new), Some(&new)).unwrap().is_empty());
    }

    #[test]
    fn annotations_do_not_hide_real_changes() {
        let old = coll(vec![FieldDef::new("n", FieldType::Integer)]);
        let mut new = old.clone();
        new.fields[0].description = Some("count".into());
        new.fields[0].field_type = FieldType::Bigint;
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(plan.class(), OpClass::Rewrite);
    }

    impl CollectionDef {
        fn field_mut_for_test(&mut self, name: &str) -> &mut FieldDef {
            self.fields.iter_mut().find(|f| f.name == name).unwrap()
        }
    }

    fn with_rel(c: CollectionDef, r: RelationDef) -> CollectionDef {
        let mut c = c.with_relation(r);
        c.normalize_annotations();
        c.assign_ids();
        c
    }

    #[test]
    fn relations_on_a_new_collection_are_instant() {
        let new = with_rel(
            with_rel(
                coll(vec![FieldDef::new("title", FieldType::String)]),
                RelationDef::many_to_one("author", "person"),
            ),
            RelationDef::many_to_many("tags", "tag"),
        );
        let plan = diff(None, Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("create_table", OpClass::Instant),
                ("add_foreign_key", OpClass::Instant),
                ("add_index", OpClass::Instant),
                ("create_junction_table", OpClass::Instant),
            ]
        );
        let sql = plan.compile().unwrap();
        assert!(
            sql[0].sql[0].contains(r#""author_id" uuid"#),
            "{:?}",
            sql[0]
        );
        assert_eq!(
            sql[1].sql,
            vec![
                r#"ALTER TABLE "c_post" ADD CONSTRAINT "c_post_author_id_fkey" FOREIGN KEY ("author_id") REFERENCES "c_person" ("id") ON DELETE RESTRICT"#
            ]
        );
        assert_eq!(
            sql[2].sql,
            vec![r#"CREATE INDEX "c_post_author_id_key" ON "c_post" ("author_id")"#]
        );
        assert!(sql[3].sql[0].starts_with(r#"CREATE TABLE "j_post__tags""#));
    }

    #[test]
    fn adding_relations_to_an_existing_collection() {
        let old = coll(vec![
            FieldDef::new("title", FieldType::String),
            FieldDef::new("editor_id", FieldType::Uuid),
        ]);
        // a new optional many-to-one: new column, NOT VALID key, all instant
        let new = with_rel(old.clone(), RelationDef::many_to_one("author", "person"));
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("add_column", OpClass::Instant),
                ("add_foreign_key", OpClass::Instant),
                ("add_index", OpClass::Instant),
            ]
        );
        assert!(plan.compile().unwrap()[1].sql[0].ends_with("NOT VALID"));
        // required: the NOT NULL column without default may fail on rows
        let new = with_rel(
            old.clone(),
            RelationDef::many_to_one("author", "person").required(),
        );
        assert_eq!(
            diff(Some(&old), Some(&new)).unwrap().class(),
            OpClass::Rewrite
        );
        // adopting an existing uuid field checks its values: rewrite
        let new = with_rel(old.clone(), RelationDef::many_to_one("editor", "person"));
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("add_foreign_key", OpClass::Rewrite),
                ("add_index", OpClass::Rewrite),
            ]
        );
        assert!(!plan.compile().unwrap()[0].sql[0].contains("NOT VALID"));
        // a many-to-many is a new table
        let new = with_rel(old.clone(), RelationDef::many_to_many("tags", "tag"));
        assert_eq!(
            classes(&diff(Some(&old), Some(&new)).unwrap()),
            vec![("create_junction_table", OpClass::Instant)]
        );
    }

    #[test]
    fn changing_and_dropping_relations() {
        let base = with_rel(
            with_rel(
                coll(vec![FieldDef::new("title", FieldType::String)]),
                RelationDef::many_to_one("author", "person"),
            ),
            RelationDef::many_to_many("tags", "tag"),
        );
        // on_delete: the constraint is replaced, instant
        let mut new = base.clone();
        new.relations[0].on_delete = Some(OnDelete::SetNull);
        new.relations[1].on_delete = Some(OnDelete::Restrict);
        let plan = diff(Some(&base), Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("alter_foreign_key", OpClass::Instant),
                ("alter_foreign_key", OpClass::Instant),
            ]
        );
        let sql = plan.compile().unwrap();
        assert!(sql[1].sql[0].starts_with(
            r#"ALTER TABLE "j_post__tags" DROP CONSTRAINT "j_post__tags_target_id_fkey""#
        ));
        // required: SET NOT NULL on the key column is a rewrite
        let mut new = base.clone();
        new.relations[0].required = true;
        new.field_mut_for_test("author_id").nullable = false;
        assert_eq!(
            classes(&diff(Some(&base), Some(&new)).unwrap()),
            vec![("set_not_null", OpClass::Rewrite)]
        );
        // inverse and annotations: metadata only
        let mut new = base.clone();
        new.relations[0].inverse = Some("posts".into());
        let plan = diff(Some(&base), Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![("set_relation_meta", OpClass::Instant)]
        );
        assert!(plan.compile().unwrap()[0].sql.is_empty());
        // dropping a many-to-one keeps the column: instant
        let mut new = base.clone();
        new.relations.remove(0);
        assert_eq!(
            classes(&diff(Some(&base), Some(&new)).unwrap()),
            vec![
                ("drop_foreign_key", OpClass::Instant),
                ("drop_index", OpClass::Instant)
            ]
        );
        // dropping a many-to-many loses the links: destructive
        let mut new = base.clone();
        new.relations.remove(1);
        assert_eq!(
            classes(&diff(Some(&base), Some(&new)).unwrap()),
            vec![("drop_junction_table", OpClass::Destructive)]
        );
        // kind and target cannot change in place
        let mut new = base.clone();
        new.relations[0].target = "other".into();
        assert!(diff(Some(&base), Some(&new)).is_err());
        // dropping the collection drops its junction tables first
        assert_eq!(
            classes(&diff(Some(&base), None).unwrap()),
            vec![
                ("drop_junction_table", OpClass::Destructive),
                ("drop_table", OpClass::Destructive)
            ]
        );
    }

    #[test]
    fn indexes_on_a_new_table_are_instant_and_end_with_the_tie_breaker() {
        use crate::index::IndexDef;
        let new = coll(vec![
            FieldDef::new("title", FieldType::String).indexed(),
            FieldDef::new("score", FieldType::Integer),
        ])
        .with_index(IndexDef::new(
            "top",
            vec![IndexKey::desc("score"), IndexKey::asc("title")],
        ));
        let plan = diff(None, Some(&new)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("create_table", OpClass::Instant),
                ("create_index", OpClass::Instant),
                ("create_index", OpClass::Instant)
            ]
        );
        let sql = plan.compile_with(true).unwrap();
        // never concurrently on a table created by the same change
        assert!(sql.iter().all(|o| !o.concurrently));
        assert_eq!(
            sql[1].sql,
            vec![r#"CREATE INDEX "c_post_title_idx" ON "c_post" ("title" ASC, "id" ASC)"#]
        );
        assert_eq!(
            sql[2].sql,
            vec![
                r#"CREATE INDEX "c_post_top_ix" ON "c_post" ("score" DESC, "title" ASC, "id" ASC)"#
            ]
        );
    }

    #[test]
    fn an_index_on_an_existing_table_is_rewrite_and_built_concurrently() {
        use crate::index::IndexDef;
        let old = coll(vec![FieldDef::new("score", FieldType::Integer)]);
        let mut new = old
            .clone()
            .with_index(IndexDef::new("top", vec![IndexKey::desc("score")]).unique());
        new.assign_ids();
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(classes(&plan), vec![("create_index", OpClass::Rewrite)]);
        assert!(plan.requires_confirmation());
        // in a caller's transaction (change sets): a plain CREATE INDEX
        let in_tx = plan.compile().unwrap();
        assert!(!in_tx[0].concurrently);
        assert_eq!(
            in_tx[0].sql,
            vec![r#"CREATE UNIQUE INDEX "c_post_top_ix" ON "c_post" ("score" DESC)"#]
        );
        let conc = plan.compile_with(true).unwrap();
        assert!(conc[0].concurrently);
        assert_eq!(conc[0].index.as_deref(), Some("c_post_top_ix"));
        assert!(conc[0].sql[0].starts_with("CREATE UNIQUE INDEX CONCURRENTLY"));
        // dropping it is instant
        let plan = diff(Some(&new), Some(&old)).unwrap();
        assert_eq!(classes(&plan), vec![("remove_index", OpClass::Instant)]);
        assert_eq!(
            plan.compile().unwrap()[0].sql,
            vec![r#"DROP INDEX "c_post_top_ix""#]
        );
        // unchanged: nothing
        assert!(diff(Some(&new), Some(&new)).unwrap().is_empty());
        // a changed definition is dropped and built again (in the transaction:
        // the name is taken until the old one is gone)
        let mut changed = new.clone();
        changed.indexes[0].unique = false;
        let plan = diff(Some(&new), Some(&changed)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("remove_index", OpClass::Instant),
                ("create_index", OpClass::Rewrite)
            ]
        );
    }

    #[test]
    fn the_indexed_shortcut() {
        let old = coll(vec![FieldDef::new("score", FieldType::Integer)]);
        let mut new = old.clone();
        new.fields[0].indexed = true;
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(classes(&plan), vec![("create_index", OpClass::Rewrite)]);
        assert!(plan.compile_with(true).unwrap()[0].concurrently);
        assert_eq!(
            classes(&diff(Some(&new), Some(&old)).unwrap()),
            vec![("remove_index", OpClass::Instant)]
        );
        // renamed with the field
        let mut renamed = new.clone();
        renamed.fields[0].name = "points".into();
        let sql = diff(Some(&new), Some(&renamed)).unwrap().compile().unwrap();
        assert_eq!(
            sql[0].sql[1],
            r#"ALTER INDEX "c_post_score_idx" RENAME TO "c_post_points_idx""#
        );
        // indexed together with a rename: in the transaction
        let mut both = renamed.clone();
        both.fields[0].indexed = true;
        let mut from = old.clone();
        from.fields[0].indexed = false;
        let plan = diff(Some(&from), Some(&both)).unwrap();
        assert!(
            plan.compile_with(true)
                .unwrap()
                .iter()
                .all(|o| !o.concurrently)
        );
        // a new indexed field: built in the transaction (the column is new)
        let mut added = old.clone();
        added
            .fields
            .push(FieldDef::new("rank", FieldType::Integer).indexed());
        added.assign_ids();
        let plan = diff(Some(&old), Some(&added)).unwrap();
        assert_eq!(
            classes(&plan),
            vec![
                ("add_column", OpClass::Instant),
                ("create_index", OpClass::Rewrite)
            ]
        );
        assert!(
            plan.compile_with(true)
                .unwrap()
                .iter()
                .all(|o| !o.concurrently)
        );
    }

    #[test]
    fn declared_indexes_follow_a_renamed_field() {
        use crate::index::IndexDef;
        let mut old = coll(vec![FieldDef::new("score", FieldType::Integer)])
            .with_index(IndexDef::new("top", vec![IndexKey::desc("score")]));
        old.assign_ids();
        let mut new = old.clone();
        new.fields[0].name = "points".into();
        new.indexes[0].fields[0].field = "points".into();
        assert_eq!(
            classes(&diff(Some(&old), Some(&new)).unwrap()),
            vec![("rename_column", OpClass::Instant)]
        );
    }

    #[test]
    fn hybrid_collections_index_their_typed_part() {
        use crate::index::IndexDef;
        let mut old = CollectionDef::new(
            "post",
            vec![
                FieldDef::new("score", FieldType::Integer),
                FieldDef::new("extra", FieldType::String).flex(),
            ],
        );
        old.mode = CollectionMode::Hybrid;
        old.assign_ids();
        let mut new = old
            .clone()
            .with_index(IndexDef::new("top", vec![IndexKey::desc("score")]));
        new.assign_ids();
        new.validate().unwrap();
        let plan = diff(Some(&old), Some(&new)).unwrap();
        assert_eq!(classes(&plan), vec![("create_index", OpClass::Rewrite)]);
        assert!(!plan.operations[0].flex);
    }

    #[test]
    fn class_ordering() {
        assert!(OpClass::Instant < OpClass::Rewrite && OpClass::Rewrite < OpClass::Destructive);
    }
}
