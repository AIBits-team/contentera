//! Private management plane. No operation returns plaintext.
mod channels;
mod crypto;
pub mod rotation;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    routing::post,
};
use contentera_auth::{AuthService, bearer_from_header};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use std::{env, fs, sync::Arc};
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Debug)]
pub enum Fault {
    Invalid,
    Denied,
    Conflict,
    Unavailable,
}
impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "vault: {self:?}")
    }
}
impl std::error::Error for Fault {}
impl From<sqlx::Error> for Fault {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}
type Result<T> = std::result::Result<T, Fault>;

pub struct Vault {
    pool: PgPool,
    deployment: Uuid,
    generation: i64,
    key: Zeroizing<Vec<u8>>,
}
fn file(name: &str) -> Result<Zeroizing<Vec<u8>>> {
    let path = env::var_os(name).ok_or(Fault::Unavailable)?;
    if !std::path::Path::new(&path).is_absolute() {
        return Err(Fault::Unavailable);
    }
    let meta = fs::symlink_metadata(&path).map_err(|_| Fault::Unavailable)?;
    if !meta.is_file() || meta.len() > 8192 {
        return Err(Fault::Unavailable);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 {
            return Err(Fault::Unavailable);
        }
    }
    Ok(Zeroizing::new(
        fs::read(path).map_err(|_| Fault::Unavailable)?,
    ))
}
async fn audit(
    db: &mut PgConnection,
    actor: Option<Uuid>,
    id: Option<Uuid>,
    version: Option<i64>,
    action: &str,
    outcome: &str,
) -> Result<()> {
    audit_target(db, actor, id, version, action, outcome, None).await
}

/// `target` is the (consumer, destination) of a binding or of a use.
async fn audit_target(
    db: &mut PgConnection,
    actor: Option<Uuid>,
    id: Option<Uuid>,
    version: Option<i64>,
    action: &str,
    outcome: &str,
    target: Option<(&str, &str)>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO vault.events(actor,secret_id,revision,action,outcome,consumer,destination)
         VALUES($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(actor)
    .bind(id)
    .bind(version)
    .bind(action)
    .bind(outcome)
    .bind(target.map(|t| t.0))
    .bind(target.map(|t| t.1))
    .execute(db)
    .await?;
    Ok(())
}

fn record_context(deployment: Uuid, id: Uuid, path: &str, rev: i64) -> String {
    format!("vault:v1:{deployment}:{id}:{path}:{rev}")
}

impl Vault {
    // Lock the generation first in every writer. Rotation takes the exclusive lock.
    async fn fence(&self, db: &mut PgConnection) -> Result<()> {
        let active: (Uuid, i64) =
            sqlx::query_as("SELECT deployment,key_version FROM vault.settings FOR SHARE")
                .fetch_one(db)
                .await?;
        if active != (self.deployment, self.generation) {
            return Err(Fault::Conflict);
        }
        Ok(())
    }

    pub async fn load() -> Result<Self> {
        let key = file("CONTENTERA_VAULT_KEY_FILE")?;
        if key.len() != 32 {
            return Err(Fault::Unavailable);
        }
        let url = file("CONTENTERA_VAULT_DATABASE_URL_FILE")?;
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .connect(
                std::str::from_utf8(&url)
                    .map_err(|_| Fault::Unavailable)?
                    .trim(),
            )
            .await?;
        if sqlx::query("SELECT can_bind FROM vault.grants, vault.bindings LIMIT 0")
            .execute(&pool)
            .await
            .is_err()
        {
            tracing::error!("vault schema unavailable or outdated, see infra/vault/README.md");
            return Err(Fault::Unavailable);
        }
        let mut tx = pool.begin().await?;
        let (deployment, marker, generation): (Uuid, Option<Vec<u8>>, i64) =
            sqlx::query_as("SELECT deployment,marker,key_version FROM vault.settings FOR UPDATE")
                .fetch_one(&mut *tx)
                .await?;
        let context = rotation::marker_context(deployment, generation);
        if let Some(marker) = marker {
            if crypto::open(&key, &context, &marker)?.as_slice() != b"initialized" {
                return Err(Fault::Unavailable);
            }
        } else {
            let empty: bool = sqlx::query_scalar("SELECT NOT EXISTS (SELECT FROM vault.secrets)")
                .fetch_one(&mut *tx)
                .await?;
            if !empty || generation != 1 {
                return Err(Fault::Unavailable);
            }
            sqlx::query("UPDATE vault.settings SET marker=$1")
                .bind(crypto::seal(&key, &context, b"initialized")?)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(Self {
            pool,
            deployment,
            generation,
            key,
        })
    }

    fn context(&self, id: Uuid, path: &str, rev: i64) -> String {
        record_context(self.deployment, id, path, rev)
    }

    // Exclusive bootstrap import. Existing channel ciphertext and key identifiers stay valid.
    pub async fn omni(&self) -> Result<contentera_omni::OmniSettings> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT singleton FROM vault.settings FOR UPDATE")
            .execute(&mut *tx)
            .await?;
        self.fence(&mut tx).await?;
        let source = env::var("CONTENTERA_OMNI_SECRET_KEY")
            .ok()
            .map(Zeroizing::new);
        let path = "system/omni";
        let stored: Option<(Uuid, Vec<u8>, Vec<u8>)> = sqlx::query_as(
            "SELECT s.id,v.sealed,v.wrapped_key FROM vault.secrets s
             JOIN vault.versions v ON v.secret_id=s.id AND v.revision=s.revision
             WHERE s.namespace='system' AND s.name='omni' AND s.enabled",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let (id, key, action) = if let Some((id, sealed, wrapped)) = stored {
            let key = crypto::decrypt(&self.key, &self.context(id, path, 1), &sealed, &wrapped)?;
            if source
                .as_ref()
                .is_some_and(|s| s.as_bytes() != key.as_slice())
            {
                return Err(Fault::Conflict);
            }
            (id, key, "omni.use")
        } else {
            let source = source.ok_or(Fault::Unavailable)?;
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO vault.secrets(namespace,name,revision)
                 VALUES('system','omni',1) RETURNING id",
            )
            .fetch_one(&mut *tx)
            .await?;
            self.store(&mut tx, id, path, 1, source.as_bytes()).await?;
            (
                id,
                Zeroizing::new(source.as_bytes().to_vec()),
                "omni.import",
            )
        };
        let key = std::str::from_utf8(&key).map_err(|_| Fault::Unavailable)?;
        let settings = contentera_omni::OmniSettings::from_lookup(|k| {
            if k == "CONTENTERA_OMNI_SECRET_KEY" {
                Some(key.to_owned())
            } else {
                env::var(k).ok()
            }
        })
        .map_err(|_| Fault::Invalid)?
        .ok_or(Fault::Invalid)?;
        audit(&mut tx, None, Some(id), Some(1), action, "ok").await?;
        tx.commit().await?;
        Ok(settings)
    }

    async fn store(
        &self,
        db: &mut PgConnection,
        id: Uuid,
        path: &str,
        rev: i64,
        value: &[u8],
    ) -> Result<()> {
        let (sealed, wrapped) = crypto::encrypt(&self.key, &self.context(id, path, rev), value)?;
        sqlx::query(
            "INSERT INTO vault.versions(secret_id,revision,sealed,wrapped_key,key_version) VALUES($1,$2,$3,$4,$5)",
        )
        .bind(id)
        .bind(rev)
        .bind(sealed)
        .bind(wrapped)
        .bind(self.generation)
        .execute(db)
        .await?;
        Ok(())
    }

    async fn command(&self, actor: Uuid, cmd: Command) -> Result<Value> {
        let mut tx = self.pool.begin().await?;
        self.fence(&mut tx).await?;
        let mut id = None;
        let mut version = None;
        let mut target = None;
        let action = cmd.action;
        let result = if action == "list" {
            let rows: Vec<Value> = sqlx::query_scalar(
                "SELECT jsonb_build_object('path',s.namespace||'/'||s.name,'revision',s.revision,
                      'enabled',s.enabled,'editable',g.can_write,'bindable',g.can_bind)
                 FROM vault.secrets s JOIN vault.grants g USING(namespace)
                 WHERE g.actor=$1 AND g.expires_at>now() AND s.namespace<>'system' ORDER BY s.namespace,s.name",
            )
            .bind(actor)
            .fetch_all(&mut *tx)
            .await?;
            let granted: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM vault.grants WHERE actor=$1 AND expires_at>now())",
            )
            .bind(actor)
            .fetch_one(&mut *tx)
            .await?;
            if !granted {
                return Err(Fault::Denied);
            }
            Value::Array(rows)
        } else {
            let (ns, name) = cmd.path.split_once('/').ok_or(Fault::Invalid)?;
            if ns == "system" || !valid(ns) || !valid(name) {
                return Err(Fault::Invalid);
            }
            let (write, bind): (bool, bool) = sqlx::query_as(
                "SELECT can_write,can_bind FROM vault.grants
                 WHERE actor=$1 AND namespace=$2 AND expires_at>now()",
            )
            .bind(actor)
            .bind(ns)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Fault::Denied)?;
            // Choosing where a value goes is a separate right: with both, one
            // person could send a value they cannot read to themselves.
            let allowed = match action.as_str() {
                "history" | "bindings" => true,
                "bind" | "unbind" => bind,
                _ => write,
            };
            if !allowed {
                return Err(Fault::Denied);
            }
            if action == "set" && cmd.expected == 0 {
                sqlx::query(
                    "INSERT INTO vault.secrets(namespace,name) VALUES($1,$2) ON CONFLICT DO NOTHING",
                )
                  .bind(ns).bind(name).execute(&mut *tx).await?;
            }
            let (sid, rev): (Uuid, i64) = sqlx::query_as(
                "SELECT id,revision FROM vault.secrets WHERE namespace=$1 AND name=$2 FOR UPDATE",
            )
            .bind(ns)
            .bind(name)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Fault::Conflict)?;
            id = Some(sid);
            if action == "history" {
                let rows: Vec<Value> = sqlx::query_scalar(
                    "SELECT jsonb_build_object('revision',revision,'created_at',created_at)
                     FROM vault.versions WHERE secret_id=$1 ORDER BY revision DESC",
                )
                .bind(sid)
                .fetch_all(&mut *tx)
                .await?;
                Value::Array(rows)
            } else if action == "bindings" {
                bindings(&mut tx, sid).await?
            } else if action == "bind" || action == "unbind" {
                let consumer = cmd.consumer.ok_or(Fault::Invalid)?;
                let raw = cmd.destination.ok_or(Fault::Invalid)?;
                let to = contentera_omni::canonical_destination(&consumer, &raw)
                    .map_err(|_| Fault::Invalid)?;
                if action == "bind" {
                    sqlx::query(
                        "INSERT INTO vault.bindings(secret_id,consumer,destination,created_by)
                         VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
                    )
                    .bind(sid)
                    .bind(&consumer)
                    .bind(&to)
                    .bind(actor)
                    .execute(&mut *tx)
                    .await?;
                } else {
                    let gone = sqlx::query(
                        "DELETE FROM vault.bindings
                         WHERE secret_id=$1 AND consumer=$2 AND destination=$3",
                    )
                    .bind(sid)
                    .bind(&consumer)
                    .bind(&to)
                    .execute(&mut *tx)
                    .await?;
                    if gone.rows_affected() != 1 {
                        return Err(Fault::Conflict);
                    }
                }
                target = Some((consumer, to));
                bindings(&mut tx, sid).await?
            } else {
                if cmd.expected != rev {
                    return Err(Fault::Conflict);
                }
                let next = rev.checked_add(1).ok_or(Fault::Conflict)?;
                version = Some(next);
                if action == "set" {
                    let value = Zeroizing::new(cmd.value.ok_or(Fault::Invalid)?);
                    if value.is_empty() || value.len() > 16384 {
                        return Err(Fault::Invalid);
                    }
                    self.store(&mut tx, sid, &cmd.path, next, value.as_bytes())
                        .await?;
                } else if action == "restore" {
                    let source = cmd
                        .source
                        .filter(|n| *n > 0 && *n < rev)
                        .ok_or(Fault::Invalid)?;
                    let (sealed,wrapped):(Vec<u8>,Vec<u8>)=sqlx::query_as(
                        "SELECT sealed,wrapped_key FROM vault.versions WHERE secret_id=$1 AND revision=$2"
                    ).bind(sid).bind(source).fetch_optional(&mut *tx).await?.ok_or(Fault::Invalid)?;
                    let value = crypto::decrypt(
                        &self.key,
                        &self.context(sid, &cmd.path, source),
                        &sealed,
                        &wrapped,
                    )?;
                    self.store(&mut tx, sid, &cmd.path, next, &value).await?;
                }
                sqlx::query("UPDATE vault.secrets SET revision=$1,enabled=$2 WHERE id=$3")
                    .bind(next)
                    .bind(action != "disable")
                    .bind(sid)
                    .execute(&mut *tx)
                    .await?;
                json!({"revision":next})
            }
        };
        let target = target.as_ref().map(|(c, d)| (c.as_str(), d.as_str()));
        audit_target(&mut tx, Some(actor), id, version, &action, "ok", target).await?;
        tx.commit().await?;
        Ok(result)
    }
}

async fn bindings(db: &mut PgConnection, secret: Uuid) -> Result<Value> {
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('consumer',consumer,'destination',destination,
              'created_by',created_by,'created_at',created_at)
         FROM vault.bindings WHERE secret_id=$1 ORDER BY consumer,destination",
    )
    .bind(secret)
    .fetch_all(db)
    .await?;
    Ok(Value::Array(rows))
}

fn valid(s: &str) -> bool {
    s.len() <= 48
        && s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    action: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    expected: i64,
    value: Option<String>,
    source: Option<i64>,
    consumer: Option<String>,
    destination: Option<String>,
}

type Shared = (Arc<Vault>, AuthService);
async fn handle(
    State((vault, auth)): State<Shared>,
    headers: HeaderMap,
    body: Bytes,
) -> impl axum::response::IntoResponse {
    let mut actor = None;
    let result = async {
        let token = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(bearer_from_header)
            .ok_or(Fault::Denied)?;
        let user = auth.recent_admin(token).await.map_err(|_| Fault::Denied)?;
        actor = Some(user);
        let cmd: Command = serde_json::from_slice(&body).map_err(|_| Fault::Invalid)?;
        if !matches!(
            cmd.action.as_str(),
            "list" | "history" | "bindings" | "set" | "disable" | "restore" | "bind" | "unbind"
        ) {
            return Err(Fault::Invalid);
        }
        vault.command(user, cmd).await
    }
    .await;
    let (status, data) = match result {
        Ok(value) => (StatusCode::OK, value),
        Err(err) => {
            let mut code = match err {
                Fault::Denied => StatusCode::FORBIDDEN,
                Fault::Invalid => StatusCode::BAD_REQUEST,
                Fault::Conflict => StatusCode::CONFLICT,
                Fault::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            };
            if let Ok(mut conn) = vault.pool.acquire().await {
                if audit(&mut conn, actor, None, None, "request", "denied")
                    .await
                    .is_err()
                {
                    code = StatusCode::SERVICE_UNAVAILABLE
                }
            } else {
                code = StatusCode::SERVICE_UNAVAILABLE
            }
            (code, Value::Null)
        }
    };
    (status, [(header::CACHE_CONTROL, "no-store")], Json(data))
}
pub fn routes(vault: Arc<Vault>, auth: AuthService) -> Router {
    Router::new()
        .route("/_management/secrets", post(handle))
        .layer(DefaultBodyLimit::max(32768))
        .with_state((vault, auth))
}

#[cfg(test)]
mod tests;
