//! Executing the operations of a change set on one transaction, for a dry
//! run (`Trial`: every operation in a savepoint, failures recorded, the caller
//! rolls the transaction back) or for real (`Apply`: the first failure aborts).
//! Both capture the before-state and build inverses.

use std::sync::Arc;

use contentera_auth::{Accountability, Action};
use contentera_query::{
    Bind, Filter, Operation, ReadOp, Record, Scope, VarContext, bind_all,
    coerce::{Mode as CoerceMode, coerce},
    execute_in,
};
use contentera_schema::{
    ApplyOptions, CollectionDef, FieldDef, FieldType, IndexDef, OpClass, RelationDef,
    SchemaService, SchemaSnapshot,
    ident::{quote_ident, table_name},
    store,
};
use serde_json::{Value as Json, json};
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use crate::{
    error::{ChangeSetError, GateError},
    ext::{ExtCx, OpHandlers},
    gate::{ItemGate, ItemWrite, Stores},
    op::{ChangeOp, CollectionPatchJson, FieldPatchJson, RelationPatchJson, SchemaOp},
    plan::{OpPlan, PermissionVerdict, StepPreview},
};

/// Largest number of rows whose values are kept in an inverse (rows of a
/// dropped collection, values of a dropped field). Beyond that the operation
/// is irreversible and the plan says so.
pub const MAX_INVERSE_ROWS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Trial,
    Apply,
}

pub(crate) struct Outcome {
    pub plan: OpPlan,
    pub inverse: Option<Vec<ChangeOp>>,
}

/// Why one operation failed.
#[derive(Debug, Clone)]
pub(crate) struct OpFailure {
    pub code: String,
    pub message: String,
}

impl OpFailure {
    fn new(code: &str, message: impl Into<String>) -> Self {
        OpFailure {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for OpFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl From<GateError> for OpFailure {
    fn from(e: GateError) -> Self {
        OpFailure {
            code: e.code,
            message: e.message,
        }
    }
}

impl From<contentera_core::Error> for OpFailure {
    fn from(e: contentera_core::Error) -> Self {
        let code = e.code();
        let message = match e {
            contentera_core::Error::Database(d) => d.to_string(),
            other => other.to_string(),
        };
        OpFailure::new(code, message)
    }
}

impl From<contentera_query::QueryError> for OpFailure {
    fn from(e: contentera_query::QueryError) -> Self {
        OpFailure::new(e.code(), e.to_string())
    }
}

impl From<sqlx::Error> for OpFailure {
    fn from(e: sqlx::Error) -> Self {
        OpFailure::from(contentera_core::Error::from(e))
    }
}

pub(crate) struct Executor<'a> {
    pub schema: &'a SchemaService,
    pub gate: &'a dyn ItemGate,
    /// The handlers of extension operations (`ChangeOp::Ext`).
    pub handlers: &'a OpHandlers,
    /// The stores of this run besides the main transaction (the flex
    /// database): savepoints are mirrored on them.
    pub stores: &'a dyn Stores,
    /// The author: every operation runs with this scope, except operations
    /// whose verdict says an approver is needed (see [`Self::approver`]).
    pub who: &'a Accountability,
    /// The person approving the apply, if any. The service has already
    /// checked that they may approve this set (an administrator, or a
    /// designated approver whose ability covers its risk class, ADR-015);
    /// they supply the rights for operations the author may only propose.
    pub approver: Option<&'a Accountability>,
    /// The set being applied (`None` in a dry run): recorded with every
    /// write in the activity log.
    pub change_set: Option<Uuid>,
    /// The set is an undo: it only reverses what was already approved, so a
    /// person without administrator rights may carry schema operations in
    /// it like an agent may (an approver's authority applies them).
    pub is_undo: bool,
}

/// A person (not an agent) with administrator rights.
pub(crate) fn is_human_admin(who: &Accountability) -> bool {
    !who.is_agent() && who.is_effective_admin()
}

const SAVEPOINT: &str = "contentera_change_op";

impl Executor<'_> {
    /// Run `ops` on `conn`. In `Trial` mode failures are recorded in the
    /// returned plans; in `Apply` mode the first failure is returned as
    /// [`ChangeSetError::ApplyFailed`] (the caller rolls back).
    pub async fn run(
        &self,
        conn: &mut PgConnection,
        ops: &[ChangeOp],
        mode: Mode,
    ) -> Result<Vec<Outcome>, ChangeSetError> {
        let mut snapshot = Arc::new(store::load_snapshot_in(conn).await?);
        let mut out = Vec::with_capacity(ops.len());
        for (seq, op) in ops.iter().enumerate() {
            let mut plan = OpPlan {
                seq,
                kind: op.kind(),
                draft: op.is_draft(),
                summary: op.summary(),
                class: static_class(op),
                affected_rows: 0,
                permission: self.verdict(op),
                error: None,
                warnings: Vec::new(),
                reversible: false,
                steps: Vec::new(),
                min_level: None,
            };
            // An extension operation: its handler says what it is.
            if let ChangeOp::Ext {
                domain,
                op: name,
                payload,
            } = op
            {
                match self.handlers.validate(domain, name, payload) {
                    Ok((handler, ext)) => {
                        plan.class = ext.class;
                        plan.summary = ext.summary;
                        plan.min_level = ext.min_level;
                        plan.permission = handler.verdict(self.who, name, payload);
                    }
                    Err(e) => {
                        if mode == Mode::Apply {
                            return Err(ChangeSetError::ApplyFailed {
                                seq: Some(seq),
                                code: e.code,
                                message: e.message,
                            });
                        }
                        plan.error = Some(OpFailure::from(e).to_string());
                        out.push(Outcome {
                            plan,
                            inverse: None,
                        });
                        continue;
                    }
                }
            }
            if mode == Mode::Apply
                && plan.permission.allowed
                && plan.permission.needs_approver
                && self.approver.is_none()
            {
                return Err(ChangeSetError::ApplyFailed {
                    seq: Some(seq),
                    code: "forbidden".into(),
                    message: format!(
                        "operation {seq} needs a person's approval: {}",
                        plan.permission.reason.clone().unwrap_or_default()
                    ),
                });
            }
            if !plan.permission.allowed {
                if mode == Mode::Apply {
                    return Err(ChangeSetError::ApplyFailed {
                        seq: Some(seq),
                        code: "forbidden".into(),
                        message: plan.permission.reason.clone().unwrap_or_default(),
                    });
                }
                out.push(Outcome {
                    plan,
                    inverse: None,
                });
                continue;
            }
            if mode == Mode::Trial {
                self.savepoint(conn, "SAVEPOINT").await?;
            }
            let result = self.exec_one(conn, &snapshot, op, &mut plan).await;
            match result {
                Ok((inverse, schema_changed)) => {
                    if mode == Mode::Trial {
                        self.savepoint(conn, "RELEASE SAVEPOINT").await?;
                    }
                    plan.reversible = inverse.is_some();
                    if inverse.is_none() && plan.warnings.is_empty() {
                        plan.warnings.push(format!(
                            "irreversible: more than {MAX_INVERSE_ROWS} rows would have to be kept to undo this"
                        ));
                    }
                    if schema_changed {
                        snapshot = Arc::new(store::load_snapshot_in(conn).await?);
                    }
                    out.push(Outcome { plan, inverse });
                }
                Err(f) => {
                    if mode == Mode::Apply {
                        return Err(ChangeSetError::ApplyFailed {
                            seq: Some(seq),
                            code: f.code,
                            message: f.message,
                        });
                    }
                    self.savepoint(conn, "ROLLBACK TO SAVEPOINT").await?;
                    self.savepoint(conn, "RELEASE SAVEPOINT").await?;
                    plan.error = Some(f.to_string());
                    out.push(Outcome {
                        plan,
                        inverse: None,
                    });
                }
            }
        }
        Ok(out)
    }

    /// The author's permission for one operation.
    fn verdict(&self, op: &ChangeOp) -> PermissionVerdict {
        let admin = self.who.is_effective_admin();
        let admin_only = |what: &str| {
            if admin {
                PermissionVerdict::allowed()
            } else {
                PermissionVerdict::denied(format!("{what} need(s) an administrator"))
            }
        };
        let check = |collection: &str, action: Action, data: Option<&Record>| {
            let fields: Vec<String> = data
                .map(|d| d.keys().cloned().collect())
                .unwrap_or_default();
            match self.gate.check(self.who, collection, action, &fields) {
                Ok(()) => PermissionVerdict::allowed(),
                Err(reason) => PermissionVerdict::denied(reason),
            }
        };
        match op {
            // An agent may propose schema changes without administrator
            // rights; a human administrator's approval applies them (ADR-012
            // amendment). Everyone else needs the rights themselves.
            ChangeOp::Schema(_) if !admin && (self.who.is_agent() || self.is_undo) => {
                PermissionVerdict::approver_needed(
                    "schema changes need an administrator: the author is not one, so the \
                     approval of a person who may approve this change applies them",
                )
            }
            ChangeOp::PluginInstall { .. } | ChangeOp::PluginRemove { .. } => {
                admin_only("plugin changes")
            }
            ChangeOp::Schema(_) => admin_only("schema changes"),
            ChangeOp::ItemRestore { .. } => admin_only("restoring a row with its system columns"),
            ChangeOp::Permission { .. } => admin_only("permission changes"),
            ChangeOp::ItemCreate {
                collection, data, ..
            } => check(collection, Action::Create, Some(data)),
            ChangeOp::ItemUpdate {
                collection, data, ..
            } => check(collection, Action::Update, Some(data)),
            ChangeOp::ItemDelete { collection, .. } => check(collection, Action::Delete, None),
            ChangeOp::Publish { collection, .. } => check(collection, Action::Publish, None),
            // Set from the handler in `run`.
            ChangeOp::Ext { domain, .. } => match self.handlers.get(domain) {
                Some(_) => PermissionVerdict::allowed(),
                None => PermissionVerdict::denied(format!("unknown extension domain '{domain}'")),
            },
        }
    }

    /// Execute one operation. Returns its inverse (`None` = irreversible) and
    /// whether the schema changed.
    async fn exec_one(
        &self,
        conn: &mut PgConnection,
        snapshot: &Arc<SchemaSnapshot>,
        op: &ChangeOp,
        plan: &mut OpPlan,
    ) -> Result<(Option<Vec<ChangeOp>>, bool), OpFailure> {
        if plan.class == OpClass::Code
            && self.change_set.is_some()
            && !self.approver.is_some_and(is_human_admin)
        {
            return Err(OpFailure::new(
                "forbidden",
                "plugin changes require administrator approval",
            ));
        }
        // Security class (roles, agents, auth settings): applied only with
        // the approval of an administrator who is a person (ADR-020).
        if plan.class == OpClass::Security
            && self.change_set.is_some()
            && !self.approver.is_some_and(is_human_admin)
        {
            return Err(OpFailure::new(
                "forbidden",
                "security changes are applied only with the approval of an administrator who is a person",
            ));
        }
        match op {
            ChangeOp::Ext {
                domain,
                op: name,
                payload,
            } => {
                let handler = self.handlers.get(domain).ok_or_else(|| {
                    OpFailure::new(
                        "validation_failed",
                        format!("unknown extension domain '{domain}'"),
                    )
                })?;
                let cx = ExtCx {
                    who: self.who,
                    change_set: self.change_set,
                    snapshot: snapshot.clone(),
                    stores: self.stores,
                };
                let done = handler.apply(conn, &cx, name, payload).await?;
                plan.affected_rows = done.affected_rows;
                plan.warnings.extend(done.warnings);
                if done.inverse.is_none() && plan.warnings.is_empty() {
                    plan.warnings
                        .push("irreversible: this change cannot be undone".into());
                }
                Ok((done.inverse, false))
            }
            ChangeOp::PluginInstall { package } => {
                let plugin = package.clone();
                contentera_plugin::isolated(move || plugin.validate())
                    .await
                    .map_err(|e| OpFailure::new("invalid_plugin", e.to_string()))?;
                let result = sqlx::query("INSERT INTO ochna_plugins(name,installation,package) VALUES ($1,$2,$3) ON CONFLICT (name) DO NOTHING")
                    .bind(&package.name).bind(self.change_set.unwrap_or_else(Uuid::new_v4))
                    .bind(sqlx::types::Json(package)).execute(&mut *conn).await?;
                if result.rows_affected() != 1 {
                    return Err(OpFailure::new("plugin_exists", "plugin already installed"));
                }
                plan.affected_rows = 1;
                plan.warnings.push("Review the component and grants. Remove it with a separate plugin_remove proposal.".into());
                Ok((None, false))
            }
            ChangeOp::PluginRemove { name, installation } => {
                let result =
                    sqlx::query("DELETE FROM ochna_plugins WHERE name=$1 AND installation=$2")
                        .bind(name)
                        .bind(installation)
                        .execute(&mut *conn)
                        .await?;
                if result.rows_affected() != 1 {
                    return Err(OpFailure::new(
                        "plugin_missing",
                        "installation no longer exists",
                    ));
                }
                plan.affected_rows = 1;
                plan.warnings
                    .push("Reinstallation requires a new approval.".into());
                Ok((None, false))
            }
            ChangeOp::Schema(s) => {
                let inverse = self.exec_schema(conn, snapshot, s, plan).await?;
                Ok((inverse, true))
            }
            ChangeOp::ItemCreate {
                collection, data, ..
            } => {
                let rows = self
                    .gate
                    .write(
                        conn,
                        self.stores,
                        snapshot.clone(),
                        self.who,
                        ItemWrite::Create {
                            collection: collection.clone(),
                            data: data.clone(),
                        },
                        self.change_set,
                    )
                    .await?;
                plan.affected_rows = rows.len() as u64;
                let id = row_id(rows.first())?;
                Ok((
                    Some(vec![ChangeOp::ItemDelete {
                        collection: collection.clone(),
                        key: id,
                    }]),
                    false,
                ))
            }
            ChangeOp::ItemUpdate {
                collection,
                key,
                data,
                ..
            } => {
                let fields: Vec<String> = data.keys().cloned().collect();
                let before = self
                    .read_item(conn, snapshot, collection, *key, Some(&fields))
                    .await?
                    .ok_or_else(|| item_not_found(collection, *key))?;
                let rows = self
                    .gate
                    .write(
                        conn,
                        self.stores,
                        snapshot.clone(),
                        self.who,
                        ItemWrite::Update {
                            collection: collection.clone(),
                            key: *key,
                            data: data.clone(),
                        },
                        self.change_set,
                    )
                    .await?;
                if rows.is_empty() {
                    return Err(not_visible(collection, *key));
                }
                plan.affected_rows = rows.len() as u64;
                let previous: Record = before
                    .into_iter()
                    .filter(|(k, _)| data.contains_key(k))
                    .collect();
                Ok((
                    Some(vec![ChangeOp::ItemUpdate {
                        collection: collection.clone(),
                        key: *key,
                        data: previous,
                        draft: false,
                    }]),
                    false,
                ))
            }
            ChangeOp::ItemDelete { collection, key } => {
                let before = self
                    .read_item(conn, snapshot, collection, *key, None)
                    .await?
                    .ok_or_else(|| item_not_found(collection, *key))?;
                let rows = self
                    .gate
                    .write(
                        conn,
                        self.stores,
                        snapshot.clone(),
                        self.who,
                        ItemWrite::Delete {
                            collection: collection.clone(),
                            key: *key,
                        },
                        self.change_set,
                    )
                    .await?;
                if rows.is_empty() {
                    return Err(not_visible(collection, *key));
                }
                plan.affected_rows = rows.len() as u64;
                Ok((
                    Some(vec![ChangeOp::ItemRestore {
                        collection: collection.clone(),
                        data: before,
                    }]),
                    false,
                ))
            }
            ChangeOp::ItemRestore { collection, data } => {
                // Typed rows are inserted here; the gate writes flex and
                // hybrid items (their flex part is in the other database).
                // Either way the gate records the restore in the log.
                let typed = !has_flex_part(snapshot, collection);
                let id = if typed {
                    restore_row(conn, snapshot, collection, data).await?
                } else {
                    row_id(Some(data)).map_err(|_| {
                        OpFailure::new("invalid_value", "a restored row needs its 'id'")
                    })?
                };
                self.gate
                    .restore(
                        conn,
                        self.stores,
                        snapshot.clone(),
                        self.who,
                        collection,
                        data,
                        typed,
                        self.change_set,
                    )
                    .await?;
                plan.affected_rows = 1;
                Ok((
                    Some(vec![ChangeOp::ItemDelete {
                        collection: collection.clone(),
                        key: id,
                    }]),
                    false,
                ))
            }
            ChangeOp::Publish {
                collection,
                key,
                unpublish,
            } => {
                // Publishing an item that is already published applies its
                // pending draft version (ADR-017), which has no inverse here.
                let status = self
                    .read_item(
                        conn,
                        snapshot,
                        collection,
                        *key,
                        Some(&["status".to_string()]),
                    )
                    .await?
                    .and_then(|r| r.get("status").and_then(Json::as_str).map(str::to_string));
                let publishes_a_draft = !*unpublish && status.as_deref() == Some("published");
                let rows = self
                    .gate
                    .write(
                        conn,
                        self.stores,
                        snapshot.clone(),
                        self.who,
                        ItemWrite::Publish {
                            collection: collection.clone(),
                            key: *key,
                            unpublish: *unpublish,
                        },
                        self.change_set,
                    )
                    .await?;
                if rows.is_empty() {
                    return Err(OpFailure::new(
                        "not_found",
                        format!(
                            "item {key} of '{collection}' is not visible to the author or is already {}",
                            if *unpublish {
                                "not published"
                            } else {
                                "published"
                            }
                        ),
                    ));
                }
                plan.affected_rows = rows.len() as u64;
                if publishes_a_draft {
                    plan.warnings.push(
                        "irreversible: this publishes the pending draft version of an item that is already published; the previous published content is in its revisions"
                            .to_string(),
                    );
                    return Ok((None, false));
                }
                // Undo goes back to the other state (an unpublish to
                // `archived` is not expressible here, so it undoes to draft).
                Ok((
                    Some(vec![ChangeOp::Publish {
                        collection: collection.clone(),
                        key: *key,
                        unpublish: !*unpublish,
                    }]),
                    false,
                ))
            }
            // Replace a role's permissions like `PUT /roles/{id}/permissions`,
            // on this transaction; the inverse puts the old ones back. The
            // service reloads the policy after the commit.
            ChangeOp::Permission { role, permissions } => {
                let auth = |e: contentera_auth::AuthError| OpFailure::new(e.code(), e.to_string());
                let before = contentera_auth::permission_inputs_in(conn, *role)
                    .await
                    .map_err(auth)?;
                let after =
                    contentera_auth::replace_permissions_in(conn, *role, permissions.clone())
                        .await
                        .map_err(auth)?;
                plan.affected_rows = (before.len() + after.len()) as u64;
                Ok((
                    Some(vec![ChangeOp::Permission {
                        role: *role,
                        permissions: before,
                    }]),
                    false,
                ))
            }
        }
    }

    /// A savepoint statement on the main transaction and the other stores.
    async fn savepoint(&self, conn: &mut PgConnection, verb: &str) -> Result<(), ChangeSetError> {
        savepoint(conn, verb).await?;
        self.stores
            .savepoint(verb, SAVEPOINT)
            .await
            .map_err(|e| ChangeSetError::Internal(format!("savepoint on the flex database: {e}")))
    }

    /// The before-state of one item (system read, item locked): typed rows
    /// here, items with a flex part through the gate.
    async fn read_item(
        &self,
        conn: &mut PgConnection,
        snapshot: &Arc<SchemaSnapshot>,
        collection: &str,
        key: Uuid,
        fields: Option<&[String]>,
    ) -> Result<Option<Record>, OpFailure> {
        if !has_flex_part(snapshot, collection) {
            return read_row(conn, snapshot, collection, key, fields).await;
        }
        Ok(self
            .gate
            .read_item(conn, self.stores, snapshot.clone(), collection, key, fields)
            .await?)
    }

    async fn exec_schema(
        &self,
        conn: &mut PgConnection,
        snapshot: &Arc<SchemaSnapshot>,
        s: &SchemaOp,
        plan: &mut OpPlan,
    ) -> Result<Option<Vec<ChangeOp>>, OpFailure> {
        let before = snapshot.collection(s.collection()).cloned();
        let rows = match &before {
            Some(c) => count_rows(conn, &c.name).await?,
            None => 0,
        };
        // Capture what an inverse needs BEFORE the change runs.
        let inverse = match (s, &before) {
            (SchemaOp::CreateCollection { name, .. }, _) => {
                Some(vec![ChangeOp::Schema(SchemaOp::DropCollection {
                    collection: name.clone(),
                })])
            }
            (SchemaOp::UpdateCollection { collection, patch }, Some(c)) => {
                Some(vec![ChangeOp::Schema(SchemaOp::UpdateCollection {
                    collection: collection.clone(),
                    patch: CollectionPatchJson {
                        display_name: patch
                            .display_name
                            .as_ref()
                            .map(|_| c.custom_display_name.clone()),
                        show_in_menu: patch.show_in_menu.map(|_| c.show_in_menu),
                        description: patch.description.as_ref().map(|_| c.description.clone()),
                        agent_hint: patch.agent_hint.as_ref().map(|_| c.agent_hint.clone()),
                        workflow: patch.workflow.map(|_| c.workflow),
                    },
                })])
            }
            (SchemaOp::AddField { collection, field }, _) => {
                Some(vec![ChangeOp::Schema(SchemaOp::DropField {
                    collection: collection.clone(),
                    field: field.name.clone(),
                })])
            }
            (SchemaOp::DropCollection { .. }, Some(c)) => {
                inverse_of_drop_collection(conn, snapshot, c).await?
            }
            (SchemaOp::DropField { field, .. }, Some(c)) => match c.field(field) {
                Some(f) => inverse_of_drop_field(conn, snapshot, c, f).await?,
                None => None, // the schema service reports the error below
            },
            (
                SchemaOp::UpdateField {
                    collection,
                    field,
                    patch,
                },
                Some(c),
            ) => c
                .field(field)
                .map(|old| vec![inverse_of_update_field(collection, old, patch)]),
            (
                SchemaOp::AddRelation {
                    collection,
                    relation,
                },
                Some(c),
            ) => {
                let mut inv = vec![ChangeOp::Schema(SchemaOp::DropRelation {
                    collection: collection.clone(),
                    relation: relation.name.clone(),
                })];
                // A foreign key field created by the relation goes with it.
                if let Some(fk) = relation.fk_field()
                    && c.field(&fk).is_none()
                {
                    inv.push(ChangeOp::Schema(SchemaOp::DropField {
                        collection: collection.clone(),
                        field: fk,
                    }));
                }
                Some(inv)
            }
            (
                SchemaOp::UpdateRelation {
                    collection,
                    relation,
                    patch,
                },
                Some(c),
            ) => c.relation(relation).map(|old| {
                vec![ChangeOp::Schema(SchemaOp::UpdateRelation {
                    collection: collection.clone(),
                    relation: relation.clone(),
                    patch: RelationPatchJson {
                        on_delete: patch.on_delete.map(|_| old.delete_rule()),
                        required: patch.required.map(|_| old.required),
                        inverse: patch.inverse.as_ref().map(|_| old.inverse.clone()),
                        description: patch.description.as_ref().map(|_| old.description.clone()),
                        agent_hint: patch.agent_hint.as_ref().map(|_| old.agent_hint.clone()),
                    },
                })]
            }),
            (
                SchemaOp::DropRelation {
                    collection,
                    relation,
                },
                Some(c),
            ) => match c.relation(relation) {
                // The key column and its values stay: adding the relation
                // again adopts them.
                Some(r) if r.is_many_to_one() => {
                    Some(vec![ChangeOp::Schema(SchemaOp::AddRelation {
                        collection: collection.clone(),
                        relation: portable_relation(r),
                    })])
                }
                // The links are dropped with the junction table.
                _ => None,
            },
            (SchemaOp::AddIndex { collection, index }, _) => {
                Some(vec![ChangeOp::Schema(SchemaOp::DropIndex {
                    collection: collection.clone(),
                    index: index.name.clone(),
                })])
            }
            (SchemaOp::DropIndex { collection, index }, Some(c)) => c.index(index).map(|i| {
                vec![ChangeOp::Schema(SchemaOp::AddIndex {
                    collection: collection.clone(),
                    index: IndexDef {
                        id: Uuid::nil(),
                        ..i.clone()
                    },
                })]
            }),
            (_, None) => None,
        };

        let change = s.to_change();
        let report = self
            .schema
            .apply_in(
                conn,
                &change,
                ApplyOptions {
                    dry_run: false,
                    // The change set's decision is the confirmation.
                    confirm: true,
                },
            )
            .await?;
        // Record the change in the activity log on the same transaction
        // (applies only; a dry run is rolled back anyway).
        if report.applied
            && let Some(id) = self.change_set
        {
            self.gate
                .schema_applied(conn, self.who, id, &change, &report)
                .await?;
        }
        plan.class = report.class;
        plan.affected_rows = if matches!(s, SchemaOp::CreateCollection { .. }) {
            0
        } else {
            rows
        };
        plan.steps = report
            .operations
            .iter()
            .map(|o| StepPreview {
                kind: o.kind.clone(),
                class: o.class,
                description: o.description.clone(),
                sql: o.sql.clone(),
            })
            .collect();
        if !report.applied {
            plan.warnings
                .push("no change: the schema already looks like this".into());
            return Ok(Some(Vec::new()));
        }
        Ok(inverse)
    }
}

/// Class known without running anything (schema operations get the
/// planner's class once they run; this is the conservative fallback for a
/// schema operation that fails in the dry run).
pub(crate) fn static_class(op: &ChangeOp) -> OpClass {
    match op {
        ChangeOp::PluginInstall { .. } | ChangeOp::PluginRemove { .. } => OpClass::Code,
        ChangeOp::ItemDelete { .. } => OpClass::Destructive,
        ChangeOp::Schema(
            SchemaOp::DropCollection { .. }
            | SchemaOp::DropField { .. }
            | SchemaOp::DropRelation { .. },
        ) => OpClass::Destructive,
        ChangeOp::Schema(
            SchemaOp::UpdateField { .. }
            | SchemaOp::AddRelation { .. }
            | SchemaOp::UpdateRelation { .. }
            | SchemaOp::AddIndex { .. },
        ) => OpClass::Rewrite,
        _ => OpClass::Instant,
    }
}

/// The collection keeps (some of) its items in the flex database.
fn has_flex_part(snapshot: &SchemaSnapshot, collection: &str) -> bool {
    snapshot
        .collection(collection)
        .is_some_and(CollectionDef::has_flex_part)
}

async fn savepoint(conn: &mut PgConnection, verb: &str) -> Result<(), ChangeSetError> {
    // Fixed strings only.
    sqlx::query(AssertSqlSafe(format!("{verb} {SAVEPOINT}")))
        .execute(&mut *conn)
        .await?;
    Ok(())
}

fn item_not_found(collection: &str, key: Uuid) -> OpFailure {
    OpFailure::new(
        "not_found",
        format!("item {key} of '{collection}' does not exist"),
    )
}

fn not_visible(collection: &str, key: Uuid) -> OpFailure {
    OpFailure::new(
        "not_found",
        format!("item {key} of '{collection}' is not visible to the author"),
    )
}

fn row_id(row: Option<&Record>) -> Result<Uuid, OpFailure> {
    row.and_then(|r| r.get("id"))
        .and_then(Json::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| OpFailure::new("internal_error", "written row without id"))
}

/// Rows of a collection's table. The name was validated by the registry.
async fn count_rows(conn: &mut PgConnection, collection: &str) -> Result<u64, OpFailure> {
    let sql = format!(
        "SELECT count(*) FROM {}",
        quote_ident(&table_name(collection))
    );
    let n: i64 = sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_one(&mut *conn)
        .await?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// Read one row with no permission scope (system read for the before-state),
/// after locking it so it cannot change before the write.
/// The row `key` of a typed collection (system read, row locked), for the
/// before-state of an extension operation.
pub async fn read_typed_row(
    conn: &mut PgConnection,
    snapshot: &SchemaSnapshot,
    collection: &str,
    key: Uuid,
    fields: Option<&[String]>,
) -> Result<Option<Record>, GateError> {
    read_row(conn, snapshot, collection, key, fields)
        .await
        .map_err(|f| GateError {
            status: 400,
            code: f.code,
            message: f.message,
        })
}

async fn read_row(
    conn: &mut PgConnection,
    snapshot: &SchemaSnapshot,
    collection: &str,
    key: Uuid,
    fields: Option<&[String]>,
) -> Result<Option<Record>, OpFailure> {
    if snapshot.collection(collection).is_none() {
        return Err(OpFailure::new(
            "unknown_collection",
            format!("collection '{collection}' does not exist"),
        ));
    }
    let lock = format!(
        "SELECT 1 FROM {} WHERE id = $1 FOR UPDATE",
        quote_ident(&table_name(collection))
    );
    sqlx::query(AssertSqlSafe(lock))
        .bind(key)
        .execute(&mut *conn)
        .await?;
    let mut op = ReadOp::new(collection);
    op.filter = Some(Filter::from_json(&json!({ "id": key.to_string() }))?);
    op.limit = 1;
    if let Some(f) = fields {
        let mut sel: Vec<_> = f
            .iter()
            .filter(|n| {
                snapshot
                    .collection(collection)
                    .and_then(|c| c.field(n))
                    .is_some()
            })
            .map(|n| contentera_query::FieldSelector::Field(n.clone()))
            .collect();
        sel.push(contentera_query::FieldSelector::field("id"));
        op.fields = Some(sel);
    }
    let out = execute_in(
        conn,
        snapshot,
        Operation::Read(op),
        Scope::unrestricted(),
        VarContext::anonymous(),
    )
    .await?;
    Ok(out.rows.into_iter().next())
}

/// Up to `MAX_INVERSE_ROWS` rows (system read); `None` if there are more.
async fn read_all(
    conn: &mut PgConnection,
    snapshot: &SchemaSnapshot,
    collection: &str,
    filter: Option<Filter>,
    fields: Option<Vec<String>>,
) -> Result<Option<Vec<Record>>, OpFailure> {
    let mut op = ReadOp::new(collection);
    op.filter = filter;
    op.limit = MAX_INVERSE_ROWS as u32;
    op.total_count = true;
    op.sort = vec![contentera_query::SortSpec::asc("created_at")];
    op.fields = fields.map(|f| {
        f.into_iter()
            .map(contentera_query::FieldSelector::Field)
            .collect()
    });
    let out = execute_in(
        conn,
        snapshot,
        Operation::Read(op),
        Scope::unrestricted(),
        VarContext::anonymous(),
    )
    .await?;
    if out.total_count.unwrap_or(0) as usize > MAX_INVERSE_ROWS {
        return Ok(None);
    }
    Ok(Some(out.rows))
}

/// A relation as a client would declare it (no id, no junction name).
fn portable_relation(r: &RelationDef) -> RelationDef {
    RelationDef {
        id: Uuid::nil(),
        junction: None,
        ..r.clone()
    }
}

fn without_id(f: &FieldDef) -> FieldDef {
    FieldDef {
        id: Uuid::nil(),
        ..f.clone()
    }
}

async fn inverse_of_drop_collection(
    conn: &mut PgConnection,
    snapshot: &SchemaSnapshot,
    c: &CollectionDef,
) -> Result<Option<Vec<ChangeOp>>, OpFailure> {
    let Some(rows) = read_all(conn, snapshot, &c.name, None, None).await? else {
        return Ok(None);
    };
    // The table comes back without its relations, the rows with their key
    // values, then the relations (adopting the key columns, which checks
    // them, so the order of rows that point at each other does not matter),
    // then the many-to-many links.
    let mut inv = vec![ChangeOp::Schema(SchemaOp::CreateCollection {
        name: c.name.clone(),
        fields: c.fields.iter().map(without_id).collect(),
        display_name: c.custom_display_name.clone(),
        show_in_menu: (!c.show_in_menu).then_some(false),
        description: c.description.clone(),
        agent_hint: c.agent_hint.clone(),
        workflow: c.workflow,
        relations: Vec::new(),
        indexes: c
            .indexes
            .iter()
            .map(|i| IndexDef {
                id: Uuid::nil(),
                ..i.clone()
            })
            .collect(),
    })];
    let m2m: Vec<&str> = c
        .relations
        .iter()
        .filter(|r| r.is_many_to_many())
        .map(|r| r.name.as_str())
        .collect();
    let mut links = Vec::new();
    for mut data in rows {
        let mut lists = Record::new();
        for name in &m2m {
            if let Some(v) = data.remove(*name)
                && v.as_array().is_some_and(|a| !a.is_empty())
            {
                lists.insert((*name).to_string(), v);
            }
        }
        if !lists.is_empty()
            && let Some(id) = data
                .get("id")
                .and_then(Json::as_str)
                .and_then(|s| Uuid::parse_str(s).ok())
        {
            links.push(ChangeOp::ItemUpdate {
                collection: c.name.clone(),
                key: id,
                data: lists,
                draft: false,
            });
        }
        inv.push(ChangeOp::ItemRestore {
            collection: c.name.clone(),
            data,
        });
    }
    inv.extend(c.relations.iter().map(|r| {
        ChangeOp::Schema(SchemaOp::AddRelation {
            collection: c.name.clone(),
            relation: portable_relation(r),
        })
    }));
    inv.extend(links);
    Ok(Some(inv))
}

/// Re-add the field as nullable without default, put the non-null values
/// back, then restore NOT NULL / default (adding a NOT NULL column to a
/// populated table would fail, and a default would fill rows that were NULL).
async fn inverse_of_drop_field(
    conn: &mut PgConnection,
    snapshot: &SchemaSnapshot,
    c: &CollectionDef,
    f: &FieldDef,
) -> Result<Option<Vec<ChangeOp>>, OpFailure> {
    let filter = Filter::from_json(&json!({ f.name.clone(): { "_nnull": true } }))?;
    let Some(rows) = read_all(
        conn,
        snapshot,
        &c.name,
        Some(filter),
        Some(vec!["id".into(), f.name.clone()]),
    )
    .await?
    else {
        return Ok(None);
    };
    let mut relaxed = without_id(f);
    relaxed.nullable = true;
    relaxed.default = None;
    let mut inv = vec![ChangeOp::Schema(SchemaOp::AddField {
        collection: c.name.clone(),
        field: relaxed,
    })];
    for r in rows {
        let Some(id) = r
            .get("id")
            .and_then(Json::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
        else {
            continue;
        };
        let mut data = Record::new();
        data.insert(
            f.name.clone(),
            r.get(&f.name).cloned().unwrap_or(Json::Null),
        );
        inv.push(ChangeOp::ItemUpdate {
            collection: c.name.clone(),
            key: id,
            data,
            draft: false,
        });
    }
    if !f.nullable || f.default.is_some() {
        inv.push(ChangeOp::Schema(SchemaOp::UpdateField {
            collection: c.name.clone(),
            field: f.name.clone(),
            patch: FieldPatchJson {
                nullable: (!f.nullable).then_some(false),
                default: f.default.clone().map(Some),
                ..Default::default()
            },
        }));
    }
    Ok(Some(inv))
}

/// The patch that puts every attribute the patch touches back.
fn inverse_of_update_field(collection: &str, old: &FieldDef, patch: &FieldPatchJson) -> ChangeOp {
    let new_name = patch.name.clone().unwrap_or_else(|| old.name.clone());
    let type_changed = patch.field_type.is_some_and(|t| t != old.field_type);
    let inv = FieldPatchJson {
        name: (new_name != old.name).then(|| old.name.clone()),
        field_type: type_changed.then_some(old.field_type),
        nullable: patch
            .nullable
            .filter(|n| *n != old.nullable)
            .map(|_| old.nullable),
        unique: patch
            .unique
            .filter(|u| *u != old.unique)
            .map(|_| old.unique),
        // A type change may drop the default; put it back explicitly.
        default: (patch.default.is_some() || type_changed).then(|| old.default.clone()),
        description: patch.description.as_ref().map(|_| old.description.clone()),
        agent_hint: patch.agent_hint.as_ref().map(|_| old.agent_hint.clone()),
        indexed: patch
            .indexed
            .filter(|i| *i != old.indexed)
            .map(|_| old.indexed),
    };
    ChangeOp::Schema(SchemaOp::UpdateField {
        collection: collection.to_string(),
        field: new_name,
        patch: inv,
    })
}

/// Insert a whole row, system columns included. Identifiers come from the
/// snapshot (validated names, quoted), values go through `contentera-query`'s
/// coercion and are bound, never interpolated.
async fn restore_row(
    conn: &mut PgConnection,
    snapshot: &SchemaSnapshot,
    collection: &str,
    data: &Record,
) -> Result<Uuid, OpFailure> {
    let coll = snapshot.collection(collection).ok_or_else(|| {
        OpFailure::new(
            "unknown_collection",
            format!("collection '{collection}' does not exist"),
        )
    })?;
    let id = row_id(Some(data))
        .map_err(|_| OpFailure::new("invalid_value", "a restored row needs its 'id'"))?;
    let mut cols = Vec::with_capacity(data.len());
    let mut binds: Vec<Bind> = Vec::with_capacity(data.len());
    for (k, v) in data {
        let ty = match k.as_str() {
            "id" => FieldType::Uuid,
            "created_at" | "updated_at" => FieldType::Timestamp,
            f => match coll.field(f) {
                Some(def) => def.field_type,
                None => {
                    return Err(OpFailure::new(
                        "unknown_field",
                        format!("'{collection}' has no field '{f}'"),
                    ));
                }
            },
        };
        let bind = if v.is_null() {
            Bind::Null(ty)
        } else {
            coerce(ty, k, v, CoerceMode::Write)?
        };
        cols.push(quote_ident(k));
        binds.push(bind);
    }
    let placeholders: Vec<String> = binds
        .iter()
        .enumerate()
        .map(|(i, b)| b.placeholder(i + 1))
        .collect();
    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({})",
        quote_ident(&table_name(collection)),
        cols.join(", "),
        placeholders.join(", ")
    );
    bind_all(&sql, &binds).execute(&mut *conn).await?;
    Ok(id)
}

/// [`restore_row`] for the gate: the table part of a hybrid item (given only
/// its typed fields and system columns), put back by the inverse of a delete.
pub async fn insert_row(
    conn: &mut PgConnection,
    snapshot: &SchemaSnapshot,
    collection: &str,
    data: &Record,
) -> Result<Uuid, GateError> {
    restore_row(conn, snapshot, collection, data)
        .await
        .map_err(|f| GateError {
            status: match f.code.as_str() {
                "conflict" => 409,
                "unknown_collection" => 404,
                c if c.starts_with("invalid") || c.starts_with("unknown") => 400,
                _ => 500,
            },
            code: f.code,
            message: f.message,
        })
}
