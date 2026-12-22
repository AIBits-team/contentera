//! `/graphql/persisted-queries`: GraphQL persisted queries (ADR-030).
//!
//! Administrators read them (agents with administrator rights included);
//! administrators who are people add and drop them here directly. Agents
//! propose them (`mesh.graphql.persisted_query.add` / `.drop`). Clients run a
//! stored query by its sha256 (`extensions.persistedQuery.sha256Hash`) or by
//! name (`documentId`) on `POST /graphql`.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::get,
};
use serde_json::Value;

use super::data;
use crate::{
    error::ApiError,
    extract::{Admin, ApiJson, HumanAdmin},
    persisted::{self, AddError, NewQuery},
    settings::changed_by,
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/graphql/persisted-queries", get(list).post(add))
        .route(
            "/graphql/persisted-queries/{name}",
            get(get_one).delete(drop_one),
        )
}

fn db(e: sqlx::Error) -> ApiError {
    ApiError::from(contentera_core::Error::from(e))
}

async fn list(_a: Admin, State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(data(persisted::list(st.schema.pool()).await.map_err(db)?))
}

async fn get_one(
    _a: Admin,
    State(st): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    match persisted::find(st.schema.pool(), &name).await.map_err(db)? {
        Some(q) => Ok(data(q)),
        None => Err(ApiError::not_found(format!("no persisted query '{name}'"))),
    }
}

async fn add(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    ApiJson(q): ApiJson<NewQuery>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    q.check()
        .map_err(|m| ApiError::http(StatusCode::BAD_REQUEST, "validation_failed", m))?;
    let mut tx = st.schema.pool().begin().await.map_err(db)?;
    let stored = match persisted::add_in(&mut tx, &q, changed_by(&who)).await {
        Ok(s) => s,
        Err(AddError::Exists(m)) => {
            return Err(ApiError::http(StatusCode::CONFLICT, "conflict", m));
        }
        Err(AddError::Db(e)) => return Err(db(e)),
    };
    persisted::record(&st.audit, &mut tx, &who, "add", &stored, None)
        .await
        .map_err(|e| ApiError::internal(format!("activity log: {e}")))?;
    tx.commit().await.map_err(db)?;
    Ok((StatusCode::CREATED, data(stored)))
}

async fn drop_one(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(name): Path<String>,
) -> Result<StatusCode, ApiError> {
    let mut tx = st.schema.pool().begin().await.map_err(db)?;
    let Some(gone) = persisted::drop_in(&mut tx, &name).await.map_err(db)? else {
        return Err(ApiError::not_found(format!("no persisted query '{name}'")));
    };
    persisted::record(&st.audit, &mut tx, &who, "drop", &gone, None)
        .await
        .map_err(|e| ApiError::internal(format!("activity log: {e}")))?;
    tx.commit().await.map_err(db)?;
    Ok(StatusCode::NO_CONTENT)
}
