//! Runtime schema management: field types, collection definitions, the
//! immutable snapshot, schema changes, the migration planner and the DDL
//! compiler. Only logic: Database Connect (`contentera-connect`) stores the
//! definitions and runs the changes.

pub mod annotation;
pub mod change;
pub mod ddl;
pub mod field;
pub mod ident;
pub mod index;
pub mod model;
pub mod planner;
pub mod relation;
pub mod workflow;

pub use change::{ApplyOptions, Change, ChangeReport, CollectionPatch, FieldPatch};
pub use field::{FieldDef, FieldStorage, FieldType};
pub use index::{IndexDef, IndexKey};
pub use model::{
    CollectionDef, CollectionMode, DEFAULT_FLEX_MAX_ATTRIBUTES, FLEX_MAX_ATTRIBUTES_LIMIT,
    FlexSettings, SchemaHandle, SchemaSnapshot, WorkflowMode,
};
pub use planner::{CompiledOp, OpClass, Operation, Plan, PlannedOp};
pub use relation::{OnDelete, RelationDef, RelationKind, RelationPatch};
