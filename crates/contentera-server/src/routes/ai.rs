//! `/ai`: connections to AI providers for administrators who are people, and
//! the list of models for everyone who works in the admin. `/agent/model`
//! talks to them.

use std::sync::Arc;

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, patch, post, put},
};
use chrono::Utc;
use contentera_audit::{ActivityRecord, Actor};
use contentera_auth::Accountability;
use contentera_changeset::AuthorKind;
use contentera_connect::{
    Database,
    ai::{ConnectionRow, ModelRow},
};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{change_sets::author_of, data, local_model, parse_uuid};
use crate::{
    ai::{
        Ai, Found, KeyStore, Meter, Price, Protocol, Provider, Target, Trouble, Turn, choose,
        dollars, micros, recognize, relay, this_month,
    },
    error::ApiError,
    extract::{ApiJson, Authed, HumanAdmin},
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/ai/models", get(models))
        .route("/ai/connections", get(list).post(connect))
        .route("/ai/connections/try", post(attempt))
        .route("/ai/connections/{id}", patch(change).delete(disconnect))
        .route("/ai/connections/{id}/check", post(check))
        .route("/ai/connections/{id}/models", put(set_models))
        .route("/ai/local", get(local))
        .route("/agent/model", get(answering).post(ask))
        .route("/agent/model/count", post(count))
}

fn refused(name: &str, why: &Trouble) -> ApiError {
    let bad = StatusCode::BAD_GATEWAY;
    match why {
        Trouble::KeyRefused => ApiError::http(
            StatusCode::BAD_REQUEST,
            "ai_key_refused",
            format!("{name} did not accept the key"),
        ),
        Trouble::Unreachable => ApiError::http(
            bad,
            "ai_unavailable",
            format!("{name} could not be reached"),
        ),
        Trouble::Address(why) => ApiError::invalid_value("address", *why),
        Trouble::NotAnAi => ApiError::http(
            bad,
            "ai_not_found",
            format!("no AI answers at the address of {name}"),
        ),
        Trouble::Busy => ApiError::http(
            StatusCode::SERVICE_UNAVAILABLE,
            "ai_busy",
            format!("{name} has too many requests right now; try again shortly"),
        ),
        Trouble::Said(what) => {
            ApiError::http(bad, "ai_unavailable", format!("{name} answered: {what}"))
        }
    }
}

// --- Connections, for administrators ---------------------------------------

fn price_view(price: Option<&Value>) -> Value {
    let Some(mut price) = price.cloned() else {
        return Value::Null;
    };
    price["currency"] = json!("USD");
    price["per_tokens"] = json!(1_000_000);
    price
}

fn billing(provider: &str) -> &'static str {
    if provider == Provider::Ollama.as_str() {
        "free"
    } else {
        "per_token"
    }
}

fn over_limit(c: &ConnectionRow) -> bool {
    c.monthly_limit.is_some_and(|limit| c.spent >= limit)
}

fn status(c: &ConnectionRow) -> &'static str {
    if c.trouble.is_some() {
        "needs_attention"
    } else if over_limit(c) {
        "limit_reached"
    } else {
        "ready"
    }
}

fn view(c: &ConnectionRow, models: &[ModelRow]) -> Value {
    let models: Vec<Value> = models
        .iter()
        .filter(|m| m.connection == c.id)
        .map(|m| {
            json!({
                "model": m.model, "name": m.name, "enabled": m.enabled, "default": m.is_default,
                "tools": m.tools, "context_tokens": m.context_tokens,
                "price": price_view(m.price.as_ref()),
            })
        })
        .collect();
    json!({
        "id": c.id, "provider": c.provider, "name": c.name, "address": c.address,
        "status": status(c), "trouble": c.trouble, "billing": billing(&c.provider),
        "key_hint": c.key_hint, "key_set_at": c.key_set_at, "checked_at": c.checked_at,
        "access": c.access, "roles": c.roles, "created_by": c.created_by,
        "monthly_limit": c.monthly_limit.map(dollars), "spent": dollars(c.spent),
        "models": models,
    })
}

async fn list(_a: HumanAdmin, State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let db = st.auth.db();
    let (all, models) = (
        db.ai_connections(this_month()).await?,
        db.ai_models().await?,
    );
    let views: Vec<Value> = all.iter().map(|c| view(c, &models)).collect();
    Ok(data(json!({
        "can_store_keys": st.ai.options.keys.is_some(),
        "secret_manager": st.monitoring.secret_manager,
        "connections": views,
    })))
}

/// The Ollama of this machine, when it runs and is not connected yet.
async fn local(_a: HumanAdmin, State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let known = st.auth.db().ai_connections(this_month()).await?;
    if known
        .iter()
        .any(|c| c.provider == Provider::Ollama.as_str())
    {
        return Ok(data(Value::Null));
    }
    let look = st.ai.find_out(Provider::Ollama, None, None);
    let found = match tokio::time::timeout(std::time::Duration::from_secs(3), look).await {
        Ok(Ok((to, models))) if !models.is_empty() => {
            json!({ "address": to.address.as_str(), "models": models.len() })
        }
        _ => Value::Null,
    };
    Ok(data(found))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Way {
    /// Left out: recognized by the key.
    provider: Option<String>,
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

struct Tried {
    name: String,
    to: Target,
    models: Vec<Found>,
}

/// The name a person gives, or `None` when it is empty.
fn named(name: Option<&str>) -> Result<Option<String>, ApiError> {
    let name = name.map(str::trim).filter(|n| !n.is_empty());
    if name.is_some_and(|n| n.chars().count() > 80) {
        return Err(ApiError::invalid_value(
            "name",
            "a name has at most 80 characters",
        ));
    }
    Ok(name.map(str::to_string))
}

async fn try_way(st: &AppState, way: &Way) -> Result<Tried, ApiError> {
    let key = way.key.as_deref().map(str::trim).filter(|k| !k.is_empty());
    if key.is_some_and(|k| k.len() > 4096) {
        return Err(ApiError::invalid_value("key", "this is too long for a key"));
    }
    let mut platform = None;
    let provider = match &way.provider {
        Some(p) => Provider::parse(p)
            .ok_or_else(|| ApiError::invalid_value("provider", "unknown provider"))?,
        None => {
            let (provider, known) = key.and_then(recognize).ok_or_else(|| {
                ApiError::http(
                    StatusCode::BAD_REQUEST,
                    "ai_key_unknown",
                    "this key does not say who it is from; choose the provider",
                )
            })?;
            platform = known;
            provider
        }
    };
    if key.is_none() && !matches!(provider, Provider::Ollama | Provider::Custom) {
        return Err(ApiError::invalid_value("key", "paste the key"));
    }
    let typed = way.address.as_deref().or(platform.map(|p| p.1));
    let host = || {
        let address = typed.unwrap_or_default();
        let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
        rest.split(['/', ':']).next().unwrap_or("").to_string()
    };
    let name = named(way.name.as_deref())?
        .or(platform.map(|p| p.0.to_string()))
        .unwrap_or_else(|| match provider {
            Provider::Custom if !host().is_empty() => host(),
            _ => provider.name().to_string(),
        });
    let found = st.ai.find_out(provider, typed, key).await;
    let (to, models) = found.map_err(|e| refused(&name, &e))?;
    if models.is_empty() {
        return Err(ApiError::http(
            StatusCode::BAD_GATEWAY,
            "ai_no_models",
            format!("{name} has no model that can chat"),
        ));
    }
    Ok(Tried { name, to, models })
}

/// Try a key or an address. Nothing is stored.
async fn attempt(
    _a: HumanAdmin,
    State(st): State<AppState>,
    ApiJson(way): ApiJson<Way>,
) -> Result<Json<Value>, ApiError> {
    if way.key.as_deref().is_some_and(|k| !k.trim().is_empty()) {
        keys(&st)?;
    }
    let tried = try_way(&st, &way).await?;
    let chosen = choose(tried.to.provider, &tried.models);
    let models: Vec<Value> = tried
        .models
        .iter()
        .map(|m| {
            let price = m.price.as_ref().map(|p| json!(p));
            json!({ "model": m.model, "name": m.name, "tools": m.tools,
                "context_tokens": m.context_tokens, "price": price_view(price.as_ref()) })
        })
        .collect();
    Ok(data(json!({
        "provider": tried.to.provider.as_str(), "name": tried.name, "address": tried.to.address.as_str(),
        "billing": billing(tried.to.provider.as_str()), "models": models, "chosen": chosen,
    })))
}

#[derive(Deserialize)]
struct NewConnection {
    #[serde(flatten)]
    way: Way,
    /// The models to use; left out: the ones we would choose.
    models: Option<Vec<String>>,
    /// Which of them answers when nobody chose; left out: nothing changes,
    /// unless there is no default yet.
    default: Option<String>,
    monthly_limit: Option<String>,
}

fn keys(st: &AppState) -> Result<&Arc<dyn KeyStore>, ApiError> {
    st.ai.options.keys.as_ref().ok_or_else(|| {
        ApiError::http(
            StatusCode::CONFLICT,
            "ai_keys_not_set_up",
            "this server has no place to keep keys yet: turn on the Secret Manager or set CONTENTERA_AI_SECRET_KEY",
        )
    })
}

fn no_store() -> ApiError {
    ApiError::http(
        StatusCode::SERVICE_UNAVAILABLE,
        "ai_keys_unavailable",
        "the key could not be stored or read; the log of the server says why",
    )
}

/// The key is stored with the address it is for, so that a changed row
/// cannot send it anywhere else.
async fn store_key(st: &AppState, id: Uuid, to: &Target) -> Result<Option<String>, ApiError> {
    let Some(key) = &to.key else {
        return Ok(None);
    };
    let value = json!({ "key": key, "address": to.address.as_str() });
    let stored = keys(st)?.store(id, &value).await;
    stored.map(Some).map_err(|_| no_store())
}

fn hint(key: Option<&String>) -> Option<String> {
    // Of a short key even four characters would say too much.
    let key = key.filter(|k| k.len() >= 16)?;
    let start = key.char_indices().rev().nth(3)?.0;
    Some(key[start..].to_string())
}

fn limit(amount: Option<&str>) -> Result<Option<i64>, ApiError> {
    let Some(amount) = amount.map(str::trim).filter(|a| !a.is_empty()) else {
        return Ok(None);
    };
    match micros(amount) {
        Some(micros) if micros > 0 => Ok(Some(micros * 1000)),
        _ => Err(ApiError::invalid_value(
            "monthly_limit",
            "monthly_limit must be an amount in US dollars, such as 50 or 12.50",
        )),
    }
}

fn row(connection: Uuid, m: Found) -> ModelRow {
    ModelRow {
        connection,
        price: m.price.map(|p| json!(p)),
        model: m.model,
        name: m.name,
        enabled: false,
        is_default: false,
        tools: m.tools,
        context_tokens: m.context_tokens,
        max_output_tokens: m.max_output_tokens,
    }
}

async fn record(
    session: &mut contentera_connect::Session,
    who: &Accountability,
    action: &'static str,
    c: &ConnectionRow,
    summary: Value,
) -> Result<(), ApiError> {
    let mut all = json!({ "name": c.name, "provider": c.provider, "address": c.address });
    if let (Some(all), Value::Object(more)) = (all.as_object_mut(), summary) {
        all.extend(more);
    }
    let a = ActivityRecord::new(Actor::from(who), action)
        .item("$ai", c.id.to_string())
        .ip(who.ip.clone())
        .summary(all);
    session
        .record(None, a)
        .await
        .map_err(|e| ApiError::internal(format!("activity log: {e}")))
}

async fn connect(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    ApiJson(new): ApiJson<NewConnection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let monthly_limit = limit(new.monthly_limit.as_deref())?;
    let Tried { name, to, models } = try_way(&st, &new.way).await?;
    let chosen = new.models.unwrap_or_else(|| choose(to.provider, &models));
    let id = Uuid::new_v4();
    let mut rows: Vec<ModelRow> = models.into_iter().map(|m| row(id, m)).collect();
    for m in &chosen {
        let row = rows.iter_mut().find(|r| r.model == *m);
        row.ok_or_else(|| unknown_model(m))?.enabled = true;
    }
    let db = st.auth.db();
    let first = !db.ai_models().await?.iter().any(|m| m.is_default);
    let default = new
        .default
        .or_else(|| first.then(|| chosen.first().cloned()).flatten());
    set_default(&mut rows, default.as_deref())?;

    let now = Utc::now();
    let c = ConnectionRow {
        id,
        provider: to.provider.as_str().into(),
        name,
        address: to.address.to_string(),
        protocol: to.protocol.as_str().into(),
        secret: store_key(&st, id, &to).await?,
        key_hint: hint(to.key.as_ref()),
        access: "everyone".into(),
        roles: Vec::new(),
        monthly_limit,
        trouble: None,
        checked_at: now,
        created_by: who.user_id,
        created_at: now,
        key_set_at: now,
        spent: 0,
    };
    let mut session = db.session().await?;
    session.put_ai_connection(&c).await?;
    session.set_ai_models(id, &rows).await?;
    let summary = json!({ "models": chosen, "monthly_limit": c.monthly_limit.map(dollars) });
    record(&mut session, &who, "ai.connect", &c, summary).await?;
    session.commit().await?;
    Ok((StatusCode::CREATED, data(view(&c, &rows))))
}

fn unknown_model(m: &str) -> ApiError {
    ApiError::invalid_value("models", format!("this connection has no model '{m}'"))
}

fn set_default(rows: &mut [ModelRow], default: Option<&str>) -> Result<(), ApiError> {
    let Some(default) = default else {
        return Ok(());
    };
    for r in rows.iter_mut() {
        r.is_default = r.model == default;
    }
    match rows.iter().find(|r| r.is_default) {
        Some(r) if r.enabled => Ok(()),
        _ => Err(ApiError::invalid_value(
            "default",
            "the default must be one of the models in use",
        )),
    }
}

async fn one(db: &Database, id: &str) -> Result<(ConnectionRow, Vec<ModelRow>), ApiError> {
    let id = parse_uuid(id, "connection")?;
    let all = db.ai_connections(this_month()).await?;
    let c = all.into_iter().find(|c| c.id == id);
    let c = c.ok_or_else(|| ApiError::not_found("no such connection"))?;
    let mut models = db.ai_models().await?;
    models.retain(|m| m.connection == id);
    Ok((c, models))
}

/// `null` clears, absent leaves it.
fn nullable<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    name: Option<String>,
    /// Replaces the key. It has to work.
    key: Option<String>,
    access: Option<String>,
    roles: Option<Vec<Uuid>>,
    #[serde(default, deserialize_with = "nullable")]
    monthly_limit: Option<Option<String>>,
}

async fn change(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
    ApiJson(b): ApiJson<Change>,
) -> Result<Json<Value>, ApiError> {
    let db = st.auth.db();
    let (mut c, mut models) = one(db, &id).await?;
    let mut summary = json!({});
    if let Some(name) = named(b.name.as_deref())? {
        c.name = name;
    }
    if let Some(access) = b.access {
        if !matches!(access.as_str(), "everyone" | "roles" | "owner") {
            return Err(ApiError::invalid_value(
                "access",
                "access must be everyone, roles or owner",
            ));
        }
        c.access = access;
    }
    if let Some(roles) = b.roles {
        c.roles = roles;
    }
    if c.access == "roles" && c.roles.is_empty() {
        return Err(ApiError::invalid_value("roles", "choose at least one role"));
    }
    if let Some(amount) = b.monthly_limit {
        c.monthly_limit = limit(amount.as_deref())?;
    }
    if let Some(key) = b.key {
        let key = key.trim().to_string();
        if key.is_empty() {
            return Err(ApiError::invalid_value("key", "paste the key"));
        }
        let mut to = without_key(&c)?;
        to.key = Some(key);
        let found = st.ai.models(&to).await.map_err(|e| refused(&c.name, &e))?;
        models = renewed(c.id, models, found);
        c.secret = store_key(&st, c.id, &to).await?;
        c.key_hint = hint(to.key.as_ref());
        (c.key_set_at, c.checked_at, c.trouble) = (Utc::now(), Utc::now(), None);
        summary["key"] = json!("replaced");
    }
    summary["access"] = json!(c.access);
    summary["monthly_limit"] = json!(c.monthly_limit.map(dollars));
    let mut session = db.session().await?;
    session.put_ai_connection(&c).await?;
    session.set_ai_models(c.id, &models).await?;
    record(&mut session, &who, "ai.change", &c, summary).await?;
    session.commit().await?;
    Ok(data(view(&c, &models)))
}

/// What the provider offers now, with what a person chose before.
fn renewed(id: Uuid, before: Vec<ModelRow>, found: Vec<Found>) -> Vec<ModelRow> {
    let mut rows: Vec<ModelRow> = found.into_iter().map(|m| row(id, m)).collect();
    for old in before {
        let typed = old.price.as_ref().is_some_and(|p| p["source"] == "manual");
        match rows.iter_mut().find(|r| r.model == old.model) {
            Some(new) => {
                (new.enabled, new.is_default) = (old.enabled, old.is_default);
                if typed {
                    new.price = old.price;
                }
            }
            // One that is in use stays: a list can be incomplete.
            None if old.enabled => rows.push(old),
            None => {}
        }
    }
    rows
}

async fn check(
    HumanAdmin(_): HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let db = st.auth.db();
    let (c, models) = one(db, &id).await?;
    let to = target(&st, &c).await?;
    let found = st.ai.models(&to).await;
    remember(db, &c, found.as_ref().err()).await;
    match found {
        Err(e) if e.lasting().is_none() => return Err(refused(&c.name, &e)),
        Err(_) => {}
        Ok(found) => {
            let mut session = db.session().await?;
            let models = renewed(c.id, models, found);
            session.set_ai_models(c.id, &models).await?;
            session.commit().await?;
        }
    }
    let (c, models) = one(db, &id).await?;
    Ok(data(view(&c, &models)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Models {
    models: Vec<ModelChange>,
    /// The model that answers when nobody chose.
    default: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelChange {
    model: String,
    enabled: Option<bool>,
    price: Option<TypedPrice>,
}

/// US dollars for a million tokens.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypedPrice {
    input: String,
    cached_input: Option<String>,
    output: String,
}

/// Change some models of a connection; the others stay as they are.
async fn set_models(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
    ApiJson(b): ApiJson<Models>,
) -> Result<Json<Value>, ApiError> {
    let db = st.auth.db();
    let (c, mut models) = one(db, &id).await?;
    for change in b.models {
        let row = models.iter_mut().find(|m| m.model == change.model);
        let row = row.ok_or_else(|| unknown_model(&change.model))?;
        if let Some(enabled) = change.enabled {
            row.enabled = enabled;
            row.is_default &= enabled;
        }
        if let Some(p) = change.price {
            let cached = p.cached_input.filter(|c| !c.trim().is_empty());
            for amount in [Some(&p.input), cached.as_ref(), Some(&p.output)] {
                if amount.is_some_and(|a| micros(a).is_none()) {
                    return Err(ApiError::invalid_value(
                        "price",
                        "a price is an amount in US dollars, such as 2.50",
                    ));
                }
            }
            row.price = Some(json!(Price {
                input: p.input.trim().into(),
                cached_input: cached.map(|c| c.trim().into()),
                cache_write: None,
                output: p.output.trim().into(),
                above: None,
                source: "manual".into(),
                as_of: Utc::now().date_naive().to_string(),
            }));
        }
    }
    set_default(&mut models, b.default.as_deref())?;
    let used: Vec<&str> = models
        .iter()
        .filter(|m| m.enabled)
        .map(|m| m.model.as_str())
        .collect();
    let summary = json!({ "models": used, "default": b.default });
    let mut session = db.session().await?;
    session.set_ai_models(c.id, &models).await?;
    record(&mut session, &who, "ai.models", &c, summary).await?;
    session.commit().await?;
    Ok(data(view(&c, &models)))
}

async fn disconnect(
    HumanAdmin(who): HumanAdmin,
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let db = st.auth.db();
    let (c, _) = one(db, &id).await?;
    let mut session = db.session().await?;
    session.drop_ai_connection(c.id).await?;
    record(&mut session, &who, "ai.disconnect", &c, json!({})).await?;
    session.commit().await?;
    if c.secret.is_some()
        && let Some(keys) = &st.ai.options.keys
        && keys.retire(c.id).await.is_err()
    {
        tracing::error!(connection = %c.id, "the key of a removed AI connection is still in the Secret Manager");
    }
    Ok(StatusCode::NO_CONTENT)
}

// --- Using the models ------------------------------------------------------

fn without_key(c: &ConnectionRow) -> Result<Target, ApiError> {
    let broken = || ApiError::internal(format!("the AI connection {} is unreadable", c.id));
    Ok(Target {
        provider: Provider::parse(&c.provider).ok_or_else(broken)?,
        protocol: Protocol::parse(&c.protocol).ok_or_else(broken)?,
        address: c.address.parse().map_err(|_| broken())?,
        key: None,
    })
}

async fn target(st: &AppState, c: &ConnectionRow) -> Result<Target, ApiError> {
    let mut to = without_key(c)?;
    if let Some(secret) = &c.secret {
        let value = keys(st)?.load(c.id, secret).await;
        let value = value.map_err(|_| no_store())?;
        if value["address"] != json!(to.address.as_str()) {
            tracing::error!(connection = %c.id, "an AI key was stored for another address and is not sent");
            return Err(no_store());
        }
        to.key = value["key"].as_str().map(str::to_string);
    }
    Ok(to)
}

async fn remember(db: &Database, c: &ConnectionRow, trouble: Option<&Trouble>) {
    let now = match trouble {
        // A busy provider says nothing about the connection.
        Some(t) => t.lasting().or(c.trouble.as_deref()),
        None => None,
    };
    let stored = db.set_ai_trouble(c.id, c.secret.as_deref(), now).await;
    if let Err(e) = stored {
        tracing::warn!(error = %e, "the state of an AI connection was not stored");
    }
}

/// People who are signed in and work in the admin. Agents and API tokens do
/// not spend through a connection.
fn person(who: &Accountability, headers: &HeaderMap) -> bool {
    who.app_access && matches!(author_of(who, headers).kind, AuthorKind::User)
}

fn may_use(who: &Accountability, c: &ConnectionRow) -> bool {
    match c.access.as_str() {
        "everyone" => true,
        "roles" => who.admin || who.role_id.is_some_and(|r| c.roles.contains(&r)),
        _ => c.created_by == who.user_id,
    }
}

/// The models a person may use, the default first.
async fn usable(
    st: &AppState,
    who: &Accountability,
) -> Result<Vec<(ConnectionRow, ModelRow)>, ApiError> {
    let db = st.auth.db();
    let models = db.ai_models().await?;
    if !models.iter().any(|m| m.enabled) {
        return Ok(Vec::new());
    }
    let connections = db.ai_connections(this_month()).await?;
    let mut all: Vec<(ConnectionRow, ModelRow)> = Vec::new();
    for c in connections.into_iter().filter(|c| may_use(who, c)) {
        let own = models.iter().filter(|m| m.connection == c.id && m.enabled);
        all.extend(own.map(|m| (c.clone(), m.clone())));
    }
    all.sort_by_key(|(_, m)| !m.is_default);
    Ok(all)
}

fn model_id(m: &ModelRow) -> String {
    format!("{}/{}", m.connection, m.model)
}

async fn models(
    Authed(who): Authed,
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    if !person(&who, &headers) {
        return Err(ApiError::forbidden(
            "only people who work in the admin use these models",
        ));
    }
    let mut list: Vec<Value> = usable(&st, &who)
        .await?
        .iter()
        .enumerate()
        .map(|(i, (c, m))| {
            let provider = Provider::parse(&c.provider);
            json!({
                "id": model_id(m),
                "connection": { "id": c.id, "name": c.name, "provider": c.provider, "status": status(c) },
                "model": m.model, "name": m.name,
                // Who may not use the default gets another one.
                "default": i == 0,
                "tools": m.tools, "counts_input": provider.is_some_and(Ai::counts),
                "context_tokens": m.context_tokens, "max_output_tokens": m.max_output_tokens,
                "billing": billing(&c.provider), "price": price_view(m.price.as_ref()),
            })
        })
        .collect();
    if let Some(model) = local_model::configured(&who, &headers) {
        list.push(json!({
            "id": local_model::id(&model),
            "connection": { "id": "local", "name": "Ollama", "provider": "ollama", "status": "ready" },
            "model": model, "name": model, "default": list.is_empty(), "tools": true,
            "counts_input": false, "context_tokens": null, "max_output_tokens": null,
            "billing": "free", "price": null,
        }));
    }
    Ok(data(list))
}

/// The name of the model that answers when none is asked for.
async fn answering(
    Authed(who): Authed,
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let connected = if person(&who, &headers) {
        usable(&st, &who).await?.into_iter().next()
    } else {
        None
    };
    let name = connected.map(|(_, m)| m.name);
    Ok(Json(json!({
        "model": name.or_else(|| local_model::configured(&who, &headers))
    })))
}

/// Who answers a turn.
enum Answers {
    Connected(Box<(ConnectionRow, ModelRow)>),
    Local(String),
}

async fn answers(
    st: &AppState,
    who: &Accountability,
    headers: &HeaderMap,
    wanted: Option<&str>,
) -> Result<Answers, ApiError> {
    let connected = if person(who, headers) {
        usable(st, who).await?
    } else {
        Vec::new()
    };
    let any = !connected.is_empty();
    let found = connected
        .into_iter()
        .find(|(_, m)| wanted.is_none_or(|w| w == model_id(m)));
    if let Some(found) = found {
        return Ok(Answers::Connected(Box::new(found)));
    }
    let local = local_model::configured(who, headers);
    match local.filter(|m| wanted.is_none_or(|w| w == local_model::id(m))) {
        Some(model) => Ok(Answers::Local(model)),
        None if any && wanted.is_some() => Err(ApiError::http(
            StatusCode::NOT_FOUND,
            "ai_model_gone",
            "you can no longer use this model; choose another one",
        )),
        None => Err(ApiError::http(
            StatusCode::FORBIDDEN,
            "ai_not_connected",
            "no AI is connected that you can use",
        )),
    }
}

async fn ask(
    Authed(who): Authed,
    State(st): State<AppState>,
    headers: HeaderMap,
    ApiJson(turn): ApiJson<Turn>,
) -> Result<Response, ApiError> {
    let (response, protocol, meter) = match answers(&st, &who, &headers, turn.model.as_deref())
        .await?
    {
        Answers::Local(model) => {
            let (to, response) = local_model::ask(&st, &turn, &model).await?;
            let meter = Meter {
                db: st.auth.db().clone(),
                connection: None,
                id: local_model::id(&model),
                model,
                price: None,
                asked: 0,
            };
            (response, to.protocol, meter)
        }
        Answers::Connected(found) => {
            let (c, m) = *found;
            if over_limit(&c) {
                return Err(ApiError::http(
                    StatusCode::TOO_MANY_REQUESTS,
                    "ai_limit_reached",
                    format!(
                        "{} has reached its limit for this month; an administrator can raise it",
                        c.name
                    ),
                ));
            }
            let to = target(&st, &c).await?;
            let response = st.ai.ask(&to, &turn, &m.model, m.max_output_tokens).await;
            let trouble = response.as_ref().err();
            if c.trouble.is_some() || trouble.is_some_and(|t| t.lasting().is_some()) {
                remember(st.auth.db(), &c, trouble).await;
            }
            let meter = Meter {
                db: st.auth.db().clone(),
                connection: Some(c.id),
                id: model_id(&m),
                price: m.price.clone().and_then(|p| serde_json::from_value(p).ok()),
                asked: turn.body(to.protocol, &m.model).to_string().len(),
                model: m.model,
            };
            let response = response.map_err(|e| refused(&c.name, &e))?;
            (response, to.protocol, meter)
        }
    };
    Ok((
        [
            ("content-type", "text/event-stream"),
            ("cache-control", "no-store"),
            ("x-accel-buffering", "no"),
        ],
        Body::from_stream(relay(response, protocol, meter)),
    )
        .into_response())
}

/// How many tokens a turn has, where the provider counts them.
async fn count(
    Authed(who): Authed,
    State(st): State<AppState>,
    headers: HeaderMap,
    ApiJson(turn): ApiJson<Turn>,
) -> Result<Json<Value>, ApiError> {
    if let Answers::Connected(found) = answers(&st, &who, &headers, turn.model.as_deref()).await? {
        let (c, m) = *found;
        let to = target(&st, &c).await?;
        if Ai::counts(to.provider) {
            let counted = st.ai.count(&to, &turn, &m.model).await;
            let input_tokens = counted.map_err(|e| refused(&c.name, &e))?;
            return Ok(Json(json!({ "input_tokens": input_tokens })));
        }
    }
    Err(ApiError::http(
        StatusCode::CONFLICT,
        "ai_cannot_count",
        "this provider does not count tokens before a request",
    ))
}
