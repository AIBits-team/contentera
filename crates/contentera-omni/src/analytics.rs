//! Reading the numbers (ADR-034): per post, per channel, summaries and the
//! refresh of one delivery. Permission checks are the caller's job
//! ([`crate::Access::analytics_read`]; refresh also needs the publish ability).
//!
//! Values are the latest read per delivery. A metric the channel's platform
//! does not give is `null` and listed in `not_available`; a sum over several
//! deliveries adds only the deliveries that have the metric.

use chrono::{DateTime, Duration as ChronoDuration, Utc};
pub use contentera_connect::omni::GroupBy;
use contentera_connect::omni::{SummaryFilter, SummaryRow};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    Caller, Omni, OmniError, Result,
    adapters::Adapters,
    channel::Kind,
    metrics::{Metric, MetricsSupport},
    service::{DELIVERIES_COLLECTION, actions},
};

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

/// The metric columns of a summary row, the derived numbers added.
fn sum_json(r: &SummaryRow) -> Value {
    let metrics = [
        ("views", r.views),
        ("reach", r.reach),
        ("reactions", r.reactions),
        ("comments", r.comments),
        ("shares", r.shares),
        ("saves", r.saves),
        ("platform_clicks", r.platform_clicks),
        ("watch_seconds", r.watch_seconds),
    ];
    let mut out = Map::new();
    out.insert("key".into(), json!(r.key));
    out.insert("label".into(), json!(r.label));
    out.insert("posts".into(), json!(r.posts));
    out.insert("deliveries".into(), json!(r.deliveries));
    for (k, v) in metrics {
        out.insert(k.into(), json!(v));
    }
    derive(&mut out);
    out.insert("tracked_clicks".into(), json!(r.tracked_clicks));
    out.insert("as_of".into(), json!(r.as_of));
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
        if self.db.post(post_id).await?.is_none() {
            return Err(OmniError::NotFound("post"));
        }
        let rows = self.db.measured_deliveries(post_id).await?;
        let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
        let latest = self.db.latest_numbers(&ids).await?;
        let series = self.db.past_numbers(&ids).await?;
        let mut deliveries = Vec::new();
        let mut totals = Map::new();
        for r in &rows {
            let support = support_of(&r.kind);
            let mut metrics = Map::new();
            let mut platform = Map::new();
            let mut as_of: Option<DateTime<Utc>> = None;
            for m in Metric::POST {
                metrics.insert(m.as_str().into(), Value::Null);
            }
            for l in latest.iter().filter(|l| l.delivery_id == r.id) {
                metrics.insert(l.metric.clone(), json!(l.value));
                platform.insert(l.metric.clone(), json!(l.platform_metric));
                as_of = as_of.max(Some(l.captured_at));
                let t = totals.entry(l.metric.clone()).or_insert(json!(0));
                *t = json!(t.as_i64().unwrap_or(0) + l.value);
            }
            derive(&mut metrics);
            if let Some(c) = r.clicks {
                let t = totals.entry("tracked_clicks").or_insert(json!(0));
                *t = json!(t.as_i64().unwrap_or(0) + c);
            }
            let history: Vec<Value> = series
                .iter()
                .filter(|s| s.delivery_id == r.id)
                .map(|s| json!({ "metric": s.metric, "value": s.value, "at": s.captured_at }))
                .collect();
            deliveries.push(json!({
                "delivery_id": r.id,
                "channel": { "id": r.channel_id, "name": r.channel, "kind": r.kind, "metrics_status": r.metrics_status },
                "state": r.state,
                "external_url": r.external_url,
                "sent_at": r.sent_at,
                "metrics": metrics,
                "platform_metrics": platform,
                "tracked_clicks": r.clicks,
                "not_available": support.not_available(),
                "as_of": as_of,
                "last_read_at": r.last_at,
                "next_read_at": if r.done == Some(false) { json!(r.next_at) } else { Value::Null },
                "collection": match (support.post.is_empty(), r.done) {
                    (true, _) => "not_supported",
                    (false, None) if r.sent_at.is_none() => "not_sent",
                    (false, None) => "pending",
                    (false, Some(false)) => "active",
                    (false, Some(true)) => "finished",
                },
                "last_error": r.last_error,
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
        let filter = SummaryFilter {
            from,
            to,
            channel_id: q.channel_id,
            kind: q.kind.as_deref(),
            source_collection: q.source_collection.as_deref(),
            source_item: q.source_item.as_deref(),
        };
        let rows = self.db.summarize_deliveries(filter, group_by).await?;
        Ok(rows.iter().map(sum_json).collect())
    }

    /// One channel: what it reports, followers over time, averages per post
    /// over the last 30 days and this month's reads against the cap.
    pub async fn channel_analytics(&self, channel_id: Uuid) -> Result<Value> {
        let ch = self
            .db
            .measured_channel(channel_id)
            .await?
            .ok_or(OmniError::NotFound("channel"))?;
        let support = support_of(&ch.kind);
        let followers = self.db.followers(channel_id).await?;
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
        let cap = ch
            .cap
            .map(i64::from)
            .or(support.default_monthly_reads.map(i64::from));
        Ok(json!({
            "channel": { "id": channel_id, "name": ch.name, "kind": ch.kind },
            "metrics_status": ch.metrics_status,
            "metrics_error": ch.metrics_error,
            "post_metrics": support.post,
            "account_metrics": support.account,
            "not_available": support.not_available(),
            "followers": followers.last().map(|f| f.0),
            "followers_series": followers.iter().map(|f| json!({ "value": f.0, "at": f.1 })).collect::<Vec<_>>(),
            "next_account_read_at": ch.account_next_at,
            "last_30_days": averages,
            "reads_this_month": ch.used,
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
        let mut session = self.db.session().await?;
        let row = session
            .lock_reading(delivery_id)
            .await?
            .ok_or(OmniError::NotFound("delivery"))?;
        if support_of(&row.kind).post.is_empty() {
            return Err(OmniError::invalid(
                "this channel's platform reports no post metrics",
            ));
        }
        if row.state != "sent" || row.external_id.is_none() || row.unpublished_at.is_some() {
            return Err(OmniError::conflict(
                "only a published delivery has metrics to read",
            ));
        }
        if row.metrics_status != "ok" {
            return Err(OmniError::conflict(
                "the channel may not read metrics; connect it again with a token that may read statistics",
            ));
        }
        let wait = ChronoDuration::from_std(self.cfg.metrics_refresh_interval)
            .unwrap_or(ChronoDuration::minutes(15));
        if let Some(at) = row.last_at
            && at + wait > Utc::now()
        {
            return Err(OmniError::conflict(format!(
                "the metrics were read at {}; refresh again after {}",
                at.to_rfc3339(),
                (at + wait).to_rfc3339()
            )));
        }
        session.read_soon(delivery_id, row.channel_id).await?;
        self.log(
            &mut session,
            caller,
            actions::METRICS_REFRESH,
            DELIVERIES_COLLECTION,
            delivery_id,
            json!({ "channel": row.channel_id }),
        )
        .await?;
        session.signal_deliveries().await?;
        session.commit().await?;
        Ok(json!({ "delivery_id": delivery_id, "queued": true }))
    }

    /// Record a CSV export in the activity log (what was exported, not the data).
    pub async fn record_analytics_export(&self, caller: &Caller, q: &SummaryQuery) -> Result<()> {
        let mut session = self.db.session().await?;
        self.log(
            &mut session,
            caller,
            actions::ANALYTICS_EXPORT,
            crate::authz::ANALYTICS,
            Uuid::nil(),
            json!({ "from": q.from, "to": q.to, "group_by": q.group_by, "channel": q.channel_id,
                    "kind": q.kind, "source_collection": q.source_collection, "source_item": q.source_item }),
        )
        .await?;
        session.commit().await?;
        Ok(())
    }
}
