//! Content versions at the enforcement point (ADR-017).
//!
//! For a collection with the `draft_publish` workflow, an `update` of a
//! **published** item is saved as its pending version, which only editors
//! see. How that is saved, published and discarded is Database Connect's
//! ([`contentera_connect`]); who may see and discard it is decided here.

use contentera_audit::versions;

use super::*;
use crate::audit::audit_error;

pub(super) fn version_conflict(expected: i64, current: i64) -> ApiError {
    let what = if current == 0 {
        "there is no pending version now".to_string()
    } else {
        format!("the pending version is {current}")
    };
    ApiError::http(
        StatusCode::CONFLICT,
        "version_conflict",
        format!(
            "you expected pending version {expected} but {what}: it was saved, published or discarded by someone else; reload the item and try again"
        ),
    )
    .with_details(json!({ "expected": expected, "current": current }))
}

pub(super) fn draft_invalid(collection: &str, id: Uuid, e: &QueryError) -> ApiError {
    ApiError::http(
        StatusCode::UNPROCESSABLE_ENTITY,
        "draft_invalid",
        format!(
            "the pending version of {collection}/{id} cannot be applied: {e}; save a corrected version, or discard it"
        ),
    )
    .with_details(json!({ "item": id, "cause": e.code() }))
}

impl Enforcer {
    // ------------------------------------------------------- permissions

    /// The rows an editor may reach: the union of the row filters of the
    /// caller's `update` and `publish` permissions on `collection` (`None`: no
    /// restriction). Fails when the caller holds neither. Reading, discarding
    /// and describing a pending version need one of the two.
    pub(super) fn editor_filter(
        &self,
        who: &Accountability,
        collection: &str,
    ) -> Result<Option<Filter>, ApiError> {
        if who.is_effective_admin() {
            return Ok(None);
        }
        let policy = self.auth.policy().snapshot();
        let mut branches = Vec::new();
        for action in [Action::Update, Action::Publish] {
            if let Some(p) = policy.resolve(who, collection, action) {
                match p.filter {
                    None => return Ok(None),
                    Some(f) => branches.push(Filter::from_json(&f).map_err(|e| {
                        ApiError::internal(format!("stored permission filter: {e}"))
                    })?),
                }
            }
        }
        if branches.is_empty() {
            return Err(if who.is_anonymous() {
                ApiError::Unauthenticated
            } else {
                ApiError::forbidden(format!(
                    "pending versions of '{collection}' are visible to those who may update or publish its items"
                ))
            });
        }
        Ok(Some(Filter::Or(branches)))
    }

    /// Whether the caller may see and discard pending versions of
    /// `collection` at all (holds `update` or `publish` on it).
    pub fn authorize_editor(&self, who: &Accountability, collection: &str) -> Result<(), ApiError> {
        self.editor_filter(who, collection).map(|_| ())
    }

    /// Context for operations on pending versions: the caller's `update`
    /// permission (or `publish`) with the union row filter.
    fn editor_ctx(
        &self,
        snapshot: Arc<SchemaSnapshot>,
        who: &Accountability,
        collection: &str,
    ) -> Result<Ctx, ApiError> {
        let mut cx = match self.prepare_with(snapshot.clone(), who, collection, Action::Update) {
            Ok(c) => c,
            Err(first) => self
                .prepare_with(snapshot, who, collection, Action::Publish)
                .map_err(|_| first)?,
        };
        check_versioned(&cx, collection)?;
        cx.scope.filter = self.editor_filter(who, collection)?;
        Ok(cx)
    }

    // ------------------------------------------------------------- reads

    /// Make a read an editor's read of drafts: limited to the rows the
    /// caller may update or publish.
    pub(super) fn restrict_to_editors(
        &self,
        cx: &mut Ctx,
        who: &Accountability,
        collection: &str,
    ) -> Result<(), ApiError> {
        check_versioned(cx, collection)?;
        if let Some(f) = self.editor_filter(who, collection)? {
            cx.scope.filter = Some(match cx.scope.filter.take() {
                Some(s) => Filter::And(vec![s, f]),
                None => f,
            });
        }
        Ok(())
    }

    /// Put the pending versions over the published rows just read.
    pub(super) async fn overlay_drafts(
        &self,
        collection: &str,
        rows: &mut [Record],
    ) -> Result<(), ApiError> {
        let ids: Vec<Uuid> = rows
            .iter()
            .filter_map(|r| r.get("id").and_then(Value::as_str))
            .filter_map(|s| Uuid::parse_str(s).ok())
            .collect();
        if ids.is_empty() {
            return Ok(());
        }
        let drafts = self
            .connect
            .pending(collection, &ids)
            .await
            .map_err(audit_error)?;
        for r in rows {
            let draft = r
                .get("id")
                .and_then(Value::as_str)
                .and_then(|s| Uuid::parse_str(s).ok())
                .and_then(|id| drafts.get(&id));
            if let Some(d) = draft {
                versions::overlay(r, d);
            }
        }
        Ok(())
    }

    /// What is pending on one item: the version token, who saved it and when,
    /// and which fields it changes (those the caller may read). `404` when
    /// the item has no pending version, is not visible to the caller, or the
    /// caller may neither update nor publish it.
    pub async fn draft_info(
        &self,
        who: &Accountability,
        collection: &str,
        id: Uuid,
    ) -> Result<Record, ApiError> {
        // Same visibility as reading the draft.
        self.get_version(who, collection, id, Some(vec![]), ItemVersion::Draft)
            .await?;
        let readable = self.readable_fields(who, collection)?;
        let draft = self
            .connect
            .pending(collection, &[id])
            .await
            .map_err(audit_error)?
            .remove(&id)
            .ok_or_else(|| {
                ApiError::http(
                    StatusCode::NOT_FOUND,
                    "not_found",
                    "this item has no pending draft version",
                )
            })?;
        let mut changed: Vec<&String> = draft
            .patch
            .keys()
            .filter(|k| readable.as_ref().is_none_or(|r| r.contains(k)))
            .collect();
        changed.sort();
        let at = |t: chrono::DateTime<chrono::Utc>| {
            Value::String(t.to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
        };
        let mut out = Record::new();
        out.insert("id".into(), json!(id.to_string()));
        out.insert("version".into(), json!(draft.version));
        out.insert("created_at".into(), at(draft.created_at));
        out.insert("updated_at".into(), at(draft.updated_at));
        out.insert("created_by".into(), json!(draft.created_by.id.to_string()));
        out.insert("updated_by".into(), json!(draft.updated_by.id.to_string()));
        out.insert("changed_fields".into(), json!(changed));
        Ok(out)
    }

    // ------------------------------------------------------------ writes

    /// Discard the pending version of one item: the published item stays as
    /// it is. Needs `update` or `publish` on the item. Idempotent: an item
    /// without a pending version is returned as it is (unless
    /// `expected_draft_version` says otherwise). Returns the published item.
    pub async fn discard_draft(
        &self,
        who: &Accountability,
        collection: &str,
        id: Uuid,
        expected: Option<i64>,
    ) -> Result<Record, ApiError> {
        let cx = self.editor_ctx(self.schema.snapshot(), who, collection)?;
        let write = Write::Discard {
            key: id.into(),
            expected,
        };
        let package = package(&cx, who, collection, write, None);
        self.save(&cx.snapshot, &cx.backend, who, package).await?;
        // The published item, as the caller may read it.
        self.get(who, collection, id, None).await
    }

    /// [`discard_draft`](Self::discard_draft) on a change set's transaction,
    /// compiled against `snapshot`. Returns whether a pending version was
    /// discarded.
    #[allow(clippy::too_many_arguments)]
    pub async fn discard_draft_in(
        &self,
        conn: &mut PgConnection,
        stores: &dyn Stores,
        snapshot: Arc<SchemaSnapshot>,
        who: &Accountability,
        collection: &str,
        id: Uuid,
        change_set: Option<Uuid>,
    ) -> Result<bool, ApiError> {
        let mut cx = self.editor_ctx(snapshot, who, collection)?;
        self.in_change_set(&mut cx, collection, stores).await?;
        let write = Write::Discard {
            key: id.into(),
            expected: None,
        };
        let package = package(&cx, who, collection, write, change_set);
        let saved = self.save_in(conn, &cx, who, package).await?;
        Ok(saved.draft_version.is_some())
    }
}

/// The error for asking for a draft version of a collection that has none.
fn check_versioned(cx: &Ctx, collection: &str) -> Result<(), ApiError> {
    let def = cx
        .snapshot
        .collection(collection)
        .ok_or_else(|| ApiError::Query(QueryError::UnknownCollection(collection.into())))?;
    if !def.has_workflow() {
        return Err(super::workflow::not_enabled(collection));
    }
    Ok(())
}
