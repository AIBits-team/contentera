//! Post and account metrics (ADR-034): one vocabulary for every platform.
//!
//! Adapters map their platform's numbers onto [`Metric`] and keep the
//! platform's own name beside each value ([`MetricValue::platform_metric`]).
//! A metric an adapter does not list in [`MetricsSupport`] is "not available"
//! for that channel, never zero.

use std::time::Duration;

use serde::Serialize;

/// The normalised metric names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    /// Times the post was shown or played.
    Views,
    /// Distinct accounts that saw it.
    Reach,
    /// Likes, favourites and reactions of every kind.
    Reactions,
    /// Comments and replies.
    Comments,
    /// Shares, reposts, boosts, quotes.
    Shares,
    /// Bookmarks and saves.
    Saves,
    /// Link clicks as the platform counts them.
    PlatformClicks,
    /// Total watch time of a video, in seconds.
    WatchSeconds,
    /// Account level: followers, subscribers or members.
    Followers,
}

impl Metric {
    /// Every metric a post can have (account metrics are [`Metric::Followers`]).
    pub const POST: [Metric; 8] = [
        Metric::Views,
        Metric::Reach,
        Metric::Reactions,
        Metric::Comments,
        Metric::Shares,
        Metric::Saves,
        Metric::PlatformClicks,
        Metric::WatchSeconds,
    ];

    /// Summed into `engagements`.
    pub const ENGAGEMENT: [Metric; 4] = [
        Metric::Reactions,
        Metric::Comments,
        Metric::Shares,
        Metric::Saves,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Metric::Views => "views",
            Metric::Reach => "reach",
            Metric::Reactions => "reactions",
            Metric::Comments => "comments",
            Metric::Shares => "shares",
            Metric::Saves => "saves",
            Metric::PlatformClicks => "platform_clicks",
            Metric::WatchSeconds => "watch_seconds",
            Metric::Followers => "followers",
        }
    }

    pub fn parse(s: &str) -> Option<Metric> {
        Metric::POST
            .into_iter()
            .chain([Metric::Followers])
            .find(|m| m.as_str() == s)
    }
}

impl std::fmt::Display for Metric {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One number read from a platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricValue {
    pub metric: Metric,
    pub value: u64,
    /// The platform's own name for it (`favourites_count`, `post_media_view`...).
    pub platform_metric: String,
}

impl MetricValue {
    pub fn new(metric: Metric, value: u64, platform_metric: &str) -> Self {
        MetricValue {
            metric,
            value,
            platform_metric: platform_metric.to_string(),
        }
    }
}

/// The metrics of one published post. A post the platform no longer has (or
/// does not report) is simply left out of the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostMetrics {
    /// The delivery's `external_id`.
    pub external_id: String,
    pub values: Vec<MetricValue>,
}

/// What an adapter can read. `NONE` for adapters without metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetricsSupport {
    pub post: &'static [Metric],
    pub account: &'static [Metric],
    /// Most posts asked for in one [`crate::Channel::fetch_post_metrics`] call.
    pub batch: usize,
    /// Posts older than this cannot be read any more (X: non-public metrics
    /// for 30 days); `None` = no limit known.
    pub max_post_age: Option<Duration>,
    /// Default cap of reads per calendar month (UTC) when the platform charges
    /// per read; a channel may set its own (`metrics_monthly_reads`).
    pub default_monthly_reads: Option<u32>,
}

impl MetricsSupport {
    pub const NONE: MetricsSupport = MetricsSupport {
        post: &[],
        account: &[],
        batch: 1,
        max_post_age: None,
        default_monthly_reads: None,
    };

    pub fn any(&self) -> bool {
        !self.post.is_empty() || !self.account.is_empty()
    }

    /// The post metrics this channel cannot give.
    pub fn not_available(&self) -> Vec<Metric> {
        Metric::POST
            .into_iter()
            .filter(|m| !self.post.contains(m))
            .collect()
    }
}

/// When a sent delivery's metrics are read, as offsets from `sent_at`. After
/// the last one collection stops (a person can still ask for a refresh).
pub const SCHEDULE: [Duration; 6] = [
    Duration::from_secs(3600),
    Duration::from_secs(6 * 3600),
    Duration::from_secs(24 * 3600),
    Duration::from_secs(3 * 24 * 3600),
    Duration::from_secs(7 * 24 * 3600),
    Duration::from_secs(30 * 24 * 3600),
];

/// The step to wait for next, given how long ago the post was sent: the first
/// offset still in the future. `None` = the schedule is over.
pub fn next_step(age: Duration) -> Option<usize> {
    SCHEDULE.iter().position(|offset| *offset > age)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for m in Metric::POST.into_iter().chain([Metric::Followers]) {
            assert_eq!(Metric::parse(m.as_str()), Some(m));
        }
        assert_eq!(Metric::parse("engagements"), None);
    }

    #[test]
    fn schedule_decays_then_stops() {
        assert_eq!(next_step(Duration::ZERO), Some(0));
        assert_eq!(next_step(Duration::from_secs(3600)), Some(1));
        assert_eq!(next_step(Duration::from_secs(2 * 24 * 3600)), Some(3));
        assert_eq!(next_step(Duration::from_secs(31 * 24 * 3600)), None);
    }

    #[test]
    fn not_available_is_the_complement() {
        let s = MetricsSupport {
            post: &[Metric::Reactions, Metric::Shares, Metric::Comments],
            ..MetricsSupport::NONE
        };
        assert!(s.any());
        let na = s.not_available();
        assert!(na.contains(&Metric::Views) && !na.contains(&Metric::Shares));
        assert!(!MetricsSupport::NONE.any());
    }
}
