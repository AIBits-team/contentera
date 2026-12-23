//! The content workflow at the enforcement point (ADR-013): who sees
//! unpublished items, and publish / unpublish / schedule with the `publish`
//! permission, plus the scheduler's claim-and-apply step.
//!
//! Everything here is a method of [`Enforcer`] (a child module of
//! `enforce.rs`, so it shares its private helpers): REST, GraphQL, SOAP, MCP
//! and change sets reach it through the same functions, and every state change
//! is one [`SavePackage`], saved together with its activity and revision rows.

use chrono::{DateTime, SecondsFormat, Utc};
use contentera_schema::workflow::{DRAFT, PUBLISH_AT, PUBLISHED, STATUS, UNPUBLISH_AT};

use super::{
    hybrid::{ids_of, keys},
    *,
};

/// What one scheduler pass did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScheduleRun {
    pub published: u64,
    pub unpublished: u64,
}

impl ScheduleRun {
    pub fn total(self) -> u64 {
        self.published + self.unpublished
    }
}

/// Most items one scheduler transaction claims.
pub const MAX_SCHEDULE_BATCH: u32 = 1000;

pub(super) fn not_enabled(collection: &str) -> ApiError {
    ApiError::http(
        StatusCode::UNPROCESSABLE_ENTITY,
        "workflow_not_enabled",
        format!(
            "'{collection}' has no content workflow: turn it on with \"workflow\": \"draft_publish\" on the collection"
        ),
    )
}

impl Enforcer {
    // --------------------------------------------------------- visibility

    /// The extra filter a read of `collection` gets, or `None` for no
    /// restriction.
    ///
    /// Published items (and legacy rows without a status) are visible to
    /// everyone who may read the collection. Draft and archived items are
    /// visible to administrators and to whoever holds `create`, `update` or
    /// `publish` on the collection, within the row filter of those
    /// permissions: a role with an unrestricted editing permission sees every
    /// draft, one limited to its own items sees its own drafts. Everybody
    /// else (the Public role, read-only roles) sees published items only.
    pub(super) fn visibility(
        &self,
        who: &Accountability,
        snapshot: &SchemaSnapshot,
        collection: &str,
    ) -> Result<Option<Filter>, ApiError> {
        let Some(def) = snapshot.collection(collection).filter(|c| c.has_workflow()) else {
            return Ok(None);
        };
        if who.is_effective_admin() {
            return Ok(None);
        }
        let stored = |v: &Value| {
            Filter::from_json(v)
                .map_err(|e| ApiError::internal(format!("stored permission filter: {e}")))
        };
        let policy = self.auth.policy().snapshot();
        let mut branches = vec![
            Filter::from_json(&json!({ (STATUS): PUBLISHED }))?,
            // Only flex rows can lack a status (written before the workflow
            // was turned on): they have always been visible.
            Filter::from_json(&json!({ (STATUS): { "_null": true } }))?,
        ];
        for action in [Action::Create, Action::Update, Action::Publish] {
            if let Some(p) = policy.resolve(who, &def.name, action) {
                match p.filter {
                    None => return Ok(None),
                    Some(f) => branches.push(stored(&f)?),
                }
            }
        }
        let filter = Filter::Or(branches);
        Ok(if filter.is_empty() {
            None
        } else {
            Some(filter)
        })
    }

    // ------------------------------------------------- publish / unpublish

    /// Resolve the `publish` permission and check what only the workflow
    /// knows: that the collection has one, and that an agent's autonomy level
    /// reaches `publish`.
    fn prepare_workflow(
        &self,
        snapshot: Arc<SchemaSnapshot>,
        who: &Accountability,
        collection: &str,
        direct: bool,
    ) -> Result<Ctx, ApiError> {
        let cx = self.prepare_with(snapshot, who, collection, Action::Publish)?;
        let def = cx
            .snapshot
            .collection(collection)
            .ok_or_else(|| ApiError::Query(QueryError::UnknownCollection(collection.into())))?;
        if !def.has_workflow() {
            return Err(not_enabled(collection));
        }
        // A direct call is limited by the agent's autonomy level. A change
        // set is not: its own decision (level, or a person's approval) has
        // already answered whether this publish may happen.
        if direct
            && let Some(level) = who.autonomy
            && !level.allows(contentera_auth::AutonomyLevel::Publish)
        {
            return Err(ApiError::http(
                StatusCode::FORBIDDEN,
                "autonomy_too_low",
                format!(
                    "this agent's autonomy level is '{level}': publishing needs level 'publish'; propose a change set with a publish operation instead"
                ),
            ));
        }
        Ok(cx)
    }

    /// Check the direct publish permission and its row filter without changing the item.
    pub async fn check_publish(
        &self,
        who: &Accountability,
        collection: &str,
        id: Uuid,
    ) -> Result<(), ApiError> {
        let cx = self.prepare_workflow(self.schema.snapshot(), who, collection, true)?;
        if current_row(&cx, collection, &id.into()).await?.is_empty() {
            return Err(not_found_item());
        }
        Ok(())
    }

    /// Publish, unpublish or schedule the items `target` selects, as `who`.
    /// Returns the items that changed (as `who` may read them). Targeting one
    /// item that is already in the requested state returns it unchanged.
    pub async fn workflow(
        &self,
        who: &Accountability,
        collection: &str,
        target: Target,
        op: WorkflowOp,
    ) -> Result<Vec<Record>, ApiError> {
        let mut cx = self.prepare_workflow(self.schema.snapshot(), who, collection, true)?;
        if let Target::Filter(f) = &target {
            self.relate(who, &mut cx, collection, Some(f))?;
        }
        let one = match &target {
            Target::Id(id) => Some(id.clone()),
            _ => None,
        };
        let package = package(&cx, who, collection, step(target, op)?, None);
        let rows = self
            .save(&cx.snapshot, &cx.backend, who, package)
            .await?
            .rows;
        match one {
            // Nothing changed. For one item that is idempotence, not an
            // error: return it if the caller may see it.
            Some(id) if rows.is_empty() => current_row(&cx, collection, &id).await,
            _ => Ok(rows),
        }
    }

    /// [`workflow`](Self::workflow) on a transaction owned by the caller
    /// (change sets), compiled against `snapshot`. Returns only the items
    /// that really changed.
    #[allow(clippy::too_many_arguments)]
    pub async fn workflow_in(
        &self,
        conn: &mut PgConnection,
        stores: &dyn Stores,
        snapshot: Arc<SchemaSnapshot>,
        who: &Accountability,
        collection: &str,
        target: Target,
        op: WorkflowOp,
        change_set: Option<Uuid>,
    ) -> Result<Vec<Record>, ApiError> {
        let mut cx = self.prepare_workflow(snapshot, who, collection, false)?;
        if let Target::Filter(f) = &target {
            self.relate(who, &mut cx, collection, Some(f))?;
        }
        // Flex and hybrid items on the run's flex side (ADR-023).
        self.in_change_set(&mut cx, collection, stores).await?;
        let package = package(&cx, who, collection, step(target, op)?, change_set);
        Ok(self.save_in(conn, &cx, who, package).await?.rows)
    }

    // ---------------------------------------------------------- scheduler

    /// One scheduler pass: publish the drafts whose `publish_at` is due and
    /// unpublish the published items whose `unpublish_at` is due, as of
    /// `as_of` (the real clock in the server; tests pass their own).
    ///
    /// Safe to run on every node at once without a leader: due items are
    /// claimed with `SELECT ... FOR UPDATE SKIP LOCKED` in the transaction
    /// that changes them, so a node that finds an item locked by another one
    /// skips it, and an item that was already handled no longer matches. Each
    /// item is therefore published exactly once, and its activity entry and
    /// revision (actor `system`) commit with the change. The items of a flex
    /// collection are found on the flex side and locked there by the
    /// transition, which skips what another node already changed. At most
    /// `batch` items are claimed per transaction.
    pub async fn run_scheduled(
        &self,
        as_of: DateTime<Utc>,
        batch: u32,
    ) -> Result<ScheduleRun, ApiError> {
        let batch = batch.clamp(1, MAX_SCHEDULE_BATCH);
        let snapshot = self.schema.snapshot();
        let mut run = ScheduleRun::default();
        for def in snapshot.collections.values().filter(|c| c.has_workflow()) {
            for publish in [true, false] {
                loop {
                    let applied = self
                        .apply_due(&snapshot, &def.name, def.is_flex(), publish, as_of, batch)
                        .await;
                    let n = match applied {
                        // The next pass gets to it; the other collections
                        // do not wait for the flex database.
                        Err(ApiError::Http {
                            code: "flex_unavailable",
                            ..
                        }) => {
                            tracing::warn!(collection = %def.name, "schedule postponed: the flex database is unavailable");
                            0
                        }
                        other => other?,
                    };
                    if publish {
                        run.published += n;
                    } else {
                        run.unpublished += n;
                    }
                    if n < u64::from(batch) {
                        break;
                    }
                }
            }
        }
        Ok(run)
    }

    /// Publish (or unpublish) up to `batch` due items of one collection, as
    /// the system. Returns how many changed.
    async fn apply_due(
        &self,
        snapshot: &Arc<SchemaSnapshot>,
        collection: &str,
        flex: bool,
        publish: bool,
        as_of: DateTime<Utc>,
        batch: u32,
    ) -> Result<u64, ApiError> {
        let backend = self.backend(snapshot, collection)?;
        let mut vars = VarContext::anonymous();
        vars.now = as_of;
        let write = if flex {
            // The due items are read from the flex side, then locked and
            // checked again by the save.
            let due = due_in_flex(&backend, snapshot, collection, publish, &vars, batch).await?;
            if due.is_empty() {
                return Ok(0);
            }
            let target = keys(&due);
            if publish {
                Write::Publish {
                    target,
                    expected: None,
                }
            } else {
                Write::Unpublish {
                    target,
                    archive: false,
                }
            }
        } else if publish {
            Write::PublishDue { limit: batch }
        } else {
            Write::UnpublishDue { limit: batch }
        };
        let package = SavePackage {
            collection: collection.to_string(),
            write,
            scope: Scope::unrestricted(),
            vars,
            references: Vec::new(),
            validation: None,
            by: Author {
                actor: Actor::system(),
                ip: None,
                change_set: None,
            },
            claim: None,
        };
        let who = Accountability::anonymous();
        let saved = self.save(snapshot, &backend, &who, package).await?;
        Ok(saved.rows.len() as u64)
    }
}

/// The items of a flex collection whose schedule is due at `vars.now`.
async fn due_in_flex(
    backend: &Backend,
    snapshot: &SchemaSnapshot,
    collection: &str,
    publish: bool,
    vars: &VarContext,
    batch: u32,
) -> Result<Vec<Uuid>, ApiError> {
    let at = vars.now.to_rfc3339_opts(SecondsFormat::Micros, true);
    let (due, status) = if publish {
        (PUBLISH_AT, json!([DRAFT, PUBLISHED]))
    } else {
        (UNPUBLISH_AT, json!([PUBLISHED]))
    };
    let filter = json!({ (due): { "_lte": at }, (STATUS): { "_in": status } });
    let mut op = ReadOp::new(collection);
    op.fields = Some(vec![FieldSelector::field("id")]);
    op.filter = Some(Filter::from_json(&filter)?);
    op.sort = vec![SortSpec::asc(due)];
    op.limit = batch;
    let found = backend
        .read(snapshot, op, Scope::unrestricted(), vars.clone())
        .await?;
    Ok(ids_of(&found.rows))
}

/// `op` on `target`, checked: a pending version is expected of one item only,
/// and schedule times are RFC 3339 and lie in the future.
fn step(target: Target, op: WorkflowOp) -> Result<Write, ApiError> {
    Ok(match op {
        WorkflowOp::Publish {
            expected_draft_version: expected,
        } => {
            if expected.is_some() && !matches!(target, Target::Id(_)) {
                return Err(ApiError::invalid_operation(
                    "expected_draft_version applies to publishing one item",
                ));
            }
            Write::Publish { target, expected }
        }
        WorkflowOp::Unpublish { archive } => Write::Unpublish { target, archive },
        WorkflowOp::Schedule {
            publish_at,
            unpublish_at,
        } => {
            if publish_at.is_none() && unpublish_at.is_none() {
                return Err(ApiError::invalid_operation(
                    "nothing to schedule: give publish_at and/or unpublish_at (null clears one)",
                ));
            }
            let mut patch = Record::new();
            for (field, v) in [(PUBLISH_AT, publish_at), (UNPUBLISH_AT, unpublish_at)] {
                let at = match v {
                    None => continue,
                    Some(None) => Value::Null,
                    Some(Some(t)) => {
                        let at = parse_future(field, &t)?;
                        json!(at.to_rfc3339_opts(SecondsFormat::Micros, true))
                    }
                };
                patch.insert(field.into(), at);
            }
            Write::Schedule { target, patch }
        }
    })
}

fn parse_future(field: &str, raw: &str) -> Result<DateTime<Utc>, ApiError> {
    let at = DateTime::parse_from_rfc3339(raw)
        .map_err(|_| {
            ApiError::invalid_value(
                field,
                format!("{field} must be an RFC 3339 timestamp, for example 2027-01-31T09:00:00Z"),
            )
        })?
        .with_timezone(&Utc);
    if at <= Utc::now() {
        return Err(ApiError::invalid_value(
            field,
            format!("{field} must lie in the future"),
        ));
    }
    Ok(at)
}

/// The item as the caller may see it, for an idempotent no-op.
async fn current_row(cx: &Ctx, collection: &str, id: &ItemKey) -> Result<Vec<Record>, ApiError> {
    let mut op = ReadOp::new(collection);
    op.filter = Some(Filter::from_json(&json!({ "id": id }))?);
    op.limit = 1;
    let found = cx
        .backend
        .read(&cx.snapshot, op, cx.scope.clone(), cx.vars.clone())
        .await?;
    Ok(found.rows)
}
