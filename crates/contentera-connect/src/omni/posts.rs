//! Posts and their deliveries, one per channel.

use chrono::{DateTime, Duration, Utc};
use contentera_connect_macros::served;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow};
use uuid::Uuid;

use super::Result;
use crate::{PostgresConnector, session::OpenSession};

#[derive(Debug, Clone, Serialize, FromRow, serde::Deserialize)]
pub struct PostRecord {
    pub id: Uuid,
    pub title: Option<String>,
    pub body: String,
    pub link: Option<String>,
    pub media: Value,
    pub channel_ids: Vec<Uuid>,
    pub publish_at: Option<DateTime<Utc>>,
    pub source_collection: Option<String>,
    pub source_item: Option<String>,
    pub status: String,
    pub decision_note: Option<String>,
    pub approved_by: Option<Value>,
    pub approved_at: Option<DateTime<Utc>>,
    pub created_by: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const POST: &str = "id, title, body, link, media, channel_ids, publish_at, \
    source_collection, source_item, status, decision_note, approved_by, approved_at, \
    created_by, created_at, updated_at";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NewPostRow {
    pub id: Uuid,
    pub title: Option<String>,
    pub body: String,
    pub link: Option<String>,
    pub media: Value,
    pub channel_ids: Vec<Uuid>,
    pub publish_at: Option<DateTime<Utc>>,
    pub source_collection: Option<String>,
    pub source_item: Option<String>,
    pub created_by: Value,
}

/// All that can be edited of a post.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PostChange {
    pub title: Option<String>,
    pub body: String,
    pub link: Option<String>,
    pub media: Value,
    pub channel_ids: Vec<Uuid>,
    pub publish_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Deserialize, serde::Serialize)]
pub struct PostFilter {
    pub status: Option<String>,
    pub source_collection: Option<String>,
    pub source_item: Option<String>,
}

#[derive(Debug, Clone, Serialize, FromRow, serde::Deserialize)]
pub struct DeliveryRecord {
    pub id: Uuid,
    pub post_id: Uuid,
    pub channel_id: Uuid,
    pub state: String,
    pub attempt: i32,
    pub failures: i32,
    pub max_attempts: i32,
    pub next_attempt_at: DateTime<Utc>,
    pub deadline: DateTime<Utc>,
    pub idempotency_key: String,
    pub ambiguous: bool,
    pub external_id: Option<String>,
    pub external_url: Option<String>,
    pub sent_at: Option<DateTime<Utc>>,
    pub unpublished_at: Option<DateTime<Utc>>,
    pub last_error_class: Option<String>,
    pub last_error: Option<String>,
    pub last_error_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const DELIVERY: &str = "id, post_id, channel_id, state, attempt, failures, max_attempts, \
    next_attempt_at, deadline, idempotency_key, ambiguous, external_id, external_url, sent_at, \
    unpublished_at, last_error_class, last_error, last_error_at, created_at, updated_at";

#[derive(Debug, Clone, Serialize, FromRow, serde::Deserialize)]
pub struct AttemptRecord {
    pub id: i64,
    pub attempt: i32,
    pub node: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub outcome: String,
    pub http_status: Option<i32>,
    pub error_class: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, serde::Serialize)]
pub struct DeliveryFilter {
    pub post_id: Option<Uuid>,
    pub channel_id: Option<Uuid>,
    pub state: Option<String>,
}

/// A delivery to queue.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NewDeliveryRow {
    pub id: Uuid,
    pub post_id: Uuid,
    pub channel_id: Uuid,
    pub max_attempts: i32,
    /// Not before this time; `None` is now.
    pub publish_at: Option<DateTime<Utc>>,
    /// How long after that it is still worth sending.
    pub max_age: Duration,
    /// Stored before any call: the platform sees this key.
    pub idempotency_key: String,
    pub link: Option<TrackedLink>,
}

/// A link that is counted, and where it leads.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TrackedLink {
    pub token: Uuid,
    pub public_url: String,
    pub destination: String,
}

/// How to queue a failed delivery again.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Requeue {
    pub more_attempts: i32,
    pub max_age: Duration,
    pub idempotency_key: String,
}

#[served(Database)]
impl PostgresConnector {
    #[reads]
    pub async fn post(&self, id: Uuid) -> Result<Option<PostRecord>> {
        let sql = format!("SELECT {POST} FROM ochna_omni_posts WHERE id = $1");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// Newest first.
    #[reads]
    pub async fn posts(
        &self,
        filter: &PostFilter,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PostRecord>> {
        let sql = format!(
            "SELECT {POST} FROM ochna_omni_posts \
             WHERE ($1::text IS NULL OR status = $1) AND ($2::text IS NULL OR source_collection = $2) \
             AND ($3::text IS NULL OR source_item = $3) ORDER BY created_at DESC, id LIMIT $4 OFFSET $5"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(&filter.status)
            .bind(&filter.source_collection)
            .bind(&filter.source_item)
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await?)
    }

    /// The deliveries of one post, oldest first.
    #[reads]
    pub async fn post_deliveries(&self, post: Uuid) -> Result<Vec<DeliveryRecord>> {
        let sql = format!(
            "SELECT {DELIVERY} FROM ochna_omni_deliveries WHERE post_id = $1 ORDER BY created_at, id"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(post)
            .fetch_all(&self.pool)
            .await?)
    }

    /// Newest first.
    #[reads]
    pub async fn deliveries(
        &self,
        filter: &DeliveryFilter,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<DeliveryRecord>> {
        let sql = format!(
            "SELECT {DELIVERY} FROM ochna_omni_deliveries \
             WHERE ($1::uuid IS NULL OR post_id = $1) AND ($2::uuid IS NULL OR channel_id = $2) \
             AND ($3::text IS NULL OR state = $3) ORDER BY created_at DESC, id LIMIT $4 OFFSET $5"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(filter.post_id)
            .bind(filter.channel_id)
            .bind(&filter.state)
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await?)
    }

    #[reads]
    pub async fn delivery(&self, id: Uuid) -> Result<Option<DeliveryRecord>> {
        let sql = format!("SELECT {DELIVERY} FROM ochna_omni_deliveries WHERE id = $1");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// The attempts of one delivery, in order.
    #[reads]
    pub async fn delivery_attempts(&self, delivery: Uuid) -> Result<Vec<AttemptRecord>> {
        Ok(sqlx::query_as(
            "SELECT id, attempt, node, started_at, finished_at, outcome, http_status, error_class, message \
             FROM ochna_omni_attempts WHERE delivery_id = $1 ORDER BY id",
        )
        .bind(delivery)
        .fetch_all(&self.pool)
        .await?)
    }

    /// How many deliveries are in each state.
    #[reads]
    pub async fn count_deliveries(&self) -> Result<Vec<(String, i64)>> {
        Ok(
            sqlx::query_as("SELECT state, count(*) FROM ochna_omni_deliveries GROUP BY state")
                .fetch_all(&self.pool)
                .await?,
        )
    }
}

#[served(Session)]
impl OpenSession {
    /// It waits for approval.
    pub async fn add_post(&mut self, new: &NewPostRow) -> Result<PostRecord> {
        let sql = format!(
            "INSERT INTO ochna_omni_posts (id, title, body, link, media, channel_ids, publish_at, \
             source_collection, source_item, created_by) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             RETURNING {POST}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(new.id)
            .bind(&new.title)
            .bind(&new.body)
            .bind(&new.link)
            .bind(&new.media)
            .bind(&new.channel_ids)
            .bind(new.publish_at)
            .bind(&new.source_collection)
            .bind(&new.source_item)
            .bind(&new.created_by)
            .fetch_one(self.conn())
            .await?)
    }

    /// Read a post and hold it until the session ends.
    pub async fn lock_post(&mut self, id: Uuid) -> Result<Option<PostRecord>> {
        let sql = format!("SELECT {POST} FROM ochna_omni_posts WHERE id = $1 FOR UPDATE");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(self.conn())
            .await?)
    }

    pub async fn change_post(&mut self, id: Uuid, change: &PostChange) -> Result<PostRecord> {
        let sql = format!(
            "UPDATE ochna_omni_posts SET title = $2, body = $3, link = $4, media = $5, channel_ids = $6, \
             publish_at = $7, updated_at = now() WHERE id = $1 RETURNING {POST}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .bind(&change.title)
            .bind(&change.body)
            .bind(&change.link)
            .bind(&change.media)
            .bind(&change.channel_ids)
            .bind(change.publish_at)
            .fetch_one(self.conn())
            .await?)
    }

    /// Set the decision (`approved` or `rejected`) and who made it.
    pub async fn decide_post(
        &mut self,
        id: Uuid,
        status: &str,
        by: &Value,
        note: Option<&str>,
    ) -> Result<PostRecord> {
        let sql = format!(
            "UPDATE ochna_omni_posts SET status = $2, approved_by = $3, approved_at = now(), \
             decision_note = $4, updated_at = now() WHERE id = $1 RETURNING {POST}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .bind(status)
            .bind(by)
            .bind(note)
            .fetch_one(self.conn())
            .await?)
    }

    /// Cancel a post and those of its deliveries that did not start. Returns
    /// how many those were.
    pub async fn cancel_post(&mut self, id: Uuid) -> Result<u64> {
        let cancelled = sqlx::query(
            "UPDATE ochna_omni_deliveries SET state = 'cancelled', updated_at = now() \
             WHERE post_id = $1 AND state = 'queued'",
        )
        .bind(id)
        .execute(self.conn())
        .await?
        .rows_affected();
        sqlx::query(
            "UPDATE ochna_omni_posts SET status = 'cancelled', updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(self.conn())
        .await?;
        Ok(cancelled)
    }

    /// Change when a post goes out, and its deliveries that were never tried.
    pub async fn reschedule_post(
        &mut self,
        id: Uuid,
        publish_at: Option<DateTime<Utc>>,
        max_age: Duration,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_posts SET publish_at = $2, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(publish_at)
        .execute(self.conn())
        .await?;
        sqlx::query(
            "UPDATE ochna_omni_deliveries SET next_attempt_at = COALESCE($2, now()), \
             deadline = COALESCE($2, now()) + $3, updated_at = now() \
             WHERE post_id = $1 AND state = 'queued' AND attempt = 0",
        )
        .bind(id)
        .bind(publish_at)
        .bind(max_age)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Queue a delivery with its tracked link.
    pub async fn add_delivery(&mut self, new: &NewDeliveryRow) -> Result<()> {
        sqlx::query(
            "INSERT INTO ochna_omni_deliveries \
             (id, post_id, channel_id, max_attempts, next_attempt_at, deadline, idempotency_key) \
             VALUES ($1, $2, $3, $4, COALESCE($5, now()), COALESCE($5, now()) + $6, $7) \
             ON CONFLICT (post_id, channel_id) DO NOTHING",
        )
        .bind(new.id)
        .bind(new.post_id)
        .bind(new.channel_id)
        .bind(new.max_attempts)
        .bind(new.publish_at)
        .bind(new.max_age)
        .bind(&new.idempotency_key)
        .execute(self.conn())
        .await?;
        if let Some(link) = &new.link {
            sqlx::query(
                "INSERT INTO ochna_omni_links (token, delivery_id, public_url, destination) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(link.token)
            .bind(new.id)
            .bind(&link.public_url)
            .bind(&link.destination)
            .execute(self.conn())
            .await?;
        }
        Ok(())
    }

    /// Read a delivery and hold it until the session ends.
    pub async fn lock_delivery(&mut self, id: Uuid) -> Result<Option<DeliveryRecord>> {
        let sql = format!("SELECT {DELIVERY} FROM ochna_omni_deliveries WHERE id = $1 FOR UPDATE");
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(self.conn())
            .await?)
    }

    pub async fn post_status(&mut self, id: Uuid) -> Result<Option<String>> {
        Ok(
            sqlx::query_scalar("SELECT status FROM ochna_omni_posts WHERE id = $1")
                .bind(id)
                .fetch_optional(self.conn())
                .await?,
        )
    }

    /// Queue a failed delivery again, due now.
    pub async fn requeue_delivery(&mut self, id: Uuid, how: &Requeue) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_deliveries SET state = 'queued', max_attempts = failures + $2, next_attempt_at = now(), \
             deadline = GREATEST(deadline, now() + $3), ambiguous = false, first_ambiguous_at = NULL, \
             idempotency_key = $4, locked_by = NULL, locked_until = NULL, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(how.more_attempts)
        .bind(how.max_age)
        .bind(&how.idempotency_key)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// The delivery will not start.
    pub async fn cancel_delivery(&mut self, id: Uuid) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_deliveries SET state = 'cancelled', updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// The post was deleted from its platform.
    pub async fn set_delivery_unpublished(&mut self, id: Uuid) -> Result<()> {
        sqlx::query(
            "UPDATE ochna_omni_deliveries SET unpublished_at = now(), updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(self.conn())
        .await?;
        Ok(())
    }
}
