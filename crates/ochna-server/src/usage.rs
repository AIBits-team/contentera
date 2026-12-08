//! Which fields reads filter and sort by, and the index suggestions that
//! follow from it (`GET /schema/index-suggestions`).
//!
//! The enforcement point counts, per typed collection and field, how often a
//! read filtered by it (the caller's filter and the permission's row filter)
//! or sorted by it. The counters live in memory of this node and start from
//! zero when the node starts: they are a hint about the live workload, not a
//! history. A suggestion is only made for a field that has no index yet, on a
//! collection that is big enough for an index to matter; applying it is an
//! ordinary schema change (`indexed: true`), which the planner classifies as
//! `rewrite`, so it needs `confirm`.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::SystemTime,
};

use ochna_query::{Filter, SortSpec};
use ochna_schema::{FieldType, SchemaSnapshot};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;

/// Fields tracked at most (a bound on memory, whatever the schema looks like).
const MAX_TRACKED: usize = 20_000;

#[derive(Default)]
struct Counts {
    filter: u64,
    sort: u64,
}

/// Shared by all clones of the enforcement point.
#[derive(Clone)]
pub struct UsageTracker {
    since: SystemTime,
    inner: Arc<Mutex<HashMap<(String, String), Counts>>>,
}

impl Default for UsageTracker {
    fn default() -> Self {
        UsageTracker {
            since: SystemTime::now(),
            inner: Arc::default(),
        }
    }
}

/// The tracker of this process. Enforcement points are built per request, so
/// they all share this one (the counters are per node, as documented).
static GLOBAL: std::sync::OnceLock<UsageTracker> = std::sync::OnceLock::new();

fn filter_fields<'a>(f: &'a Filter, out: &mut Vec<&'a str>) {
    match f {
        Filter::And(v) | Filter::Or(v) => v.iter().for_each(|f| filter_fields(f, out)),
        Filter::Not(f) => filter_fields(f, out),
        Filter::Cond(c) => out.push(&c.field),
    }
}

impl UsageTracker {
    /// The process-wide tracker.
    pub fn global() -> UsageTracker {
        GLOBAL.get_or_init(UsageTracker::default).clone()
    }

    /// Count one read of `collection`.
    pub fn record(&self, collection: &str, filters: [Option<&Filter>; 2], sort: &[SortSpec]) {
        let mut fields: Vec<&str> = Vec::new();
        for f in filters.into_iter().flatten() {
            filter_fields(f, &mut fields);
        }
        fields.sort_unstable();
        fields.dedup();
        if fields.is_empty() && sort.is_empty() {
            return;
        }
        let Ok(mut map) = self.inner.lock() else {
            return;
        };
        for f in fields {
            if let Some(c) = Self::slot(&mut map, collection, f) {
                c.filter += 1;
            }
        }
        for s in sort {
            if let Some(c) = Self::slot(&mut map, collection, &s.field) {
                c.sort += 1;
            }
        }
    }

    fn slot<'m>(
        map: &'m mut HashMap<(String, String), Counts>,
        collection: &str,
        field: &str,
    ) -> Option<&'m mut Counts> {
        // `id` has its primary key; the other system columns cannot carry the
        // `indexed` flag, so they are not tracked.
        if matches!(field, "id" | "created_at" | "updated_at") {
            return None;
        }
        let key = (collection.to_string(), field.to_string());
        if !map.contains_key(&key) && map.len() >= MAX_TRACKED {
            return None;
        }
        Some(map.entry(key).or_default())
    }

    fn counts(&self, collection: &str, field: &str) -> (u64, u64) {
        self.inner
            .lock()
            .ok()
            .and_then(|m| {
                m.get(&(collection.to_string(), field.to_string()))
                    .map(|c| (c.filter, c.sort))
            })
            .unwrap_or((0, 0))
    }

    pub fn since_rfc3339(&self) -> String {
        let secs = self
            .since
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        crate::usage::rfc3339(secs)
    }

    /// Fields worth an index, most used first.
    pub async fn suggestions(
        &self,
        pool: &PgPool,
        snapshot: &SchemaSnapshot,
        min_uses: u64,
        min_rows: i64,
    ) -> Result<Vec<Suggestion>, sqlx::Error> {
        let mut out = Vec::new();
        for coll in snapshot.collections.values() {
            if coll.mode != ochna_schema::CollectionMode::Typed {
                continue;
            }
            let rows: i64 = sqlx::query_scalar(
                "SELECT COALESCE((SELECT n_live_tup FROM pg_stat_user_tables \
                                  WHERE relname = $1 ORDER BY n_live_tup DESC LIMIT 1), 0)",
            )
            .bind(coll.table_name())
            .fetch_one(pool)
            .await?;
            if rows < min_rows {
                continue;
            }
            for f in &coll.fields {
                if f.unique
                    || f.indexed
                    || matches!(f.field_type, FieldType::Text | FieldType::Json)
                {
                    continue;
                }
                let (filter_uses, sort_uses) = self.counts(&coll.name, &f.name);
                let relation = f.field_type == FieldType::Uuid
                    && f.name
                        .strip_suffix("_id")
                        .is_some_and(|t| snapshot.collection(t).is_some());
                let used = filter_uses + sort_uses >= min_uses;
                if !used && !relation {
                    continue;
                }
                let reason = match (used, relation) {
                    (true, true) => format!(
                        "filtered {filter_uses} and sorted {sort_uses} times, and a relation key (GraphQL loads related rows by it)"
                    ),
                    (true, false) => format!(
                        "filtered {filter_uses} and sorted {sort_uses} times on a collection of about {rows} rows"
                    ),
                    (false, _) => format!(
                        "a relation key: GraphQL relation fields load related rows by it, a full scan of about {rows} rows per request without an index"
                    ),
                };
                out.push(Suggestion {
                    collection: coll.name.clone(),
                    field: f.name.clone(),
                    filter_uses,
                    sort_uses,
                    rows_estimate: rows,
                    reason,
                    change: json!({
                        "method": "PATCH",
                        "path": format!("/schema/collections/{}/fields/{}", coll.name, f.name),
                        "body": { "indexed": true },
                        "note": "a rewrite-class change: send it without confirm to see the plan, then with \"confirm\": true; building the index blocks writes to the collection while it runs",
                    }),
                });
            }
        }
        out.sort_by(|a, b| {
            (b.filter_uses + b.sort_uses)
                .cmp(&(a.filter_uses + a.sort_uses))
                .then_with(|| a.collection.cmp(&b.collection))
                .then_with(|| a.field.cmp(&b.field))
        });
        Ok(out)
    }
}

#[derive(Debug, Serialize)]
pub struct Suggestion {
    pub collection: String,
    pub field: String,
    pub filter_uses: u64,
    pub sort_uses: u64,
    pub rows_estimate: i64,
    pub reason: String,
    pub change: Value,
}

/// `YYYY-MM-DDTHH:MM:SSZ` for a Unix time (no chrono feature needed).
pub(crate) fn rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_filter_and_sort_fields_once_per_read() {
        let t = UsageTracker::default();
        let f = Filter::from_json(&json!({"_and": [
            {"category": {"_eq": "a"}}, {"_or": [{"category": {"_eq": "b"}}, {"views": {"_gt": 1}}]},
            {"id": {"_eq": "x"}}
        ]}))
        .unwrap();
        t.record(
            "article",
            [Some(&f), None],
            &[SortSpec::desc("views"), SortSpec::asc("created_at")],
        );
        assert_eq!(t.counts("article", "category"), (1, 0));
        assert_eq!(t.counts("article", "views"), (1, 1));
        // primary key and system columns are not tracked
        assert_eq!(t.counts("article", "id"), (0, 0));
        assert_eq!(t.counts("article", "created_at"), (0, 0));
    }

    #[test]
    fn rfc3339_formats_known_instants() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_767_225_600), "2026-01-01T00:00:00Z");
    }
}
