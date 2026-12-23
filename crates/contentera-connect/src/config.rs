//! What administrators configure at run time: settings and stored GraphQL
//! queries (ADR-030). Which values are allowed is decided by the server.

use contentera_connect_macros::served;
use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use contentera_query::QueryError;
use serde::Serialize;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow, PgConnection};
use uuid::Uuid;

use crate::{PostgresConnector, session::OpenSession};

type Result<T> = std::result::Result<T, QueryError>;

/// A GraphQL query that clients run by its name or by the hash of its text.
#[derive(Debug, Clone, PartialEq, Serialize, FromRow, serde::Deserialize)]
pub struct PersistedQuery {
    pub id: Uuid,
    pub name: String,
    /// Lower-case hex.
    pub sha256: String,
    pub query: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<Uuid>,
}

const COLUMNS: &str = "id, name, sha256, query, description, created_at, created_by";

async fn find(conn: &mut PgConnection, key: &str, lock: bool) -> Result<Option<PersistedQuery>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM ochna_graphql_persisted_queries \
         WHERE name = $1 OR sha256 = lower($1){}",
        if lock { " FOR UPDATE" } else { "" }
    );
    Ok(sqlx::query_as(AssertSqlSafe(sql))
        .bind(key)
        .fetch_optional(conn)
        .await?)
}

#[served(Database)]
impl PostgresConnector {
    /// The stored settings; a key without a value of its own is absent.
    #[reads]
    pub async fn settings(&self) -> Result<BTreeMap<String, Value>> {
        let rows: Vec<(String, Value)> = sqlx::query_as("SELECT key, value FROM ochna_settings")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().collect())
    }

    /// By name.
    #[reads]
    pub async fn persisted_queries(&self) -> Result<Vec<PersistedQuery>> {
        let sql = format!("SELECT {COLUMNS} FROM ochna_graphql_persisted_queries ORDER BY name");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .fetch_all(&self.pool)
            .await?)
    }

    /// `key` is a name, or a sha256 in any case.
    #[reads]
    pub async fn persisted_query(&self, key: &str) -> Result<Option<PersistedQuery>> {
        find(&mut *self.pool.acquire().await?, key, false).await
    }
}

#[served(Session)]
impl OpenSession {
    /// Store a value, or with `None` go back to the default. Returns the
    /// value that was stored before.
    pub async fn set_setting(
        &mut self,
        key: &str,
        value: Option<&Value>,
        by: Option<Uuid>,
    ) -> Result<Option<Value>> {
        let conn = self.conn();
        let before =
            sqlx::query_scalar("SELECT value FROM ochna_settings WHERE key = $1 FOR UPDATE")
                .bind(key)
                .fetch_optional(&mut *conn)
                .await?;
        let change = match value {
            Some(v) => sqlx::query(
                "INSERT INTO ochna_settings (key, value, updated_by) VALUES ($1, $2, $3) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, \
                 updated_at = now(), updated_by = EXCLUDED.updated_by",
            )
            .bind(key)
            .bind(v)
            .bind(by),
            None => sqlx::query("DELETE FROM ochna_settings WHERE key = $1").bind(key),
        };
        change.execute(conn).await?;
        Ok(before)
    }

    /// `None` when the name or the text is stored already.
    pub async fn add_persisted_query(
        &mut self,
        name: &str,
        sha256: &str,
        query: &str,
        description: Option<&str>,
        by: Option<Uuid>,
    ) -> Result<Option<PersistedQuery>> {
        let sql = format!(
            "INSERT INTO ochna_graphql_persisted_queries \
             (id, name, sha256, query, description, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING RETURNING {COLUMNS}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(Uuid::new_v4())
            .bind(name)
            .bind(sha256)
            .bind(query)
            .bind(description)
            .bind(by)
            .fetch_optional(self.conn())
            .await?)
    }

    /// Delete a query by its name or hash. Returns what it was.
    pub async fn drop_persisted_query(&mut self, key: &str) -> Result<Option<PersistedQuery>> {
        let conn = self.conn();
        let Some(q) = find(conn, key, true).await? else {
            return Ok(None);
        };
        sqlx::query("DELETE FROM ochna_graphql_persisted_queries WHERE id = $1")
            .bind(q.id)
            .execute(conn)
            .await?;
        Ok(Some(q))
    }
}
