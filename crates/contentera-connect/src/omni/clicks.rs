//! Clicks on tracked links. A visitor is only known as a hash, which is
//! dropped after two days.

use chrono::NaiveDate;
use contentera_connect_macros::served;
use serde_json::Value;
use uuid::Uuid;

use super::Result;
use crate::{PostgresConnector, session::OpenSession};

#[served(Database)]
impl PostgresConnector {
    /// Where the link of a published delivery goes.
    #[reads]
    pub async fn link_destination(&self, token: Uuid) -> Result<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT l.destination FROM ochna_omni_links l JOIN ochna_omni_deliveries d ON d.id = l.delivery_id \
             WHERE l.token = $1 AND d.state IN ('sending', 'sent')",
        )
        .bind(token)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Drop the visitor hashes older than yesterday (UTC). Returns how many.
    pub async fn purge_visitors(&self) -> Result<u64> {
        let done = sqlx::query(
            "DELETE FROM ochna_omni_click_visitors WHERE day < (now() AT TIME ZONE 'UTC')::date - 1",
        )
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected())
    }

    /// Clicks in total, the ten best channels and posts, and the last 30 days.
    #[reads]
    pub async fn click_report(&self) -> Result<Value> {
        Ok(sqlx::query_scalar(
            "WITH totals AS (
               SELECT d.channel_id, d.post_id, l.clicks, l.previews FROM ochna_omni_links l
               JOIN ochna_omni_deliveries d ON d.id = l.delivery_id WHERE d.sent_at IS NOT NULL
             )
             SELECT jsonb_build_object(
               'total', COALESCE(sum(clicks), 0), 'previews', COALESCE(sum(previews), 0), 'links', count(*),
               'channels', COALESCE((SELECT jsonb_agg(c) FROM (
                 SELECT channel_id AS id, sum(clicks) AS clicks FROM totals
                 GROUP BY channel_id ORDER BY clicks DESC, channel_id LIMIT 10
               ) c), '[]'),
               'posts', COALESCE((SELECT jsonb_agg(p) FROM (
                 SELECT t.post_id AS id, left(coalesce(nullif(p.title, ''), nullif(p.body, ''), 'Linked post'), 90) AS label, t.clicks
                 FROM (SELECT post_id, sum(clicks) AS clicks FROM totals
                       GROUP BY post_id ORDER BY clicks DESC, post_id LIMIT 10) t
                 JOIN ochna_omni_posts p ON p.id = t.post_id ORDER BY t.clicks DESC, t.post_id
               ) p), '[]'),
               'days', COALESCE((SELECT jsonb_agg(x ORDER BY x.day) FROM (
                 SELECT day, sum(clicks)::int8 AS clicks, sum(unique_visitors)::int8 AS unique_visitors, sum(previews)::int8 AS previews
                 FROM ochna_omni_click_days WHERE day > (now() AT TIME ZONE 'UTC')::date - 30 GROUP BY day
               ) x), '[]')
             ) FROM totals",
        )
        .fetch_one(&self.pool)
        .await?)
    }
}

#[served(Session)]
impl OpenSession {
    /// The day clicks are counted for now (UTC, by the database's clock).
    pub async fn click_day(&mut self) -> Result<NaiveDate> {
        Ok(
            sqlx::query_scalar("SELECT (now() AT TIME ZONE 'UTC')::date")
                .fetch_one(self.conn())
                .await?,
        )
    }

    /// Count a robot that looked at the link.
    pub async fn count_preview(&mut self, token: Uuid, day: NaiveDate) -> Result<()> {
        sqlx::query("UPDATE ochna_omni_links SET previews = previews + 1 WHERE token = $1")
            .bind(token)
            .execute(self.conn())
            .await?;
        sqlx::query(
            "INSERT INTO ochna_omni_click_days (token, day, previews) VALUES ($1, $2, 1) \
             ON CONFLICT (token, day) DO UPDATE SET previews = ochna_omni_click_days.previews + 1",
        )
        .bind(token)
        .bind(day)
        .execute(self.conn())
        .await?;
        Ok(())
    }

    /// Count a click. `visitor` is a hash that is the same for one visitor
    /// during one day.
    pub async fn count_click(&mut self, token: Uuid, day: NaiveDate, visitor: &[u8]) -> Result<()> {
        let new_visitor = sqlx::query(
            "INSERT INTO ochna_omni_click_visitors (token, day, visitor) VALUES ($1, $2, $3) \
             ON CONFLICT DO NOTHING",
        )
        .bind(token)
        .bind(day)
        .bind(visitor)
        .execute(self.conn())
        .await?
        .rows_affected() as i64;
        sqlx::query("UPDATE ochna_omni_links SET clicks = clicks + 1 WHERE token = $1")
            .bind(token)
            .execute(self.conn())
            .await?;
        sqlx::query(
            "INSERT INTO ochna_omni_click_days (token, day, clicks, unique_visitors) VALUES ($1, $2, 1, $3) \
             ON CONFLICT (token, day) DO UPDATE SET clicks = ochna_omni_click_days.clicks + 1, \
               unique_visitors = ochna_omni_click_days.unique_visitors + EXCLUDED.unique_visitors",
        )
        .bind(token)
        .bind(day)
        .bind(new_visitor)
        .execute(self.conn())
        .await?;
        Ok(())
    }
}
