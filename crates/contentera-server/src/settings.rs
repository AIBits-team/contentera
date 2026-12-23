//! Runtime settings (ADR-030): the stored values of the settings registry
//! (`contentera_core::settings`), cached per node, and the change set
//! operations that change them (`{"kind": "ext", "domain": "settings",
//! "op": "set", "payload": {"key": ..., "value": ...}}`).
//!
//! A node reads the stored values at most once a second ([`FRESH_FOR`]), so a
//! change made through any node (an `mcp` pod applying a change set, an
//! `api` pod serving `PUT /settings/{key}`) is in force everywhere within a
//! second, and at once on the node that made it.

use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use contentera_audit::{ActivityRecord, Actor, AuditService};
use contentera_auth::Accountability;
use contentera_changeset::{
    ChangeOp, ExtApplied, ExtCx, ExtPlan, GateError, OpHandler, ext_payload, invalid_ext,
};
use contentera_connect::Session;
use contentera_core::settings::{self, SettingClass, SettingDef};
use contentera_schema::OpClass;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::{error::ApiError, state::AppState};

/// How long stored values are served from the cache.
pub const FRESH_FOR: Duration = Duration::from_secs(1);

/// Stored values by key.
type Stored = Arc<BTreeMap<String, Value>>;

/// The stored settings of this node's database.
pub struct Settings {
    pool: PgPool,
    /// When the values were read, and the values.
    cache: RwLock<Option<(Instant, Stored)>>,
    reload: tokio::sync::Mutex<()>,
}

impl Settings {
    pub fn new(pool: PgPool) -> Self {
        Settings {
            pool,
            cache: RwLock::new(None),
            reload: tokio::sync::Mutex::new(()),
        }
    }

    fn cached(&self) -> Option<(Instant, Stored)> {
        self.cache.read().ok().and_then(|c| c.clone())
    }

    /// The stored values (keys without a row are absent).
    pub async fn stored(&self) -> Stored {
        if let Some((at, map)) = self.cached()
            && at.elapsed() < FRESH_FOR
        {
            return map;
        }
        let _one = self.reload.lock().await;
        if let Some((at, map)) = self.cached()
            && at.elapsed() < FRESH_FOR
        {
            return map;
        }
        let map = match load(&self.pool).await {
            Ok(m) => Arc::new(m),
            Err(e) => {
                // Keep serving what we had (or the defaults) and try again
                // after FRESH_FOR.
                tracing::warn!(error = %e, "could not read the settings; serving the last known values");
                self.cached().map(|(_, m)| m).unwrap_or_default()
            }
        };
        if let Ok(mut c) = self.cache.write() {
            *c = Some((Instant::now(), map.clone()));
        }
        map
    }

    /// Forget the cache: the next read goes to the database.
    pub fn invalidate(&self) {
        if let Ok(mut c) = self.cache.write() {
            *c = None;
        }
    }
}

async fn load(pool: &PgPool) -> Result<BTreeMap<String, Value>, sqlx::Error> {
    let rows = sqlx::query("SELECT key, value FROM ochna_settings")
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.get::<String, _>("key"), r.get::<Value, _>("value")))
        .collect())
}

/// Set (`Some`) or reset (`None`) one setting on `conn`; returns the stored
/// value it had.
pub async fn store_in(
    conn: &mut PgConnection,
    key: &str,
    value: Option<&Value>,
    by: Option<Uuid>,
) -> Result<Option<Value>, sqlx::Error> {
    let before: Option<Value> =
        sqlx::query_scalar("SELECT value FROM ochna_settings WHERE key = $1 FOR UPDATE")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await?;
    match value {
        Some(v) => {
            sqlx::query(
                "INSERT INTO ochna_settings (key, value, updated_by) VALUES ($1, $2, $3) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, \
                 updated_at = now(), updated_by = EXCLUDED.updated_by",
            )
            .bind(key)
            .bind(v)
            .bind(by)
            .execute(&mut *conn)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM ochna_settings WHERE key = $1")
                .bind(key)
                .execute(&mut *conn)
                .await?;
        }
    }
    Ok(before)
}

/// Who changed something, for `updated_by`: the person, or the owner of an agent.
pub fn changed_by(who: &Accountability) -> Option<Uuid> {
    (!who.is_anonymous()).then_some(who.user_id)
}

/// Record `settings.set` in the activity log on `conn`.
pub async fn record_set(
    audit: &AuditService,
    conn: &mut PgConnection,
    who: &Accountability,
    key: &str,
    before: Option<&Value>,
    after: Option<&Value>,
    change_set: Option<Uuid>,
) -> Result<(), contentera_audit::AuditError> {
    let a = ActivityRecord::new(Actor::from_accountability(who), "settings.set")
        .item("$settings", key)
        .change_set(change_set)
        .ip(who.ip.clone())
        .summary(json!({ "key": key, "before": before, "after": after }));
    audit.record(conn, a, None).await.map(|_| ())
}

impl AppState {
    /// The value this node uses when nothing is stored: its configuration.
    pub fn setting_default(&self, def: &SettingDef) -> Value {
        let g = self.graphql.options();
        match def.key {
            settings::REST_MAX_LIMIT => json!(contentera_query::MAX_LIMIT),
            settings::REST_DEFAULT_LIMIT => json!(contentera_query::DEFAULT_LIMIT),
            settings::GRAPHQL_MAX_DEPTH => json!(g.max_depth),
            settings::GRAPHQL_MAX_COMPLEXITY => json!(g.max_complexity),
            settings::GRAPHQL_PERSISTED_ONLY => json!(false),
            settings::SOAP_ENABLED => json!(self.soap.config.enabled),
            settings::AUTH_AGENT_TOKEN_TTL => json!(self.auth.agent_token_ttl().as_secs()),
            settings::AUTH_MCP_ANONYMOUS => json!(self.mcp.allow_anonymous),
            _ => Value::Null,
        }
    }

    /// The value in force for `key` (stored, else the default).
    pub async fn setting(&self, key: &str) -> Value {
        let Some(def) = settings::find(key) else {
            return Value::Null;
        };
        match self.settings.stored().await.get(key) {
            Some(v) if def.validate(v).is_ok() => v.clone(),
            _ => self.setting_default(def),
        }
    }

    pub async fn setting_bool(&self, key: &str) -> bool {
        self.setting(key).await.as_bool().unwrap_or(false)
    }

    pub async fn setting_u64(&self, key: &str) -> u64 {
        self.setting(key).await.as_u64().unwrap_or(0)
    }

    /// One setting as the REST API shows it.
    pub async fn setting_view(&self, def: &SettingDef) -> Value {
        let stored = self.settings.stored().await.get(def.key).cloned();
        let default = self.setting_default(def);
        json!({
            "key": def.key,
            "group": def.group(),
            "value": stored.clone().filter(|v| def.validate(v).is_ok()).unwrap_or_else(|| default.clone()),
            "default": default,
            "source": if stored.is_some() { "stored" } else { "default" },
            "type": def.ty,
            "class": def.class,
            "description": def.description,
        })
    }
}

/// The setting `key`, or `404 not_found`.
pub fn def_of(key: &str) -> Result<&'static SettingDef, ApiError> {
    settings::find(key).ok_or_else(|| ApiError::not_found(format!("no setting '{key}'")))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SetPayload {
    key: String,
    /// `null` (or absent) resets the setting to its default.
    #[serde(default)]
    value: Value,
}

/// The `settings` extension domain: `set`.
pub struct SettingsOps {
    pub settings: Arc<Settings>,
    pub audit: AuditService,
}

impl SettingsOps {
    fn parse(op: &str, payload: &Value) -> Result<(&'static SettingDef, Option<Value>), GateError> {
        if op != "set" {
            return Err(invalid_ext(format!(
                "unknown settings operation '{op}' (expected set)"
            )));
        }
        let p: SetPayload = ext_payload(op, payload)?;
        let def =
            settings::find(&p.key).ok_or_else(|| invalid_ext(format!("no setting '{}'", p.key)))?;
        let value = (!p.value.is_null()).then_some(p.value);
        if let Some(v) = &value {
            def.validate(v).map_err(invalid_ext)?;
        }
        Ok((def, value))
    }
}

/// The class of changing a setting.
pub fn class_of(def: &SettingDef) -> OpClass {
    match def.class {
        SettingClass::Instant => OpClass::Instant,
        SettingClass::Security => OpClass::Security,
    }
}

#[async_trait]
impl OpHandler for SettingsOps {
    fn domain(&self) -> &'static str {
        "settings"
    }

    fn validate(&self, op: &str, payload: &Value) -> Result<ExtPlan, GateError> {
        let (def, value) = Self::parse(op, payload)?;
        Ok(ExtPlan::new(
            class_of(def),
            match value {
                Some(v) => format!("set setting '{}' to {v}", def.key),
                None => format!("reset setting '{}' to its default", def.key),
            },
        ))
    }

    async fn apply(
        &self,
        session: &mut Session,
        cx: &ExtCx<'_>,
        op: &str,
        payload: &Value,
    ) -> Result<ExtApplied, GateError> {
        let (def, value) = Self::parse(op, payload)?;
        let before = store_in(session.conn(), def.key, value.as_ref(), changed_by(cx.who))
            .await
            .map_err(db_error)?;
        if cx.change_set.is_some() {
            record_set(
                &self.audit,
                session.conn(),
                cx.who,
                def.key,
                before.as_ref(),
                value.as_ref(),
                cx.change_set,
            )
            .await
            .map_err(|e| GateError {
                status: 500,
                code: "internal_error".into(),
                message: format!("activity log: {e}"),
            })?;
        }
        Ok(ExtApplied {
            affected_rows: 1,
            inverse: Some(vec![ChangeOp::Ext {
                domain: "settings".into(),
                op: "set".into(),
                payload: json!({ "key": def.key, "value": before }),
            }]),
            warnings: Vec::new(),
        })
    }

    async fn committed(&self, _op: &str, _payload: &Value) {
        self.settings.invalidate();
    }
}

pub(crate) fn db_error(e: sqlx::Error) -> GateError {
    let e = contentera_core::Error::from(e);
    GateError {
        status: 500,
        code: e.code().into(),
        message: e.to_string(),
    }
}
