//! Connections to AI providers, their models and what was spent. Who may use
//! one and how a provider is called is decided by the server.

use chrono::{DateTime, NaiveDate, Utc};
use contentera_connect_macros::served;
use contentera_query::QueryError;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow};
use uuid::Uuid;

use crate::{PostgresConnector, session::OpenSession};

type Result<T> = std::result::Result<T, QueryError>;

#[derive(Debug, Clone, PartialEq, FromRow, serde::Serialize, serde::Deserialize)]
pub struct ConnectionRow {
    pub id: Uuid,
    pub provider: String,
    pub name: String,
    pub address: String,
    pub protocol: String,
    /// The sealed key, or where the Secret Manager keeps it.
    pub secret: Option<String>,
    pub key_hint: Option<String>,
    /// `everyone`, `roles` or `owner`.
    pub access: String,
    pub roles: Vec<Uuid>,
    /// In billionths of a US dollar, like `spent`.
    pub monthly_limit: Option<i64>,
    pub trouble: Option<String>,
    pub checked_at: DateTime<Utc>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub key_set_at: DateTime<Utc>,
    /// In the month that was asked for. Not stored with the connection.
    #[sqlx(default)]
    pub spent: i64,
}

#[derive(Debug, Clone, PartialEq, FromRow, serde::Serialize, serde::Deserialize)]
pub struct ModelRow {
    pub connection: Uuid,
    pub model: String,
    pub name: String,
    pub enabled: bool,
    pub is_default: bool,
    pub tools: bool,
    pub context_tokens: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub price: Option<Value>,
}

/// What one request used.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AiUse {
    /// The whole input, with the part from the cache.
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
    pub cost: i64,
}

const CONNECTION: &str = "id, provider, name, address, protocol, secret, key_hint, access, roles, \
     monthly_limit, trouble, checked_at, created_by, created_at, key_set_at";
const MODEL: &str = "connection, model, name, enabled, is_default, tools, context_tokens, \
     max_output_tokens, price";

#[served(Database)]
impl PostgresConnector {
    /// All connections in the order they were made, with what was spent in
    /// the month that starts on `month`.
    #[reads]
    pub async fn ai_connections(&self, month: NaiveDate) -> Result<Vec<ConnectionRow>> {
        let sql = format!(
            "SELECT {CONNECTION}, (SELECT coalesce(sum(u.cost), 0)::bigint FROM ochna_ai_usage u \
                                   WHERE u.connection = c.id AND u.month = $1) AS spent \
             FROM ochna_ai_connections c ORDER BY created_at, id"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(month)
            .fetch_all(&self.pool)
            .await?)
    }

    #[reads]
    pub async fn ai_models(&self) -> Result<Vec<ModelRow>> {
        let sql = format!("SELECT {MODEL} FROM ochna_ai_models ORDER BY connection, name, model");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .fetch_all(&self.pool)
            .await?)
    }

    /// The name of this installation for OpenAI, made when it is first asked for.
    pub async fn ai_host(&self) -> Result<Uuid> {
        // The update that changes nothing makes an existing row come back.
        Ok(sqlx::query_scalar(
            "INSERT INTO ochna_ai_host AS h (id) VALUES ($1) \
             ON CONFLICT (only_one) DO UPDATE SET id = h.id RETURNING id",
        )
        .bind(Uuid::new_v4())
        .fetch_one(&self.pool)
        .await?)
    }

    pub async fn add_ai_use(
        &self,
        connection: Uuid,
        month: NaiveDate,
        model: &str,
        used: AiUse,
    ) -> Result<()> {
        // Nothing to add to when it was disconnected meanwhile.
        sqlx::query(
            "INSERT INTO ochna_ai_usage AS u (connection, month, model, requests, input_tokens, \
                                              cached_tokens, output_tokens, cost) \
             SELECT id, $2, $3, 1, $4, $5, $6, $7 FROM ochna_ai_connections WHERE id = $1 \
             ON CONFLICT (connection, month, model) DO UPDATE SET \
                 requests = u.requests + 1, \
                 input_tokens = u.input_tokens + excluded.input_tokens, \
                 cached_tokens = u.cached_tokens + excluded.cached_tokens, \
                 output_tokens = u.output_tokens + excluded.output_tokens, \
                 cost = u.cost + excluded.cost",
        )
        .bind(connection)
        .bind(month)
        .bind(model)
        .bind(used.input_tokens)
        .bind(used.cached_tokens)
        .bind(used.output_tokens)
        .bind(used.cost)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// How the last try went. Only for the key it was tried with.
    pub async fn set_ai_trouble(
        &self,
        connection: Uuid,
        secret: Option<&str>,
        trouble: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_ai_connections SET trouble = $3, checked_at = now() \
             WHERE id = $1 AND secret IS NOT DISTINCT FROM $2",
        )
        .bind(connection)
        .bind(secret)
        .bind(trouble)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// What a person changes commits together with its activity entry.
#[served(Session)]
impl OpenSession {
    /// Add the connection, or replace what is stored about it.
    pub async fn put_ai_connection(&mut self, c: &ConnectionRow) -> Result<()> {
        sqlx::query(
            "INSERT INTO ochna_ai_connections (id, provider, name, address, protocol, secret, \
                 key_hint, access, roles, monthly_limit, trouble, checked_at, created_by, \
                 created_at, key_set_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) \
             ON CONFLICT (id) DO UPDATE SET name = $3, address = $4, protocol = $5, secret = $6, \
                 key_hint = $7, access = $8, roles = $9, monthly_limit = $10, trouble = $11, \
                 checked_at = $12, key_set_at = $15",
        )
        .bind(c.id)
        .bind(&c.provider)
        .bind(&c.name)
        .bind(&c.address)
        .bind(&c.protocol)
        .bind(&c.secret)
        .bind(&c.key_hint)
        .bind(&c.access)
        .bind(&c.roles)
        .bind(c.monthly_limit)
        .bind(&c.trouble)
        .bind(c.checked_at)
        .bind(c.created_by)
        .bind(c.created_at)
        .bind(c.key_set_at)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// The secret of a connection as it is now. Nobody else changes the
    /// connection until this session ends. `None`: no such connection.
    pub async fn lock_ai_secret(&mut self, id: Uuid) -> Result<Option<Option<String>>> {
        Ok(
            sqlx::query_scalar("SELECT secret FROM ochna_ai_connections WHERE id = $1 FOR UPDATE")
                .bind(id)
                .fetch_optional(self.conn())
                .await?,
        )
    }

    pub async fn set_ai_secret(&mut self, id: Uuid, secret: &str) -> Result<()> {
        sqlx::query("UPDATE ochna_ai_connections SET secret = $2 WHERE id = $1")
            .bind(id)
            .bind(secret)
            .execute(self.conn())
            .await?;
        Ok(())
    }

    /// `false` when there is no such connection.
    pub async fn drop_ai_connection(&mut self, id: Uuid) -> Result<bool> {
        let gone = sqlx::query("DELETE FROM ochna_ai_connections WHERE id = $1")
            .bind(id)
            .execute(self.conn())
            .await?;
        Ok(gone.rows_affected() > 0)
    }

    /// These are the models of the connection now. A default among them
    /// takes the place of the one before.
    pub async fn set_ai_models(&mut self, connection: Uuid, models: &[ModelRow]) -> Result<()> {
        // Two people who choose a default at the same time take turns.
        sqlx::query("LOCK TABLE ochna_ai_models IN SHARE ROW EXCLUSIVE MODE")
            .execute(self.conn())
            .await?;
        sqlx::query("DELETE FROM ochna_ai_models WHERE connection = $1")
            .bind(connection)
            .execute(self.conn())
            .await?;
        if models.iter().any(|m| m.is_default) {
            sqlx::query("UPDATE ochna_ai_models SET is_default = false WHERE is_default")
                .execute(self.conn())
                .await?;
        }
        for m in models {
            let sql = format!(
                "INSERT INTO ochna_ai_models ({MODEL}) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"
            );
            sqlx::query(AssertSqlSafe(sql))
                .bind(connection)
                .bind(&m.model)
                .bind(&m.name)
                .bind(m.enabled)
                .bind(m.is_default)
                .bind(m.tools)
                .bind(m.context_tokens)
                .bind(m.max_output_tokens)
                .bind(&m.price)
                .execute(self.conn())
                .await?;
        }
        Ok(())
    }
}
