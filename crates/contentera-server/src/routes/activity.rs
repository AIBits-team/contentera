//! The activity log and revisions (ADR-009): `GET /activity` and
//! `GET /revisions/{id}` for administrators, `GET /items/{collection}/{id}/revisions`
//! for anyone who may read the item.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::get,
};
use chrono::{DateTime, Utc};
use contentera_audit::{ActivityFilter, ActorKind, DEFAULT_PAGE, MAX_PAGE, Page, Revision};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{data, parse_uuid};
use crate::{
    audit::audit_error,
    error::ApiError,
    extract::{Admin, ApiQuery, Auth},
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/activity", get(list_activity))
        .route("/revisions/{id}", get(get_revision))
        .route("/items/{collection}/{id}/revisions", get(item_revisions))
}

fn read_error(e: contentera_connect::LogError) -> ApiError {
    match e {
        contentera_connect::LogError::Invalid(m) => ApiError::BadRequest(m),
        other => audit_error(other),
    }
}

/// `limit`, `offset` and `meta=total_count`, validated like `/items`.
fn page(limit: Option<i64>, offset: Option<i64>, meta: Option<&str>) -> Result<Page, ApiError> {
    let limit = limit.unwrap_or(DEFAULT_PAGE);
    if !(0..=MAX_PAGE).contains(&limit) {
        return Err(ApiError::http(
            StatusCode::BAD_REQUEST,
            "limit_exceeded",
            format!("limit must be between 0 and {MAX_PAGE}"),
        ));
    }
    let offset = offset.unwrap_or(0);
    if offset < 0 {
        return Err(ApiError::BadRequest("offset must not be negative".into()));
    }
    let mut total_count = false;
    for part in meta.unwrap_or("").split(',').map(str::trim) {
        match part {
            "" => {}
            "total_count" | "*" => total_count = true,
            other => {
                return Err(ApiError::BadRequest(format!(
                    "unknown meta value '{other}' (expected total_count)"
                )));
            }
        }
    }
    Ok(Page {
        limit,
        offset,
        total_count,
    })
}

fn envelope<T: serde::Serialize>(rows: T, total: Option<i64>) -> Json<Value> {
    let mut body = json!({ "data": rows });
    if let Some(n) = total {
        body["meta"] = json!({ "total_count": n });
    }
    Json(body)
}

pub(super) fn timestamp(raw: &str, what: &str) -> Result<DateTime<Utc>, ApiError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|t| t.with_timezone(&Utc))
        .map_err(|_| ApiError::invalid_value(what, format!("{what} must be an RFC 3339 timestamp")))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActivityQuery {
    collection: Option<String>,
    item: Option<String>,
    actor: Option<String>,
    actor_kind: Option<String>,
    action: Option<String>,
    change_set: Option<String>,
    since: Option<String>,
    until: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
    meta: Option<String>,
}

async fn list_activity(
    _a: Admin,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<ActivityQuery>,
) -> Result<Json<Value>, ApiError> {
    let filter = ActivityFilter {
        collection: q.collection,
        item_key: q.item,
        actor_id: q
            .actor
            .as_deref()
            .map(|a| parse_uuid(a, "actor"))
            .transpose()?,
        actor_kind: q
            .actor_kind
            .as_deref()
            .map(|k| {
                ActorKind::parse(k).ok_or_else(|| {
                    ApiError::invalid_value(
                        "actor_kind",
                        "actor_kind must be one of user, agent, token, anonymous, system",
                    )
                })
            })
            .transpose()?,
        action: q.action,
        change_set_id: q
            .change_set
            .as_deref()
            .map(|c| parse_uuid(c, "change set"))
            .transpose()?,
        since: q
            .since
            .as_deref()
            .map(|t| timestamp(t, "since"))
            .transpose()?,
        until: q
            .until
            .as_deref()
            .map(|t| timestamp(t, "until"))
            .transpose()?,
    };
    let page = page(q.limit, q.offset, q.meta.as_deref())?;
    let (rows, total) = st
        .audit
        .list_activity(&filter, page)
        .await
        .map_err(read_error)?;
    Ok(envelope(rows, total))
}

async fn get_revision(
    _a: Admin,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let id: i64 = id
        .parse()
        .map_err(|_| ApiError::invalid_value("id", "revision id must be an integer"))?;
    let rev = st
        .audit
        .get_revision(id)
        .await
        .map_err(read_error)?
        .ok_or_else(|| ApiError::not_found("revision not found"))?;
    Ok(data(rev))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RevisionsQuery {
    #[serde(default)]
    summary: bool,
    limit: Option<i64>,
    offset: Option<i64>,
    meta: Option<String>,
}

/// Revisions of one item. Administrators see every revision in full, also of
/// deleted items. Anyone else needs read permission on the item as it is now
/// (so the item must exist and be visible to them) and sees only the fields
/// that permission lets them read. What the item was while it was not
/// published, and its draft versions, are shown to its editors only: having
/// been published since does not make that content public.
async fn item_revisions(
    Auth(who): Auth,
    State(st): State<AppState>,
    Path((collection, id)): Path<(String, String)>,
    ApiQuery(q): ApiQuery<RevisionsQuery>,
) -> Result<Json<Value>, ApiError> {
    let id: Uuid = parse_uuid(&id, "item")?;
    let page = page(q.limit, q.offset, q.meta.as_deref())?;
    let readable: Option<Vec<String>> = if who.admin && !who.is_anonymous() {
        if !st.schema.snapshot().collections.contains_key(&collection) {
            // Revisions of a dropped collection stay readable through
            // /activity and /revisions/{id}.
            let (rows, _) = st
                .audit
                .list_revisions(
                    &collection,
                    &id.to_string(),
                    Page {
                        limit: 1,
                        offset: 0,
                        total_count: false,
                    },
                )
                .await
                .map_err(read_error)?;
            if rows.is_empty() {
                return Err(ApiError::not_found(format!(
                    "collection '{collection}' does not exist"
                )));
            }
        }
        None
    } else {
        // 401/403/404 exactly as GET /items/{collection}/{id} would answer.
        let row = st.enforcer().get(&who, &collection, id, None).await?;
        Some(row.keys().cloned().collect())
    };
    let (mut rows, total) = st
        .audit
        .list_revisions(&collection, &id.to_string(), page)
        .await
        .map_err(read_error)?;
    if q.summary {
        let summaries: Vec<_> = rows
            .iter()
            .map(|r| {
                json!({
                    "id": r.id, "at": r.at, "action": r.action,
                })
            })
            .collect();
        return Ok(envelope(summaries, total));
    }
    if let Some(keys) = &readable {
        let workflow = st
            .schema
            .snapshot()
            .collection(&collection)
            .is_some_and(|c| c.has_workflow());
        let is_unpublished = |r: &Revision| unpublished(r, workflow);
        let can_read_draft = if rows.iter().any(is_unpublished) {
            match st
                .enforcer()
                .get_version(
                    &who,
                    &collection,
                    id,
                    Some(vec![]),
                    contentera_query::ItemVersion::Draft,
                )
                .await
            {
                Ok(_) => true,
                Err(
                    ApiError::Unauthenticated
                    | ApiError::Http {
                        code: "forbidden" | "not_found" | "workflow_not_enabled" | "not_supported",
                        ..
                    },
                ) => false,
                Err(e) => return Err(e),
            }
        } else {
            false
        };
        for r in &mut rows {
            if is_unpublished(r) && !can_read_draft {
                r.data = None;
                r.delta = None;
            } else {
                restrict(r, keys);
            }
        }
    }
    Ok(envelope(rows, total))
}

/// Whether the revision holds content that was not published: a draft version,
/// or, with a content `workflow`, the item in any other status. (An item
/// without a status is from before the workflow and has always been visible.)
fn unpublished(r: &Revision, workflow: bool) -> bool {
    if matches!(
        r.action.as_str(),
        contentera_audit::actions::ITEM_DRAFT | contentera_audit::actions::ITEM_DRAFT_DISCARD
    ) {
        return true;
    }
    let status = r.data.as_ref().and_then(|d| d["status"].as_str());
    workflow && status.is_some_and(|s| s != "published")
}

/// Keep only `keys` in the revision's data and delta.
fn restrict(r: &mut Revision, keys: &[String]) {
    let only = |v: &mut Option<Value>| {
        if let Some(Value::Object(m)) = v {
            let kept: Map<String, Value> = std::mem::take(m)
                .into_iter()
                .filter(|(k, _)| keys.contains(k))
                .collect();
            *m = kept;
        }
    };
    only(&mut r.data);
    only(&mut r.delta);
}

#[cfg(test)]
mod tests {
    use contentera_audit::Actor;

    use super::*;

    #[test]
    fn paging_rules() {
        let p = page(None, None, None).unwrap();
        assert_eq!((p.limit, p.offset, p.total_count), (DEFAULT_PAGE, 0, false));
        assert!(page(Some(MAX_PAGE + 1), None, None).is_err());
        assert!(page(Some(-1), None, None).is_err());
        assert!(page(None, Some(-1), None).is_err());
        assert!(page(None, None, Some("total_count")).unwrap().total_count);
        assert!(page(None, None, Some("wat")).is_err());
    }

    #[test]
    fn timestamps_are_rfc3339() {
        assert!(timestamp("2026-01-02T03:04:05Z", "since").is_ok());
        assert!(timestamp("2026-01-02T03:04:05+07:00", "since").is_ok());
        assert!(timestamp("yesterday", "since").is_err());
    }

    #[test]
    fn restrict_drops_unreadable_fields() {
        let mut r = Revision {
            id: 1,
            activity_id: 1,
            collection: "a".into(),
            item: "k".into(),
            version: 1,
            data: Some(json!({"id": "k", "title": "t", "secret": "s"})),
            delta: Some(json!({"title": "t", "secret": "s"})),
            at: Utc::now(),
            action: "item.create".into(),
            actor: Actor::system(),
        };
        restrict(&mut r, &["id".into(), "title".into()]);
        assert_eq!(r.data, Some(json!({"id": "k", "title": "t"})));
        assert_eq!(r.delta, Some(json!({"title": "t"})));
    }
}
