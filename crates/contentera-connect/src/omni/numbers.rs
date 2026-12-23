//! The numbers that were read (ADR-034): per post, per channel and summed.

use chrono::{DateTime, Utc};
use contentera_connect_macros::served;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, FromRow};
use uuid::Uuid;

use super::Result;
use crate::PostgresConnector;

/// How a summary groups deliveries (by their `sent_at`, UTC days).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupBy {
    #[default]
    Day,
    Week,
    Channel,
    Post,
    Item,
    None,
}

impl GroupBy {
    /// (key, label) SQL over the `d` rows of [`SUMMARY_ROWS`].
    fn sql(self) -> (&'static str, &'static str) {
        match self {
            GroupBy::Day => (
                "to_char(date_trunc('day', d.sent_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD')",
                "to_char(date_trunc('day', d.sent_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD')",
            ),
            GroupBy::Week => (
                "to_char(date_trunc('week', d.sent_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD')",
                "to_char(date_trunc('week', d.sent_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD')",
            ),
            GroupBy::Channel => ("d.channel_id::text", "max(d.channel_name)"),
            GroupBy::Post => ("d.post_id::text", "max(d.post_label)"),
            GroupBy::Item => (
                "COALESCE(d.source_collection || '/' || d.source_item, '')",
                "COALESCE(max(d.source_collection || '/' || d.source_item), 'Not linked to an item')",
            ),
            GroupBy::None => ("'all'", "'All'"),
        }
    }

    fn by_time(self) -> bool {
        matches!(self, GroupBy::Day | GroupBy::Week)
    }
}

/// Which sent deliveries a summary covers.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct SummaryFilter<'a> {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub channel_id: Option<Uuid>,
    #[serde(borrow)]
    pub kind: Option<&'a str>,
    #[serde(borrow)]
    pub source_collection: Option<&'a str>,
    #[serde(borrow)]
    pub source_item: Option<&'a str>,
}

/// One group. A number that no delivery of the group has is `None`.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct SummaryRow {
    pub key: String,
    pub label: String,
    pub posts: i64,
    pub deliveries: i64,
    pub views: Option<i64>,
    pub reach: Option<i64>,
    pub reactions: Option<i64>,
    pub comments: Option<i64>,
    pub shares: Option<i64>,
    pub saves: Option<i64>,
    pub platform_clicks: Option<i64>,
    pub watch_seconds: Option<i64>,
    pub tracked_clicks: Option<i64>,
    pub as_of: Option<DateTime<Utc>>,
}

/// The sent deliveries of the range with their latest metrics as columns.
const SUMMARY_ROWS: &str = "WITH d AS ( \
    SELECT d.id, d.post_id, d.channel_id, c.name AS channel_name, d.sent_at, \
           p.source_collection, p.source_item, \
           left(coalesce(nullif(p.title, ''), nullif(p.body, ''), 'Post'), 90) AS post_label, \
           l.clicks AS tracked_clicks, m.* \
    FROM ochna_omni_deliveries d \
    JOIN ochna_omni_channels c ON c.id = d.channel_id \
    JOIN ochna_omni_posts p ON p.id = d.post_id \
    LEFT JOIN ochna_omni_links l ON l.delivery_id = d.id \
    LEFT JOIN LATERAL ( \
        SELECT max(value) FILTER (WHERE metric = 'views') AS views, \
               max(value) FILTER (WHERE metric = 'reach') AS reach, \
               max(value) FILTER (WHERE metric = 'reactions') AS reactions, \
               max(value) FILTER (WHERE metric = 'comments') AS comments, \
               max(value) FILTER (WHERE metric = 'shares') AS shares, \
               max(value) FILTER (WHERE metric = 'saves') AS saves, \
               max(value) FILTER (WHERE metric = 'platform_clicks') AS platform_clicks, \
               max(value) FILTER (WHERE metric = 'watch_seconds') AS watch_seconds, \
               max(captured_at) AS as_of \
        FROM ochna_omni_metric_latest x WHERE x.delivery_id = d.id) m ON true \
    WHERE d.state = 'sent' AND d.sent_at >= $1 AND d.sent_at < $2 \
      AND ($3::uuid IS NULL OR d.channel_id = $3) AND ($4::text IS NULL OR c.kind = $4) \
      AND ($5::text IS NULL OR p.source_collection = $5) AND ($6::text IS NULL OR p.source_item = $6) \
)";

const SUMS: &str = "count(DISTINCT d.post_id)::int8 AS posts, count(*)::int8 AS deliveries, \
    sum(d.views)::int8 AS views, sum(d.reach)::int8 AS reach, sum(d.reactions)::int8 AS reactions, \
    sum(d.comments)::int8 AS comments, sum(d.shares)::int8 AS shares, sum(d.saves)::int8 AS saves, \
    sum(d.platform_clicks)::int8 AS platform_clicks, sum(d.watch_seconds)::int8 AS watch_seconds, \
    sum(d.tracked_clicks)::int8 AS tracked_clicks, max(d.as_of) AS as_of";

/// A delivery of one post with what is known about reading its numbers.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct MeasuredDelivery {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub channel: String,
    pub kind: String,
    pub metrics_status: String,
    pub state: String,
    pub external_url: Option<String>,
    pub sent_at: Option<DateTime<Utc>>,
    pub clicks: Option<i64>,
    pub last_at: Option<DateTime<Utc>>,
    pub next_at: Option<DateTime<Utc>>,
    /// Nothing more is read. `None` when nothing was planned yet.
    pub done: Option<bool>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct LatestNumber {
    pub delivery_id: Uuid,
    pub metric: String,
    pub value: i64,
    pub platform_metric: String,
    pub captured_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct PastNumber {
    pub delivery_id: Uuid,
    pub metric: String,
    pub value: i64,
    pub captured_at: DateTime<Utc>,
}

/// What is known about reading a channel's numbers.
#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct MeasuredChannel {
    pub name: String,
    pub kind: String,
    pub metrics_status: String,
    pub metrics_error: Option<String>,
    pub cap: Option<i32>,
    pub account_next_at: Option<DateTime<Utc>>,
    /// Reads made this month.
    pub used: i64,
}

#[served(Database)]
impl PostgresConnector {
    #[reads]
    pub async fn measured_deliveries(&self, post: Uuid) -> Result<Vec<MeasuredDelivery>> {
        Ok(sqlx::query_as(
            "SELECT d.id, d.channel_id, c.name AS channel, c.kind, c.metrics_status, d.state, d.external_url, \
                    d.sent_at, l.clicks, s.last_at, s.next_at, s.done, \
                    COALESCE(s.last_error, c.metrics_error) AS last_error \
             FROM ochna_omni_deliveries d JOIN ochna_omni_channels c ON c.id = d.channel_id \
             LEFT JOIN ochna_omni_links l ON l.delivery_id = d.id \
             LEFT JOIN ochna_omni_metric_schedule s ON s.delivery_id = d.id \
             WHERE d.post_id = $1 ORDER BY c.name, d.id",
        )
        .bind(post)
        .fetch_all(&self.pool)
        .await?)
    }

    #[reads]
    pub async fn latest_numbers(&self, deliveries: &[Uuid]) -> Result<Vec<LatestNumber>> {
        Ok(sqlx::query_as(
            "SELECT delivery_id, metric, value, platform_metric, captured_at \
             FROM ochna_omni_metric_latest WHERE delivery_id = ANY($1)",
        )
        .bind(deliveries)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Oldest first.
    #[reads]
    pub async fn past_numbers(&self, deliveries: &[Uuid]) -> Result<Vec<PastNumber>> {
        Ok(sqlx::query_as(
            "SELECT delivery_id, metric, value, captured_at FROM ochna_omni_metric_snapshots \
             WHERE delivery_id = ANY($1) ORDER BY captured_at, id",
        )
        .bind(deliveries)
        .fetch_all(&self.pool)
        .await?)
    }

    #[reads]
    pub async fn measured_channel(&self, id: Uuid) -> Result<Option<MeasuredChannel>> {
        Ok(sqlx::query_as(
            "SELECT c.name, c.kind, c.metrics_status, c.metrics_error, c.metrics_monthly_reads AS cap, \
                    c.account_metrics_next_at AS account_next_at, \
                    COALESCE((SELECT u.reads::int8 FROM ochna_omni_metric_usage u WHERE u.channel_id = c.id \
                              AND u.month = date_trunc('month', now() AT TIME ZONE 'UTC')::date), 0) AS used \
             FROM ochna_omni_channels c WHERE c.id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// A channel's followers during the last year, oldest first.
    #[reads]
    pub async fn followers(&self, channel: Uuid) -> Result<Vec<(i64, DateTime<Utc>)>> {
        Ok(sqlx::query_as(
            "SELECT value, captured_at FROM ochna_omni_metric_snapshots \
             WHERE channel_id = $1 AND delivery_id IS NULL AND metric = 'followers' \
               AND captured_at > now() - interval '366 days' ORDER BY captured_at, id",
        )
        .bind(channel)
        .fetch_all(&self.pool)
        .await?)
    }

    /// At most 500 groups: by time, or the ones with most reactions first.
    #[reads]
    pub async fn summarize_deliveries(
        &self,
        filter: SummaryFilter<'_>,
        group_by: GroupBy,
    ) -> Result<Vec<SummaryRow>> {
        let (key, label) = group_by.sql();
        let order = if group_by.by_time() {
            "1 ASC"
        } else {
            "coalesce(sum(d.reactions), 0) + coalesce(sum(d.comments), 0) + coalesce(sum(d.shares), 0) \
             + coalesce(sum(d.saves), 0) DESC, coalesce(sum(d.tracked_clicks), 0) DESC, 1"
        };
        // Only this module's constants go into the statement.
        let sql = format!(
            "{SUMMARY_ROWS} SELECT {key} AS key, {label} AS label, {SUMS} FROM d GROUP BY 1 ORDER BY {order} LIMIT 500"
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql))
            .bind(filter.from)
            .bind(filter.to)
            .bind(filter.channel_id)
            .bind(filter.kind)
            .bind(filter.source_collection)
            .bind(filter.source_item)
            .fetch_all(&self.pool)
            .await?)
    }
}
