//! Omnichannel publishing (ADR-014, docs/omni.md): channels, posts,
//! approvals and deliveries over [`contentera_omni::Omni`].
//!
//! Permissions are the three reserved pseudo collections of
//! [`contentera_omni::authz`] resolved against the caller's role (administrators
//! have everything; agents are capped, see the module docs there).

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use contentera_omni::{
    Access, CSV_COLUMNS, Caller, ChannelPatch, DeliveryFilter, GroupBy, NewChannel, NewPost, Omni,
    OmniError, Paging, PostFilter, PostPatch, SummaryQuery,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{data, parse_uuid};
use crate::{
    error::ApiError,
    extract::{ApiJson, ApiQuery, Authed},
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/omni/status", get(status))
        .route("/omni/clicks", get(clicks))
        .route("/omni/analytics/summary", get(analytics_summary))
        .route("/omni/analytics/export", get(analytics_export))
        .route("/omni/analytics/items", get(analytics_items))
        .route("/omni/analytics/channels/{id}", get(analytics_channel))
        .route("/omni/posts/{id}/analytics", get(post_analytics))
        .route(
            "/omni/deliveries/{id}/metrics/refresh",
            post(refresh_metrics),
        )
        .route("/omni/c/{id}", get(redirect))
        .route("/omni/integrations/test", post(test_integration))
        .route("/omni/integrations", get(integrations))
        .route("/omni/channels", get(list_channels).post(create_channel))
        .route(
            "/omni/channels/{id}",
            get(get_channel)
                .patch(update_channel)
                .delete(delete_channel),
        )
        .route("/omni/channels/{id}/validate", post(validate_channel))
        .route("/omni/posts", get(list_posts).post(create_post))
        .route("/omni/posts/{id}", get(get_post).patch(update_post))
        .route("/omni/posts/{id}/approve", post(approve_post))
        .route("/omni/posts/{id}/reject", post(reject_post))
        .route("/omni/posts/{id}/cancel", post(cancel_post))
        .route("/omni/posts/{id}/schedule", post(schedule_post))
        .route("/omni/deliveries", get(list_deliveries))
        .route("/omni/deliveries/{id}", get(get_delivery))
        .route("/omni/deliveries/{id}/retry", post(retry_delivery))
        .route("/omni/deliveries/{id}/cancel", post(cancel_delivery))
        .route("/omni/deliveries/{id}/unpublish", post(unpublish_delivery))
}

/// Engine errors as API errors. Credentials never appear in them.
pub fn omni_error(e: OmniError) -> ApiError {
    let status = match &e {
        OmniError::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
        OmniError::NotFound(_) => StatusCode::NOT_FOUND,
        OmniError::Conflict(_) => StatusCode::CONFLICT,
        OmniError::Forbidden(_) => StatusCode::FORBIDDEN,
        OmniError::Credentials(_) | OmniError::SecretNotBound(_) => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
        OmniError::Platform(_) => StatusCode::BAD_GATEWAY,
        OmniError::Vault(_)
        | OmniError::Database(_)
        | OmniError::Audit(_)
        | OmniError::Internal(_) => return ApiError::internal(format!("omni: {e}")),
    };
    ApiError::http(status, e.code(), e.to_string())
}

fn unprocessable(message: impl Into<String>) -> ApiError {
    ApiError::http(StatusCode::UNPROCESSABLE_ENTITY, "invalid_value", message)
}

fn omni(st: &AppState) -> Result<&Omni, ApiError> {
    st.omni.as_ref().ok_or_else(|| {
        ApiError::http(
            StatusCode::SERVICE_UNAVAILABLE,
            "omni_disabled",
            "omnichannel publishing is not configured (set CONTENTERA_OMNI_SECRET_KEY)",
        )
    })
}

/// The engine, the caller's access and the caller as the engine wants it.
fn ctx<'a>(
    st: &'a AppState,
    who: &contentera_auth::Accountability,
) -> Result<(&'a Omni, Access, Caller), ApiError> {
    let engine = omni(st)?;
    let access = Access::resolve(who, st.auth.policy());
    let caller = access.caller(who);
    Ok((engine, access, caller))
}

fn need(allowed: bool, what: &str) -> Result<(), ApiError> {
    if allowed {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!("your role may not {what}")))
    }
}

#[derive(Deserialize, Default)]
struct PageQuery {
    limit: Option<i64>,
    offset: Option<i64>,
}

impl PageQuery {
    fn paging(&self) -> Result<Paging, ApiError> {
        let limit = self.limit.unwrap_or(50);
        if !(0..=500).contains(&limit) {
            return Err(ApiError::http(
                StatusCode::BAD_REQUEST,
                "limit_exceeded",
                "limit must be between 0 and 500",
            ));
        }
        let offset = self.offset.unwrap_or(0);
        if offset < 0 {
            return Err(ApiError::BadRequest("offset must not be negative".into()));
        }
        Ok(Paging { limit, offset })
    }
}

// ------------------------------------------------------------------ status

async fn clicks(Authed(who): Authed, State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.posts_read, "read click analytics")?;
    Ok(data(engine.click_report().await.map_err(omni_error)?))
}

async fn redirect(
    State(st): State<AppState>,
    Path(id): Path<String>,
    req: axum::extract::Request,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    // The address and browser only feed a keyed hash; neither is stored.
    let ip = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip().to_string());
    let user_agent = req
        .headers()
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(512).collect::<String>());
    let visit = contentera_omni::Visit {
        count: req.method() == axum::http::Method::GET,
        ip,
        user_agent,
    };
    let target = omni(&st)?
        .redirect_link(parse_uuid(&id, "tracking link")?, visit)
        .await
        .map_err(omni_error)?
        .ok_or_else(|| ApiError::not_found("Unknown tracking link"))?;
    Ok((
        StatusCode::FOUND,
        [
            ("location", target),
            ("cache-control", "no-store".into()),
            ("referrer-policy", "no-referrer".into()),
            ("x-robots-tag", "noindex, nofollow".into()),
        ],
    ))
}

// --------------------------------------------------------------- analytics

async fn analytics_summary(
    Authed(who): Authed,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<SummaryQuery>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.analytics_read, "read omni analytics")?;
    Ok(data(
        engine.analytics_summary(&q).await.map_err(omni_error)?,
    ))
}

/// One CSV field: quoted when needed, and a leading `=`, `+`, `-` or `@`
/// neutralised so a spreadsheet does not run it as a formula.
fn csv_field(v: &Value) -> String {
    let s = match v {
        Value::Null => return String::new(),
        Value::String(s) => s.clone(),
        other => return other.to_string(),
    };
    let s = if s.starts_with(['=', '+', '-', '@']) {
        format!("'{s}")
    } else {
        s
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

async fn analytics_export(
    Authed(who): Authed,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<SummaryQuery>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(access.analytics_read, "export omni analytics")?;
    let summary = engine.analytics_summary(&q).await.map_err(omni_error)?;
    let mut out = CSV_COLUMNS.join(",");
    out.push('\n');
    for row in summary["rows"].as_array().into_iter().flatten() {
        let line: Vec<String> = CSV_COLUMNS.iter().map(|c| csv_field(&row[*c])).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    engine
        .record_analytics_export(&caller, &q)
        .await
        .map_err(omni_error)?;
    Ok((
        StatusCode::OK,
        [
            ("content-type", "text/csv; charset=utf-8"),
            (
                "content-disposition",
                "attachment; filename=\"omni-analytics.csv\"",
            ),
            ("cache-control", "no-store"),
        ],
        out,
    ))
}

async fn analytics_items(
    Authed(who): Authed,
    State(st): State<AppState>,
    ApiQuery(mut q): ApiQuery<SummaryQuery>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.analytics_read, "read omni analytics")?;
    if q.source_collection.is_none() || q.source_item.is_none() {
        return Err(unprocessable(
            "source_collection and source_item are required",
        ));
    }
    if q.from.is_none() {
        q.from = Some(Utc::now() - chrono::Duration::days(366) + chrono::Duration::minutes(1));
    }
    q.group_by = GroupBy::Channel;
    Ok(data(
        engine.analytics_summary(&q).await.map_err(omni_error)?,
    ))
}

async fn analytics_channel(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.analytics_read, "read omni analytics")?;
    Ok(data(
        engine
            .channel_analytics(parse_uuid(&id, "channel")?)
            .await
            .map_err(omni_error)?,
    ))
}

async fn post_analytics(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.analytics_read, "read omni analytics")?;
    Ok(data(
        engine
            .post_analytics(parse_uuid(&id, "post")?)
            .await
            .map_err(omni_error)?,
    ))
}

async fn refresh_metrics(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(
        access.analytics_read && access.publish && !who.is_agent(),
        "refresh omni metrics",
    )?;
    let out = engine
        .refresh_metrics(&caller, parse_uuid(&id, "delivery")?)
        .await
        .map_err(omni_error)?;
    Ok((StatusCode::ACCEPTED, data(out)))
}

async fn status(Authed(who): Authed, State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.any(), "use omnichannel publishing")?;
    let s = engine.status().await.map_err(omni_error)?;
    Ok(data(json!({
        "enabled": true,
        "tracking_base": engine.config().tracking_base,
        "worker": st.omni_worker,
        "custom_http": !engine.config().custom_endpoints.is_empty(),
        "stored_secrets": engine.stored_secrets(),
        "deliveries": s.deliveries,
        "channels_needing_attention": s.channels_needing_attention,
        "access": {
            "channels": access.channels_read,
            "create_channels": access.channels_create,
            "update_channels": access.channels_update,
            "posts": access.posts_read,
            "create_posts": access.posts_create,
            "publish": access.publish,
            "analytics": access.analytics_read,
        },
    })))
}

// ---------------------------------------------------------------- channels

async fn test_integration(
    Authed(who): Authed,
    State(st): State<AppState>,
    ApiJson(draft): ApiJson<NewChannel>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.channels_create, "test a custom channel")?;
    engine.test_custom_http(draft).await.map_err(omni_error)?;
    Ok(data(json!({"connected":true})))
}

async fn integrations(
    Authed(who): Authed,
    State(st): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.channels_read, "list integrations")?;
    Ok(data(engine.integrations()))
}

async fn list_channels(
    Authed(who): Authed,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<PageQuery>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.channels_read, "list channels")?;
    Ok(data(
        engine
            .list_channels(q.paging()?)
            .await
            .map_err(omni_error)?,
    ))
}

async fn get_channel(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.channels_read, "read channels")?;
    Ok(data(
        engine
            .get_channel(parse_uuid(&id, "channel")?)
            .await
            .map_err(omni_error)?,
    ))
}

async fn create_channel(
    Authed(who): Authed,
    State(st): State<AppState>,
    ApiJson(body): ApiJson<NewChannel>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(
        access.channels_create,
        "connect channels (agents never may)",
    )?;
    let ch = engine
        .create_channel(&caller, body)
        .await
        .map_err(omni_error)?;
    Ok((StatusCode::CREATED, data(ch)))
}

async fn update_channel(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<ChannelPatch>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(access.channels_update, "change channels (agents never may)")?;
    Ok(data(
        engine
            .update_channel(&caller, parse_uuid(&id, "channel")?, body)
            .await
            .map_err(omni_error)?,
    ))
}

async fn validate_channel(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(
        access.channels_update,
        "validate channels (agents never may)",
    )?;
    Ok(data(
        engine
            .validate_channel(parse_uuid(&id, "channel")?)
            .await
            .map_err(omni_error)?,
    ))
}

async fn delete_channel(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(access.channels_delete, "remove channels (agents never may)")?;
    engine
        .delete_channel(&caller, parse_uuid(&id, "channel")?)
        .await
        .map_err(omni_error)?;
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------------- posts

#[derive(Deserialize)]
struct PostQuery {
    status: Option<String>,
    source_collection: Option<String>,
    source_item: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

async fn list_posts(
    Authed(who): Authed,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<PostQuery>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.posts_read, "list posts")?;
    let filter = PostFilter {
        status: q.status,
        source_collection: q.source_collection,
        source_item: q.source_item,
    };
    Ok(data(
        engine
            .list_posts(
                &filter,
                PageQuery {
                    limit: q.limit,
                    offset: q.offset,
                }
                .paging()?,
            )
            .await
            .map_err(omni_error)?,
    ))
}

async fn get_post(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.posts_read, "read posts")?;
    Ok(data(
        engine
            .get_post(parse_uuid(&id, "post")?)
            .await
            .map_err(omni_error)?,
    ))
}

/// `POST /omni/posts`: the post fields plus an optional `approve: true`,
/// honoured only for callers with the publish ability (anyone else gets 403,
/// the post is not created).
async fn create_post(
    Authed(who): Authed,
    State(st): State<AppState>,
    ApiJson(mut body): ApiJson<Value>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(access.posts_create, "create posts")?;
    let approve = match body.as_object_mut().and_then(|o| o.remove("approve")) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => b,
        Some(_) => return Err(unprocessable("approve must be true or false")),
    };
    if approve {
        need(access.publish, "approve posts (needs the publish ability)")?;
    }
    let new: NewPost = serde_json::from_value(body).map_err(|e| unprocessable(e.to_string()))?;
    let post = engine.create_post(&caller, new).await.map_err(omni_error)?;
    let out = if approve {
        data(
            engine
                .approve_post(&caller, post.id, None)
                .await
                .map_err(omni_error)?,
        )
    } else {
        data(post)
    };
    Ok((StatusCode::CREATED, out))
}

async fn update_post(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<PostPatch>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(access.posts_update, "edit posts")?;
    Ok(data(
        engine
            .update_post(&caller, parse_uuid(&id, "post")?, body)
            .await
            .map_err(omni_error)?,
    ))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct NoteBody {
    #[serde(default)]
    note: Option<String>,
}

/// An optional JSON body: absent or empty is the default value.
async fn optional<T: Default + serde::de::DeserializeOwned>(
    body: axum::body::Bytes,
) -> Result<T, ApiError> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(&body).map_err(|e| ApiError::BadRequest(e.to_string()))
}

async fn approve_post(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(access.publish, "approve posts (needs the publish ability)")?;
    let b: NoteBody = optional(body).await?;
    Ok(data(
        engine
            .approve_post(&caller, parse_uuid(&id, "post")?, b.note)
            .await
            .map_err(omni_error)?,
    ))
}

async fn reject_post(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(access.publish, "reject posts (needs the publish ability)")?;
    let b: NoteBody = optional(body).await?;
    Ok(data(
        engine
            .reject_post(&caller, parse_uuid(&id, "post")?, b.note)
            .await
            .map_err(omni_error)?,
    ))
}

async fn cancel_post(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(access.posts_update || access.publish, "cancel posts")?;
    Ok(data(
        engine
            .cancel_post(&caller, parse_uuid(&id, "post")?)
            .await
            .map_err(omni_error)?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScheduleBody {
    /// `null` = as soon as possible.
    publish_at: Option<DateTime<Utc>>,
}

async fn schedule_post(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
    ApiJson(b): ApiJson<ScheduleBody>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(access.publish, "schedule posts (needs the publish ability)")?;
    Ok(data(
        engine
            .reschedule_post(&caller, parse_uuid(&id, "post")?, b.publish_at)
            .await
            .map_err(omni_error)?,
    ))
}

// -------------------------------------------------------------- deliveries

#[derive(Deserialize)]
struct DeliveryQuery {
    post_id: Option<String>,
    channel_id: Option<String>,
    state: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

async fn list_deliveries(
    Authed(who): Authed,
    State(st): State<AppState>,
    ApiQuery(q): ApiQuery<DeliveryQuery>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.posts_read, "list deliveries")?;
    let filter = DeliveryFilter {
        post_id: q
            .post_id
            .as_deref()
            .map(|p| parse_uuid(p, "post"))
            .transpose()?,
        channel_id: q
            .channel_id
            .as_deref()
            .map(|c| parse_uuid(c, "channel"))
            .transpose()?,
        state: q.state,
    };
    Ok(data(
        engine
            .list_deliveries(
                &filter,
                PageQuery {
                    limit: q.limit,
                    offset: q.offset,
                }
                .paging()?,
            )
            .await
            .map_err(omni_error)?,
    ))
}

async fn get_delivery(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, _) = ctx(&st, &who)?;
    need(access.posts_read, "read deliveries")?;
    Ok(data(
        engine
            .get_delivery(parse_uuid(&id, "delivery")?)
            .await
            .map_err(omni_error)?,
    ))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RetryBody {
    /// Retry although an earlier attempt may have published the post.
    #[serde(default)]
    allow_duplicate: bool,
}

async fn retry_delivery(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(
        access.publish,
        "retry deliveries (needs the publish ability)",
    )?;
    let b: RetryBody = optional(body).await?;
    Ok(data(
        engine
            .retry_delivery(&caller, parse_uuid(&id, "delivery")?, b.allow_duplicate)
            .await
            .map_err(omni_error)?,
    ))
}

async fn cancel_delivery(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(access.posts_update || access.publish, "cancel deliveries")?;
    Ok(data(
        engine
            .cancel_delivery(&caller, parse_uuid(&id, "delivery")?)
            .await
            .map_err(omni_error)?,
    ))
}

async fn unpublish_delivery(
    Authed(who): Authed,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (engine, access, caller) = ctx(&st, &who)?;
    need(
        access.publish,
        "unpublish posts (needs the publish ability)",
    )?;
    Ok(data(
        engine
            .unpublish_delivery(&caller, parse_uuid(&id, "delivery")?)
            .await
            .map_err(omni_error)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::csv_field;
    use serde_json::json;

    #[test]
    fn csv_fields_are_quoted_and_never_formulas() {
        assert_eq!(csv_field(&json!(null)), "");
        assert_eq!(csv_field(&json!(12)), "12");
        assert_eq!(csv_field(&json!("plain")), "plain");
        assert_eq!(csv_field(&json!("a, \"b\"")), "\"a, \"\"b\"\"\"");
        assert_eq!(csv_field(&json!("=HYPERLINK(1)")), "'=HYPERLINK(1)");
        assert_eq!(csv_field(&json!("-2+3")), "'-2+3");
    }
}
