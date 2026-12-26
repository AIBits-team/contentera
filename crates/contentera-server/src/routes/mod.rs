//! The REST adapter: thin handlers that translate HTTP into calls on the
//! enforcement point ([`crate::enforce`]) and the auth / schema services.

use std::time::Duration;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;
use tower_http::{
    cors::{AllowOrigin, Any, CorsLayer},
    trace::TraceLayer,
};
use uuid::Uuid;

use crate::{
    config::{CorsPolicy, ServiceRole},
    enforce::Enforcer,
    error::ApiError,
    state::AppState,
};

pub mod activity;
pub mod admin;
pub mod agent_service;
pub mod agents;
pub mod ai;
pub mod auth;
pub mod backups;
pub mod change_sets;
pub mod expand;
pub mod items;
mod local_model;
pub mod mesh;
pub mod monitoring;
pub mod omni;
pub mod plugins;
pub(crate) mod review_events;
pub mod schema;
pub mod settings;
pub mod soap;
mod studio_live;

fn cors_layer(policy: &CorsPolicy) -> Option<CorsLayer> {
    let base = CorsLayer::new()
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::ACCEPT,
            HeaderName::from_static("mcp-protocol-version"),
            HeaderName::from_static("mcp-method"),
            HeaderName::from_static("mcp-name"),
            HeaderName::from_static(crate::idempotency::HEADER),
            HeaderName::from_static(SCHEMA_VERSION_HEADER),
            HeaderName::from_static("traceparent"),
        ])
        .expose_headers([
            HeaderName::from_static(crate::monitor::http::TRACE_HEADER),
            header::RETRY_AFTER,
            header::WWW_AUTHENTICATE,
            HeaderName::from_static(crate::idempotency::REPLAYED),
            HeaderName::from_static(SCHEMA_VERSION_HEADER),
        ])
        .max_age(std::time::Duration::from_secs(600));
    match policy {
        CorsPolicy::None => None,
        CorsPolicy::Permissive => Some(base.allow_origin(Any)),
        CorsPolicy::Origins(list) => Some(base.allow_origin(AllowOrigin::list(
            list.iter().filter_map(|o| HeaderValue::from_str(o).ok()),
        ))),
    }
}

/// The node's router for its role (ADR-028): every route for `all`; the
/// role's own routes plus `/health`, `/ready` and `/metrics` for the others.
/// A route a role does not serve answers `404`, like an unknown one.
pub fn router(state: AppState, cors: &CorsPolicy, body_limit: usize) -> Router {
    match state.role {
        ServiceRole::All => {
            let routes = api_routes()
                .merge(omni::routes())
                .merge(crate::mcp::routes(&state));
            layered(state, cors, body_limit, routes, true)
        }
        ServiceRole::Api => layered(state, cors, body_limit, api_routes(), true),
        ServiceRole::Omni => layered(state, cors, body_limit, omni::routes(), true),
        ServiceRole::Agent => {
            let routes = agents::runtime_routes().merge(crate::mcp::routes(&state));
            layered(state, cors, body_limit, routes, false)
        }
        ServiceRole::Mcp => {
            let routes = crate::mcp::routes(&state);
            layered(state, cors, body_limit, routes, false)
        }
        ServiceRole::Worker | ServiceRole::Scheduler | ServiceRole::Connect => {
            layered(state, cors, body_limit, Router::new(), false)
        }
    }
}

/// What the `api` role serves: REST (login, admin, agents, change sets,
/// activity, plugins), `/openapi.json`, GraphQL and SOAP.
fn api_routes() -> Router<AppState> {
    Router::new()
        .route("/openapi.json", get(openapi_json))
        .merge(schema::routes())
        .merge(auth::routes())
        .merge(items::routes())
        .merge(change_sets::routes())
        .route("/change-sets/events", get(review_events::events))
        .merge(ai::routes())
        .merge(agent_service::routes())
        .merge(admin::routes())
        .merge(activity::routes())
        .merge(agents::routes())
        .merge(plugins::routes())
        .merge(settings::routes())
        .merge(mesh::routes())
        .merge(monitoring::routes())
        .merge(backups::routes())
        .merge(crate::graphql::routes())
        .merge(soap::routes())
}

/// `routes` with the operational routes and the middleware stack. `rest`
/// adds the request timeout and `Idempotency-Key` handling of REST; the MCP
/// endpoint is never bounded by the timeout (statements are bounded by the
/// agent pool's `statement_timeout` instead), so the `agent` and `mcp` roles
/// go without both (the `/agents/me` routes of `agent` are short reads and
/// one counter update).
fn layered(
    state: AppState,
    cors: &CorsPolicy,
    body_limit: usize,
    routes: Router<AppState>,
    rest: bool,
) -> Router {
    let mut app = Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/metrics", get(crate::metrics::metrics))
        .merge(routes)
        .fallback(no_such_route)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(DefaultBodyLimit::max(body_limit))
        // bound every request, then make sure the schema is current
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            fresh_schema,
        ));
    if rest {
        app = app
            .layer(axum::middleware::from_fn_with_state(
                state.clone(),
                request_timeout,
            ))
            // outside the timeout: a keyed request's 504 is seen and recorded
            .layer(axum::middleware::from_fn_with_state(
                state.clone(),
                crate::idempotency::middleware,
            ));
    }
    app = app
        // `observe` logs failures, with the route and the trace id
        .layer(TraceLayer::new_for_http().on_failure(()))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::monitor::http::observe,
        ));
    if !state.trusted_proxies.is_empty() {
        app = app.layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::client_ip::middleware,
        ));
    }
    if let Some(layer) = cors_layer(cors) {
        app = app.layer(layer);
    }
    app.with_state(state)
}

/// The REST routes the capability framework reads through (ADR-020), with
/// their own handlers and checks, without the other protocols.
pub(crate) fn rest_only(state: AppState) -> Router {
    Router::new()
        .merge(schema::routes())
        .merge(auth::routes())
        .merge(items::routes())
        .merge(change_sets::routes())
        .merge(admin::routes())
        .merge(activity::routes())
        .merge(agents::routes())
        .merge(settings::routes())
        .merge(mesh::routes())
        .merge(omni::routes())
        .fallback(no_such_route)
        .with_state(state)
}

impl AppState {
    pub fn enforcer(&self) -> Enforcer {
        Enforcer::new(self.schema.clone(), self.auth.clone())
    }
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
}

/// How long a request may wait for the version check of [`fresh_schema`].
const FRESHNESS_CHECK_BOUND: Duration = Duration::from_secs(2);

/// The header that carries a schema version: on a request, the lowest version
/// the caller wants to be served with (a client that just changed the schema
/// through another node, or the gateway pinning a request); on every response,
/// the version of this node's live snapshot once the request was served.
pub const SCHEMA_VERSION_HEADER: &str = "x-contentera-schema-version";

/// Before a request is served, make sure this node's schema is not older than
/// the database's: if the last comparison is older than the lease (a node that
/// was frozen, or whose listener lost a notification) compare now and reload
/// if behind ([`contentera_connect::SchemaService::ensure_fresh`]). A request
/// whose `X-Contentera-Schema-Version` is newer than this node's snapshot
/// compares and reloads at once, whatever the lease says. If the database
/// cannot be asked the request goes on with the snapshot it has (and fails by
/// itself if the database is really gone). Every answer carries the node's
/// schema version in the same header.
async fn fresh_schema(State(st): State<AppState>, req: Request, next: Next) -> Response {
    if !matches!(req.uri().path(), "/health" | "/metrics") {
        let wanted = requested_schema_version(req.headers());
        let behind = wanted.is_some_and(|v| v > st.schema.handle().version());
        let check = async {
            if behind {
                st.schema.refresh_if_stale().await.map(|_| ())
            } else {
                st.schema.ensure_fresh().await
            }
        };
        let check = tokio::time::timeout(FRESHNESS_CHECK_BOUND, check);
        match crate::monitor::http::phase("schema", check).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::debug!(error = %e, "schema version check failed; serving the current snapshot")
            }
            Err(_) => {
                tracing::debug!("schema version check timed out; serving the current snapshot")
            }
        }
    }
    let mut resp = next.run(req).await;
    resp.headers_mut().insert(
        HeaderName::from_static(SCHEMA_VERSION_HEADER),
        HeaderValue::from(st.schema.handle().version()),
    );
    resp
}

/// The version a request asks for, if it carries a valid one.
fn requested_schema_version(headers: &axum::http::HeaderMap) -> Option<i64> {
    headers
        .get(SCHEMA_VERSION_HEADER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// These answer with a stream and have limits of their own.
fn streams(path: &str) -> bool {
    path.starts_with("/mcp") || path == "/agent/model" || agent_service::streams(path)
}

/// Answer `504 request_timeout` when a request takes longer than the limit
/// (`CONTENTERA_REQUEST_TIMEOUT_SECS`). Dropping the handler rolls an open
/// transaction back; a write that was already being committed may still have
/// been applied, so the outcome of a timed-out write is unknown. The MCP
/// endpoint streams and is not bounded here.
async fn request_timeout(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let limit = st.request_timeout;
    if limit.is_zero() || streams(req.uri().path()) {
        return next.run(req).await;
    }
    match tokio::time::timeout(limit, next.run(req)).await {
        Ok(resp) => resp,
        Err(_) => {
            tracing::warn!(limit_secs = limit.as_secs(), "request abandoned: timeout");
            ApiError::http(
                StatusCode::GATEWAY_TIMEOUT,
                "request_timeout",
                "the request took too long and was abandoned; if it was a write its outcome is unknown",
            )
            .into_response()
        }
    }
}

/// Readiness: the database answers **and** this node's schema is at the
/// database's version (a node that is behind catches up before it answers, so
/// a 200 never comes from a stale node). The flex database is reported but
/// does not turn the node unready: its outage degrades flex collections only,
/// and taking every node out of rotation would take the typed collections
/// down with it.
///
/// A draining node (SIGTERM received, in-flight requests finishing) answers
/// `503` with `"status": "draining"` at once. With Valkey configured the body
/// says whether it is connected (`"valkey"`); like flex, an outage does not
/// make the node unready (agent calls answer `503 budget_store_unavailable`
/// until it is back, everyone else is served).
async fn ready(State(st): State<AppState>) -> Response {
    let svc = &st.schema;
    if st.is_draining() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "status": "draining",
                "node_id": svc.node_id(),
                "role": st.role.as_str(),
            })),
        )
            .into_response();
    }
    let check = tokio::time::timeout(Duration::from_secs(2), svc.refresh_if_stale()).await;
    match check {
        Ok(Ok(_)) => {
            let mut body = json!({
                "status": "ready",
                "node_id": svc.node_id(),
                "role": st.role.as_str(),
                "version": svc.handle().version(),
            });
            if st.role.runs_scheduler() {
                body["scheduler"] = json!(if st.metrics.scheduler_leader() {
                    "leader"
                } else {
                    "standby"
                });
            }
            if let Some(e) = &st.events {
                body["nats"] = json!(if e.is_connected() {
                    "connected"
                } else {
                    "unavailable"
                });
            }
            if let Some(v) = st.budgets.valkey_connection() {
                body["valkey"] = json!(if v.is_connected() {
                    "connected"
                } else {
                    "unavailable"
                });
            }
            if let Some(available) = svc.db().flex_available() {
                body["flex"] = json!(if available {
                    "available"
                } else {
                    "unavailable"
                });
            }
            Json(body).into_response()
        }
        other => {
            match other {
                Ok(Err(e)) => tracing::warn!(error = %e, "readiness check failed"),
                _ => tracing::warn!("readiness check timed out"),
            }
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "status": "unavailable", "node_id": svc.node_id() })),
            )
                .into_response()
        }
    }
}

async fn openapi_json(_who: crate::extract::AppAccess, State(st): State<AppState>) -> Response {
    let body = st.openapi.get(&st.schema.snapshot());
    ([(header::CONTENT_TYPE, "application/json")], body).into_response()
}

async fn no_such_route() -> ApiError {
    ApiError::not_found("no such route")
}

async fn method_not_allowed() -> ApiError {
    ApiError::http(
        StatusCode::METHOD_NOT_ALLOWED,
        "method_not_allowed",
        "method not allowed for this route",
    )
}

/// Path ids: anything that is not a UUID is a client error naming the field.
pub fn parse_uuid(raw: &str, what: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw)
        .map_err(|_| ApiError::invalid_value("id", format!("{what} id must be a UUID")))
}

/// Wrap a value in the success envelope.
pub fn data<T: serde::Serialize>(v: T) -> Json<serde_json::Value> {
    Json(json!({ "data": v }))
}
