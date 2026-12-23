//! Reading the numbers (ADR-034): per post, per channel, summaries and the
//! refresh of one delivery. Permission checks are the caller's job
//! ([`crate::Access::analytics_read`]; refresh also needs the publish ability).
//!
//! Values are the latest read per delivery. A metric the channel's platform
//! does not give is `null` and listed in `not_available`; a sum over several
//! deliveries adds only the deliveries that have the metric.

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use crate::{
    Caller, Omni, OmniError, Result,
    adapters::Adapters,
    channel::Kind,
    metrics::{Metric, MetricsSupport},
    service::{DELIVERIES_COLLECTION, actions},
};

/// How a summary groups deliveries (by their `sent_at`, UTC days).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, serde::Serialize)]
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

/// Filters of a summary. `to` defaults to now, `from` to 30 days before `to`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SummaryQuery {
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub channel_id: Option<Uuid>,
    pub kind: Option<String>,
    pub source_collection: Option<String>,
    pub source_item: Option<String>,
    #[serde(default)]
    pub group_by: GroupBy,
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
    sum(d.views)::int8, sum(d.reach)::int8, sum(d.reactions)::int8, sum(d.comments)::int8, \
    sum(d.shares)::int8, sum(d.saves)::int8, sum(d.platform_clicks)::int8, sum(d.watch_seconds)::int8, \
    sum(d.tracked_clicks)::int8, max(d.as_of)";

/// The columns of a CSV export, in order.
pub const CSV_COLUMNS: [&str; 16] = [
    "key",
    "label",
    "posts",
    "deliveries",
    "views",
    "reach",
    "reactions",
    "comments",
    "shares",
    "saves",
    "platform_clicks",
    "watch_seconds",
    "engagements",
    "engagement_rate",
    "tracked_clicks",
    "as_of",
];

type SumRow = (
    String,
    String,
    i64,
    i64,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<DateTime<Utc>>,
);

/// The metric columns of a summary row, the derived numbers added.
fn sum_json(r: &SumRow) -> Value {
    let metrics = [
        ("views", r.4),
        ("reach", r.5),
        ("reactions", r.6),
        ("comments", r.7),
        ("shares", r.8),
        ("saves", r.9),
        ("platform_clicks", r.10),
        ("watch_seconds", r.11),
    ];
    let mut out = Map::new();
    out.insert("key".into(), json!(r.0));
    out.insert("label".into(), json!(r.1));
    out.insert("posts".into(), json!(r.2));
    out.insert("deliveries".into(), json!(r.3));
    for (k, v) in metrics {
        out.insert(k.into(), json!(v));
    }
    derive(&mut out);
    out.insert("tracked_clicks".into(), json!(r.12));
    out.insert("as_of".into(), json!(r.13));
    Value::Object(out)
}

/// `engagements` (reactions + comments + shares + saves, `null` when none
/// is known) and `engagement_rate` (engagements / views).
fn derive(m: &mut Map<String, Value>) {
    let parts: Vec<i64> = Metric::ENGAGEMENT
        .iter()
        .filter_map(|k| m.get(k.as_str()).and_then(Value::as_i64))
        .collect();
    let engagements = (!parts.is_empty()).then(|| parts.iter().sum::<i64>());
    let rate = match (engagements, m.get("views").and_then(Value::as_i64)) {
        (Some(e), Some(v)) if v > 0 => Some(((e as f64 / v as f64) * 10_000.0).round() / 10_000.0),
        _ => None,
    };
    m.insert("engagements".into(), json!(engagements));
    m.insert("engagement_rate".into(), json!(rate));
}

fn support_of(kind: &str) -> MetricsSupport {
    Kind::parse(kind)
        .map(Adapters::metrics_support)
        .unwrap_or(MetricsSupport::NONE)
}

impl Omni {
    /// Per delivery of one post: latest values, what is not available, when
    /// it was read and is read next, tracked clicks and the history.
    pub async fn post_analytics(&self, post_id: Uuid) -> Result<Value> {
        let exists: Option<(Uuid,)> =
            sqlx::query_as("SELECT id FROM ochna_omni_posts WHERE id = $1")
                .bind(post_id)
                .fetch_optional(self.db.pool())
                .await?;
        if exists.is_none() {
            return Err(OmniError::NotFound("post"));
        }
        #[allow(clippy::type_complexity)]
        let rows: Vec<(
            Uuid,
            Uuid,
            String,
            String,
            String,
            String,
            Option<String>,
            Option<DateTime<Utc>>,
            Option<i64>,
            Option<DateTime<Utc>>,
            Option<DateTime<Utc>>,
            Option<bool>,
            Option<String>,
        )> = sqlx::query_as(
            "SELECT d.id, d.channel_id, c.name, c.kind, c.metrics_status, d.state, d.external_url, d.sent_at, \
                    l.clicks, s.last_at, s.next_at, s.done, COALESCE(s.last_error, c.metrics_error) \
             FROM ochna_omni_deliveries d JOIN ochna_omni_channels c ON c.id = d.channel_id \
             LEFT JOIN ochna_omni_links l ON l.delivery_id = d.id \
             LEFT JOIN ochna_omni_metric_schedule s ON s.delivery_id = d.id \
             WHERE d.post_id = $1 ORDER BY c.name, d.id",
        )
        .bind(post_id)
        .fetch_all(self.db.pool())
        .await?;
        let ids: Vec<Uuid> = rows.iter().map(|r| r.0).collect();
        let latest: Vec<(Uuid, String, i64, String, DateTime<Utc>)> = sqlx::query_as(
            "SELECT delivery_id, metric, value, platform_metric, captured_at \
             FROM ochna_omni_metric_latest WHERE delivery_id = ANY($1)",
        )
        .bind(&ids)
        .fetch_all(self.db.pool())
        .await?;
        let series: Vec<(Uuid, String, i64, DateTime<Utc>)> = sqlx::query_as(
            "SELECT delivery_id, metric, value, captured_at FROM ochna_omni_metric_snapshots \
             WHERE delivery_id = ANY($1) ORDER BY captured_at, id",
        )
        .bind(&ids)
        .fetch_all(self.db.pool())
        .await?;
        let mut deliveries = Vec::new();
        let mut totals = Map::new();
        for r in &rows {
            let support = support_of(&r.3);
            let mut metrics = Map::new();
            let mut platform = Map::new();
            let mut as_of: Option<DateTime<Utc>> = None;
            for m in Metric::POST {
                metrics.insert(m.as_str().into(), Value::Null);
            }
            for (_, metric, value, pm, at) in latest.iter().filter(|l| l.0 == r.0) {
                metrics.insert(metric.clone(), json!(value));
                platform.insert(metric.clone(), json!(pm));
                as_of = as_of.max(Some(*at));
                let t = totals.entry(metric.clone()).or_insert(json!(0));
                *t = json!(t.as_i64().unwrap_or(0) + value);
            }
            derive(&mut metrics);
            if let Some(c) = r.8 {
                let t = totals.entry("tracked_clicks").or_insert(json!(0));
                *t = json!(t.as_i64().unwrap_or(0) + c);
            }
            let history: Vec<Value> = series
                .iter()
                .filter(|s| s.0 == r.0)
                .map(|s| json!({ "metric": s.1, "value": s.2, "at": s.3 }))
                .collect();
            deliveries.push(json!({
                "delivery_id": r.0,
                "channel": { "id": r.1, "name": r.2, "kind": r.3, "metrics_status": r.4 },
                "state": r.5,
                "external_url": r.6,
                "sent_at": r.7,
                "metrics": metrics,
                "platform_metrics": platform,
                "tracked_clicks": r.8,
                "not_available": support.not_available(),
                "as_of": as_of,
                "last_read_at": r.9,
                "next_read_at": if r.11 == Some(false) { json!(r.10) } else { Value::Null },
                "collection": match (support.post.is_empty(), r.11) {
                    (true, _) => "not_supported",
                    (false, None) if r.7.is_none() => "not_sent",
                    (false, None) => "pending",
                    (false, Some(false)) => "active",
                    (false, Some(true)) => "finished",
                },
                "last_error": r.12,
                "history": history,
            }));
        }
        let mut totals_obj = Map::new();
        for m in Metric::POST {
            totals_obj.insert(
                m.as_str().into(),
                totals.get(m.as_str()).cloned().unwrap_or(Value::Null),
            );
        }
        derive(&mut totals_obj);
        totals_obj.insert(
            "tracked_clicks".into(),
            totals.get("tracked_clicks").cloned().unwrap_or(Value::Null),
        );
        Ok(json!({ "post_id": post_id, "totals": totals_obj, "deliveries": deliveries }))
    }

    /// Totals and rows grouped as asked, over deliveries sent in the range.
    pub async fn analytics_summary(&self, q: &SummaryQuery) -> Result<Value> {
        let to = q.to.unwrap_or_else(Utc::now);
        let from = q.from.unwrap_or(to - ChronoDuration::days(30));
        if from >= to {
            return Err(OmniError::invalid("from must be before to"));
        }
        if to - from > ChronoDuration::days(366) {
            return Err(OmniError::invalid("the range may cover at most 366 days"));
        }
        if let Some(k) = &q.kind
            && Kind::parse(k).is_none()
        {
            return Err(OmniError::invalid("unknown channel kind"));
        }
        let rows = self.summary_rows(q, from, to, q.group_by).await?;
        let totals = self
            .summary_rows(q, from, to, GroupBy::None)
            .await?
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                json!({ "key": "all", "label": "All", "posts": 0, "deliveries": 0,
                         "views": null, "reach": null, "reactions": null, "comments": null,
                         "shares": null, "saves": null, "platform_clicks": null, "watch_seconds": null,
                         "engagements": null, "engagement_rate": null, "tracked_clicks": null, "as_of": null })
            });
        Ok(json!({
            "from": from,
            "to": to,
            "group_by": q.group_by,
            "totals": totals,
            "rows": rows,
        }))
    }

    async fn summary_rows(
        &self,
        q: &SummaryQuery,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        group_by: GroupBy,
    ) -> Result<Vec<Value>> {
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
        let rows: Vec<SumRow> = sqlx::query_as(AssertSqlSafe(sql))
            .bind(from)
            .bind(to)
            .bind(q.channel_id)
            .bind(&q.kind)
            .bind(&q.source_collection)
            .bind(&q.source_item)
            .fetch_all(self.db.pool())
            .await?;
        Ok(rows.iter().map(sum_json).collect())
    }

    /// One channel: what it reports, followers over time, averages per post
    /// over the last 30 days and this month's reads against the cap.
    pub async fn channel_analytics(&self, channel_id: Uuid) -> Result<Value> {
        #[allow(clippy::type_complexity)]
        let ch: Option<(String, String, String, Option<String>, Option<i32>, Option<DateTime<Utc>>, i64)> =
            sqlx::query_as(
                "SELECT c.name, c.kind, c.metrics_status, c.metrics_error, c.metrics_monthly_reads, \
                        c.account_metrics_next_at, \
                        COALESCE((SELECT u.reads::int8 FROM ochna_omni_metric_usage u WHERE u.channel_id = c.id \
                                  AND u.month = date_trunc('month', now() AT TIME ZONE 'UTC')::date), 0) \
                 FROM ochna_omni_channels c WHERE c.id = $1",
            )
            .bind(channel_id)
            .fetch_optional(self.db.pool())
            .await?;
        let (name, kind, status, error, cap, account_next, used) =
            ch.ok_or(OmniError::NotFound("channel"))?;
        let support = support_of(&kind);
        let followers: Vec<(i64, DateTime<Utc>)> = sqlx::query_as(
            "SELECT value, captured_at FROM ochna_omni_metric_snapshots \
             WHERE channel_id = $1 AND delivery_id IS NULL AND metric = 'followers' \
               AND captured_at > now() - interval '366 days' ORDER BY captured_at, id",
        )
        .bind(channel_id)
        .fetch_all(self.db.pool())
        .await?;
        let q = SummaryQuery {
            channel_id: Some(channel_id),
            ..Default::default()
        };
        let to = Utc::now();
        let last30 = self
            .summary_rows(&q, to - ChronoDuration::days(30), to, GroupBy::None)
            .await?
            .into_iter()
            .next();
        let averages = last30.map(|t| {
            let n = t["deliveries"].as_i64().unwrap_or(0).max(1) as f64;
            let mut avg = Map::new();
            for k in Metric::POST
                .iter()
                .map(|m| m.as_str())
                .chain(["engagements", "tracked_clicks"])
            {
                avg.insert(
                    k.into(),
                    json!(
                        t[k].as_i64()
                            .map(|v| ((v as f64 / n) * 10.0).round() / 10.0)
                    ),
                );
            }
            json!({ "deliveries": t["deliveries"], "per_post": avg })
        });
        let cap = cap
            .map(i64::from)
            .or(support.default_monthly_reads.map(i64::from));
        Ok(json!({
            "channel": { "id": channel_id, "name": name, "kind": kind },
            "metrics_status": status,
            "metrics_error": error,
            "post_metrics": support.post,
            "account_metrics": support.account,
            "not_available": support.not_available(),
            "followers": followers.last().map(|f| f.0),
            "followers_series": followers.iter().map(|f| json!({ "value": f.0, "at": f.1 })).collect::<Vec<_>>(),
            "next_account_read_at": account_next,
            "last_30_days": averages,
            "reads_this_month": used,
            "monthly_read_cap": cap,
        }))
    }

    /// Ask for a delivery's metrics to be read at the next pass. At most once
    /// per `metrics_refresh_interval`; needs the publish ability.
    pub async fn refresh_metrics(&self, caller: &Caller, delivery_id: Uuid) -> Result<Value> {
        if !caller.can_approve {
            return Err(OmniError::Forbidden(
                "refreshing metrics needs the publish ability".into(),
            ));
        }
        let mut tx = self.db.pool().begin().await?;
        #[allow(clippy::type_complexity)]
        let row: Option<(Uuid, String, String, String, Option<String>, Option<DateTime<Utc>>, Option<DateTime<Utc>>)> =
            sqlx::query_as(
                "SELECT d.channel_id, c.kind, c.metrics_status, d.state, d.external_id, d.unpublished_at, s.last_at \
                 FROM ochna_omni_deliveries d JOIN ochna_omni_channels c ON c.id = d.channel_id \
                 LEFT JOIN ochna_omni_metric_schedule s ON s.delivery_id = d.id \
                 WHERE d.id = $1 FOR UPDATE OF d",
            )
            .bind(delivery_id)
            .fetch_optional(&mut *tx)
            .await?;
        let (channel_id, kind, status, state, external_id, unpublished, last_at) =
            row.ok_or(OmniError::NotFound("delivery"))?;
        if support_of(&kind).post.is_empty() {
            return Err(OmniError::invalid(
                "this channel's platform reports no post metrics",
            ));
        }
        if state != "sent" || external_id.is_none() || unpublished.is_some() {
            return Err(OmniError::conflict(
                "only a published delivery has metrics to read",
            ));
        }
        if status != "ok" {
            return Err(OmniError::conflict(
                "the channel may not read metrics; connect it again with a token that may read statistics",
            ));
        }
        let wait = ChronoDuration::from_std(self.cfg.metrics_refresh_interval)
            .unwrap_or(ChronoDuration::minutes(15));
        if let Some(at) = last_at
            && at + wait > Utc::now()
        {
            return Err(OmniError::conflict(format!(
                "the metrics were read at {}; refresh again after {}",
                at.to_rfc3339(),
                (at + wait).to_rfc3339()
            )));
        }
        sqlx::query(
            "INSERT INTO ochna_omni_metric_schedule (delivery_id, channel_id, next_at) VALUES ($1, $2, now()) \
             ON CONFLICT (delivery_id) DO UPDATE SET next_at = now(), done = false, failures = 0",
        )
        .bind(delivery_id)
        .bind(channel_id)
        .execute(&mut *tx)
        .await?;
        self.log_on(
            &mut tx,
            caller.actor,
            caller.ip.clone(),
            actions::METRICS_REFRESH,
            DELIVERIES_COLLECTION,
            delivery_id,
            json!({ "channel": channel_id }),
        )
        .await?;
        contentera_connect::omni::signal_on(&mut tx).await?;
        tx.commit().await?;
        Ok(json!({ "delivery_id": delivery_id, "queued": true }))
    }

    /// Record a CSV export in the activity log (what was exported, not the data).
    pub async fn record_analytics_export(&self, caller: &Caller, q: &SummaryQuery) -> Result<()> {
        let mut conn = self.db.pool().acquire().await?;
        self.log_on(
            &mut conn,
            caller.actor,
            caller.ip.clone(),
            actions::ANALYTICS_EXPORT,
            crate::authz::ANALYTICS,
            Uuid::nil(),
            json!({ "from": q.from, "to": q.to, "group_by": q.group_by, "channel": q.channel_id,
                    "kind": q.kind, "source_collection": q.source_collection, "source_item": q.source_item }),
        )
        .await
    }
}
