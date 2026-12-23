//! Content versions (ADR-017) and the content workflow (ADR-013).
//!
//! In a collection with the `draft_publish` workflow an update of a
//! **published** item does not change the item. It is validated exactly like
//! an update (permission, types, unique constraints, row filter, validation)
//! and then stored as the item's pending version
//! ([`contentera_audit::versions`]). Publishing applies the pending version,
//! discarding deletes it, and unpublishing folds it into the item.
//!
//! Every save first locks the published rows, which puts everybody who works
//! on one item's draft in a line: requests, change sets and the scheduler of
//! any node.

use std::collections::HashMap;

use chrono::{DateTime, SecondsFormat};
use contentera_audit::{actions, versions};
use contentera_query::{ItemKey, Operation, QueryError, Record, Scope, Target};
use contentera_schema::{
    CollectionDef,
    ident::quote_ident,
    workflow::{self as wf, DRAFT, PUBLISH_AT, PUBLISHED, PUBLISHED_AT, STATUS, UNPUBLISH_AT},
};
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use crate::{
    SaveError, Saved,
    activity::SYSTEM_FIELDS,
    save::{Entry, Run, overlay, touched, uuids_of},
};

type Result<T> = std::result::Result<T, SaveError>;

/// The savepoint a draft is validated in (and rolled back to).
const DRY_RUN: &str = "contentera_draft_dry_run";

#[derive(Debug, Clone, Copy)]
pub(crate) enum Step {
    Publish,
    Unpublish { archive: bool },
}

fn targets(ids: &[Uuid]) -> Target {
    Target::Ids(ids.iter().copied().map(ItemKey::Uuid).collect())
}

fn strings(ids: &[Uuid]) -> Vec<String> {
    ids.iter().map(Uuid::to_string).collect()
}

fn expect(expected: Option<i64>, current: i64) -> Result<()> {
    match expected {
        Some(expected) if expected != current => {
            Err(SaveError::VersionConflict { expected, current })
        }
        _ => Ok(()),
    }
}

impl Run<'_> {
    /// A write of a collection with a workflow: updates of published items
    /// become pending versions, deletes also remove the pending version.
    pub async fn versioned(&mut self, op: &Operation, expected: Option<i64>) -> Result<Saved> {
        let u = match op {
            Operation::Update(u) => u,
            Operation::Delete(_) => {
                let out = self.items(op.clone()).await?;
                let ids = uuids_of(&out.rows)?;
                versions::delete_drafts(self.conn, &self.def.name, &ids).await?;
                return Ok(out.into());
            }
            _ => return Ok(self.items(op.clone()).await?.into()),
        };
        if expected.is_some() && !matches!(u.target, Target::Id(_)) {
            return Err(QueryError::InvalidOperation(
                "expected_draft_version applies to one item".into(),
            )
            .into());
        }
        let ids = self.select(&u.target).await?;
        if ids.is_empty() {
            return Ok(Saved::default());
        }
        let (published, others): (Vec<_>, Vec<_>) = self
            .store
            .lock(self.conn, self.def, &ids)
            .await?
            .into_iter()
            .partition(|(_, status)| status == PUBLISHED);
        let ids = |list: Vec<(Uuid, String)>| list.into_iter().map(|(id, _)| id).collect();
        let (published, others): (Vec<Uuid>, Vec<Uuid>) = (ids(published), ids(others));
        let mut saved = Saved::default();
        if !others.is_empty() {
            let op = self.update(targets(&others), u.patch.clone());
            saved = self.items(op).await?.into();
        }
        if published.is_empty() {
            expect(expected, 0)?;
        } else {
            let drafted = self.save_drafts(&published, &u.patch, expected).await?;
            saved.rows.extend(drafted.rows);
            saved.draft_version = drafted.draft_version;
        }
        Ok(saved)
    }

    /// Save `patch` as the pending version of the published items `ids`.
    ///
    /// The patch is first run as a real update inside a savepoint, with the
    /// caller's permission, so it is refused exactly as an update would be.
    /// The values it produced are what is stored; then the savepoint is
    /// rolled back and the published rows stay as they were.
    async fn save_drafts(
        &mut self,
        ids: &[Uuid],
        patch: &Record,
        expected: Option<i64>,
    ) -> Result<Saved> {
        let existing = self.pending(ids).await?;
        let first = ids.first().and_then(|id| existing.get(id));
        expect(expected, first.map_or(0, |d| d.version))?;
        let pre = self.full(ids).await?;

        let op = self.update(targets(ids), patch.clone());
        let touched = touched(&op, &self.p.scope);
        self.savepoint("SAVEPOINT").await?;
        let dry = self.dry_run(op).await;
        self.savepoint("ROLLBACK TO SAVEPOINT").await?;
        self.savepoint("RELEASE SAVEPOINT").await?;
        let (mut rows, after) = dry?;

        let mut note = self.note(actions::ITEM_DRAFT, touched.clone());
        let mut saved = Vec::new();
        let mut full = HashMap::new();
        let mut last_version = None;
        for (id, row) in uuids_of(&rows)?.into_iter().zip(&mut rows) {
            let key = id.to_string();
            let (Some(live), Some(written)) = (pre.get(&key), after.get(&key)) else {
                continue;
            };
            let earlier = existing
                .get(&id)
                .map(|d| d.patch.clone())
                .unwrap_or_default();
            // What this save changes, as the values the update produced.
            let mut merged = earlier.clone();
            for k in &touched {
                if let Some(v) = written.get(k) {
                    merged.insert(k.clone(), v.clone());
                }
            }
            let by = self.p.by.actor;
            let version = versions::save_draft(self.conn, &self.def.name, id, &merged, by).await?;
            last_version = Some(version);
            // The item as it was (live, or with the earlier draft) and as it
            // is now, for the revision.
            let with = |patch: &Record| {
                let mut r = live.clone();
                overlay(&mut r, patch);
                if let Some(u) = written.get("updated_at") {
                    r.insert("updated_at".into(), u.clone());
                }
                r
            };
            note.before.insert(key.clone(), with(&earlier));
            note.extra
                .insert(key.clone(), json!({ "draft_version": version }));
            full.insert(key, with(&merged));
            // The returned row: the update's result plus the fields of an
            // earlier draft that this save did not touch.
            let mut untouched = earlier;
            untouched.retain(|k, _| !touched.contains(k));
            overlay(row, &untouched);
            if let Some(u) = written.get("updated_at")
                && row.contains_key("updated_at")
            {
                row.insert("updated_at".into(), u.clone());
            }
            saved.push(id);
        }
        if !saved.is_empty() {
            self.entries.push(Entry {
                note,
                keys: strings(&saved),
                full,
            });
        }
        Ok(Saved {
            rows,
            draft_version: last_version.filter(|_| ids.len() == 1),
        })
    }

    async fn dry_run(&mut self, op: Operation) -> Result<(Vec<Record>, HashMap<String, Record>)> {
        let out = self.checked(op).await?;
        let after = self.full(&uuids_of(&out.rows)?).await?;
        Ok((out.rows, after))
    }

    async fn savepoint(&mut self, what: &str) -> Result<()> {
        let sql = format!("{what} {DRY_RUN}");
        Ok(self.store.savepoint(self.conn, &sql).await?)
    }

    /// Delete the pending version of one item, which stays as published. An
    /// item without one is left alone.
    pub async fn discard(&mut self, key: &ItemKey, expected: Option<i64>) -> Result<Saved> {
        let ids = self.select(&Target::Id(key.clone())).await?;
        let Some(id) = ids.first() else {
            return Err(SaveError::NotFound);
        };
        self.store.lock(self.conn, self.def, &ids).await?;
        let draft = self.pending(&ids).await?.remove(id);
        expect(expected, draft.as_ref().map_or(0, |d| d.version))?;
        let Some(draft) = draft else {
            return Ok(Saved::default());
        };
        let mut full = self.full(&ids).await?;
        let key = id.to_string();
        let live = full
            .get(&key)
            .ok_or_else(|| SaveError::Internal("locked row vanished".into()))?;
        let mut before = live.clone();
        overlay(&mut before, &draft.patch);
        // A publication scheduled for the draft goes with it.
        let unschedule = live.get(STATUS).and_then(Value::as_str) == Some(PUBLISHED)
            && live.get(PUBLISH_AT).is_some_and(|v| !v.is_null());
        versions::delete_drafts(self.conn, &self.def.name, &ids).await?;
        let mut touched = Vec::new();
        if unschedule {
            let patch = Record::from_iter([(PUBLISH_AT.to_string(), Value::Null)]);
            let op = self.update(targets(&ids), patch);
            self.op(op, Scope::unrestricted()).await?;
            full = self.full(&ids).await?;
            touched.push(PUBLISH_AT.to_string());
        }
        let mut note = self.note(actions::ITEM_DRAFT_DISCARD, touched);
        note.before.insert(key.clone(), before);
        note.extra
            .insert(key.clone(), json!({ "draft_version": draft.version }));
        self.entries.push(Entry {
            note,
            keys: vec![key],
            full,
        });
        Ok(Saved {
            rows: Vec::new(),
            draft_version: Some(draft.version),
        })
    }

    /// Publish or unpublish the items `ids` and return those that changed.
    ///
    /// * **publish**: an item that is not published becomes published; a
    ///   published item with a pending version gets it applied (and
    ///   `published_at` moves to now); a published item without one is left
    ///   alone. A pending `publish_at` is consumed.
    /// * **unpublish**: a published item goes back to `draft` (or
    ///   `archived`) with its pending version folded in, so the latest edits
    ///   are not lost.
    ///
    /// The status is read after locking: an item that somebody else handled
    /// meanwhile is skipped.
    pub async fn transition(
        &mut self,
        ids: &[Uuid],
        step: Step,
        expected: Option<i64>,
    ) -> Result<Vec<Record>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let locked = self.store.lock(self.conn, self.def, ids).await?;
        let ids: Vec<Uuid> = locked.iter().map(|(id, _)| *id).collect();
        let drafts = self.pending(&ids).await?;
        if let [id] = ids.as_slice() {
            expect(expected, drafts.get(id).map_or(0, |d| d.version))?;
        }
        let changing = locked.iter().filter_map(|(id, status)| {
            let published = status == PUBLISHED;
            let applies = match step {
                Step::Publish => !published || drafts.contains_key(id),
                Step::Unpublish { .. } => published,
            };
            applies.then_some(*id)
        });
        let (folded, plain): (Vec<Uuid>, Vec<Uuid>) =
            changing.partition(|id| drafts.contains_key(id));
        // The published state before the change: the last revision of an item
        // with a pending version may be the save of that version.
        let pre = self.full(&folded).await?;

        let mut scope = self.p.scope.clone();
        let mut status = Record::new();
        let action = match step {
            Step::Publish => {
                status.insert(STATUS.into(), json!(PUBLISHED));
                status.insert(PUBLISH_AT.into(), Value::Null);
                scope.presets.insert(PUBLISHED_AT.into(), json!("$NOW"));
                actions::ITEM_PUBLISH
            }
            Step::Unpublish { archive } => {
                let to = if archive { wf::ARCHIVED } else { DRAFT };
                status.insert(STATUS.into(), json!(to));
                status.insert(UNPUBLISH_AT.into(), Value::Null);
                actions::ITEM_UNPUBLISH
            }
        };
        let mut touched: Vec<String> = status.keys().chain(scope.presets.keys()).cloned().collect();

        let mut rows = Vec::new();
        if !plain.is_empty() {
            let op = self.update(targets(&plain), status.clone());
            rows = self.op(op, scope.clone()).await?.rows;
        }
        let mut applied = Vec::new();
        let mut note = self.note(action, Vec::new());
        for id in folded {
            let draft = &drafts[&id];
            let mut patch = writable(self.def, &draft.patch);
            touched.extend(patch.keys().cloned());
            patch.extend(status.clone());
            let op = self.update(Target::Id(id.into()), patch);
            let out = self.op(op, scope.clone()).await.map_err(|e| match e {
                QueryError::Database(_) | QueryError::Internal(_) => SaveError::Query(e),
                cause => SaveError::DraftInvalid { item: id, cause },
            })?;
            if out.rows.is_empty() {
                continue;
            }
            applied.push(id);
            let key = id.to_string();
            if let Some(row) = pre.get(&key) {
                note.before.insert(key.clone(), row.clone());
            }
            let extra = json!({ "draft_version": draft.version, "from_draft": true });
            note.extra.insert(key, extra);
            rows.extend(out.rows);
        }
        versions::delete_drafts(self.conn, &self.def.name, &applied).await?;
        if rows.is_empty() {
            return Ok(rows);
        }
        touched.sort();
        touched.dedup();
        note.touched = touched;
        let changed = uuids_of(&rows)?;
        let full = self.full(&changed).await?;
        self.entries.push(Entry {
            note,
            keys: strings(&changed),
            full,
        });
        Ok(rows)
    }

    /// Set or clear the schedule of the items `target` selects.
    pub async fn schedule(&mut self, target: &Target, patch: &Record) -> Result<Vec<Record>> {
        let op = self.update(target.clone(), patch.clone());
        let touched = touched(&op, &self.p.scope);
        let rows = self.op(op, self.p.scope.clone()).await?.rows;
        if rows.is_empty() {
            return Ok(rows);
        }
        let ids = uuids_of(&rows)?;
        let full = self.full(&ids).await?;
        let drafts = self.pending(&ids).await?;
        for id in &ids {
            if let Some(row) = full.get(&id.to_string()) {
                check_schedule(row, drafts.contains_key(id))?;
            }
        }
        self.entries.push(Entry {
            note: self.note(actions::ITEM_SCHEDULE, touched),
            keys: strings(&ids),
            full,
        });
        Ok(rows)
    }

    /// Lock up to `limit` items whose schedule is due at `$NOW`. Items that
    /// another node has locked are skipped, so every node may call this at
    /// once. Due for publishing are drafts, and published items with a
    /// pending version.
    pub async fn claim(&mut self, publish: bool, limit: u32) -> Result<Vec<Uuid>> {
        // Identifiers come from the validated registry, values are bound.
        let (due, status) = if publish {
            let or_pending = format!(
                "(t.{s} = '{DRAFT}' OR (t.{s} = '{PUBLISHED}' AND EXISTS ( \
                    SELECT 1 FROM ochna_item_drafts v \
                    WHERE v.collection = $3 AND v.item_key = t.\"id\")))",
                s = quote_ident(STATUS),
            );
            (PUBLISH_AT, or_pending)
        } else {
            let published = format!("t.{} = '{PUBLISHED}'", quote_ident(STATUS));
            (
                UNPUBLISH_AT,
                format!("{published} AND $3::text IS NOT NULL"),
            )
        };
        let sql = format!(
            "SELECT t.\"id\" FROM {t} t WHERE t.{due} <= $1::timestamptz AND {status} \
             ORDER BY t.{due}, t.\"id\" LIMIT $2 FOR UPDATE OF t SKIP LOCKED",
            t = quote_ident(&self.def.table_name()),
            due = quote_ident(due),
        );
        let now = self.p.vars.now;
        Ok(sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(now.to_rfc3339_opts(SecondsFormat::Micros, true))
            .bind(i64::from(limit))
            .bind(&self.def.name)
            .fetch_all(&mut *self.conn)
            .await?)
    }
}

/// A pending version's patch without what cannot be written any more: dropped
/// fields, the managed workflow fields and system columns.
fn writable(def: &CollectionDef, patch: &Record) -> Record {
    let mut patch = patch.clone();
    patch.retain(|k, _| {
        def.field(k).is_some() && !wf::is_managed(k) && !SYSTEM_FIELDS.contains(&k.as_str())
    });
    patch
}

/// A schedule has to fit the item's status and be in order.
fn check_schedule(row: &Record, has_draft: bool) -> Result<()> {
    let at = |f: &str| {
        row.get(f)
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
    };
    let (publish_at, unpublish_at) = (at(PUBLISH_AT), at(UNPUBLISH_AT));
    let published = row.get(STATUS).and_then(Value::as_str) == Some(PUBLISHED);
    if publish_at.is_some() && published && !has_draft {
        return Err(SaveError::NothingToPublish);
    }
    match (publish_at, unpublish_at) {
        (Some(p), Some(u)) if u <= p => Err(SaveError::ScheduleOrder),
        _ => Ok(()),
    }
}
