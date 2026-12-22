//! Omni analytics (ADR-034) against PostgreSQL and the Mastodon mock: the
//! decaying schedule, the lease, publishing first, a missing permission, the
//! monthly read cap and the summaries.
//!
//! Needs `TEST_DATABASE_URL` (see `crates/scripts/test-pg.sh`).

mod common;

use chrono::{DateTime, Utc};
use common::*;
use contentera_omni::{ChannelPatch, GroupBy, OmniError, SummaryQuery};
use serde_json::json;
use uuid::Uuid;

const NODE: &str = "node-a";

/// A post sent to Mastodon (and only there); returns (post, delivery, external id).
async fn sent(env: &Env, body: &str) -> (Uuid, Uuid, String) {
    let post = env.published_post(vec![env.ms_ch], body).await;
    env.omni.tick(NODE).await.unwrap();
    let d = env.delivery(post, env.ms_ch).await.delivery;
    assert_eq!(d.state, "sent");
    (post, d.id, d.external_id.unwrap())
}

/// Make every schedule row due (as if its time had come).
async fn due(env: &Env) {
    sqlx::query("UPDATE ochna_omni_metric_schedule SET next_at = now() WHERE NOT done")
        .execute(&env.db.pool)
        .await
        .unwrap();
}

/// Pretend the delivery was sent `hours` ago.
async fn age(env: &Env, delivery: Uuid, hours: i64) {
    sqlx::query(
        "UPDATE ochna_omni_deliveries SET sent_at = now() - make_interval(hours => $2) WHERE id = $1",
    )
    .bind(delivery)
    .bind(hours as i32)
    .execute(&env.db.pool)
    .await
    .unwrap();
}

async fn schedule(env: &Env, delivery: Uuid) -> (i16, DateTime<Utc>, bool, i32) {
    sqlx::query_as(
        "SELECT step, next_at, done, failures FROM ochna_omni_metric_schedule WHERE delivery_id = $1",
    )
    .bind(delivery)
    .fetch_one(&env.db.pool)
    .await
    .unwrap()
}

async fn snapshots(env: &Env, delivery: Uuid) -> i64 {
    let (n,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM ochna_omni_metric_snapshots WHERE delivery_id = $1")
            .bind(delivery)
            .fetch_one(&env.db.pool)
            .await
            .unwrap();
    n
}

#[tokio::test]
async fn sent_posts_are_read_on_a_decaying_schedule() {
    let env = Env::new().await;
    env.ms.set_followers(120);
    let (post, delivery, ext) = sent(&env, "Hello analytics").await;
    // Seeded at the first pass, due an hour after sending: nothing read yet.
    assert_eq!(
        env.omni.collect_metrics(NODE).await.unwrap(),
        1,
        "followers only"
    );
    let (step, next_at, done, _) = schedule(&env, delivery).await;
    assert_eq!((step, done), (0, false));
    assert!(next_at > Utc::now() + chrono::Duration::minutes(59));
    assert_eq!(env.ms.metric_reads(), 0);

    env.ms.set_counts(&ext, 5, 2, 1);
    age(&env, delivery, 2).await;
    due(&env).await;
    assert_eq!(env.omni.collect_metrics(NODE).await.unwrap(), 1);
    assert_eq!(env.ms.metric_reads(), 1);
    let a = env.omni.post_analytics(post).await.unwrap();
    let d = &a["deliveries"][0];
    assert_eq!(d["metrics"]["reactions"], 5);
    assert_eq!(d["metrics"]["shares"], 2);
    assert_eq!(d["metrics"]["comments"], 1);
    assert_eq!(d["metrics"]["views"], json!(null), "Mastodon has no views");
    assert_eq!(d["metrics"]["engagements"], 8);
    assert!(
        d["not_available"]
            .as_array()
            .unwrap()
            .contains(&json!("views"))
    );
    assert_eq!(d["platform_metrics"]["reactions"], "favourites_count");
    assert_eq!(d["collection"], "active");
    assert_eq!(a["totals"]["engagements"], 8);
    // Two hours after sending, the next read is the 6-hour one.
    let (step, next_at, _, _) = schedule(&env, delivery).await;
    assert_eq!(step, 1);
    let sent_at = env
        .delivery(post, env.ms_ch)
        .await
        .delivery
        .sent_at
        .unwrap();
    assert_eq!(next_at, sent_at + chrono::Duration::hours(6));
    assert_eq!(snapshots(&env, delivery).await, 3);

    // A second read with one changed value adds one snapshot row.
    env.ms.set_counts(&ext, 9, 2, 1);
    due(&env).await;
    env.omni.collect_metrics(NODE).await.unwrap();
    assert_eq!(snapshots(&env, delivery).await, 4);
    let a = env.omni.post_analytics(post).await.unwrap();
    assert_eq!(a["deliveries"][0]["metrics"]["reactions"], 9);
    assert_eq!(a["deliveries"][0]["history"].as_array().unwrap().len(), 4);

    // Past 30 days the schedule is over.
    age(&env, delivery, 31 * 24).await;
    due(&env).await;
    env.omni.collect_metrics(NODE).await.unwrap();
    let (_, _, done, _) = schedule(&env, delivery).await;
    assert!(done);
    assert_eq!(
        env.omni.post_analytics(post).await.unwrap()["deliveries"][0]["collection"],
        "finished"
    );

    // Account metrics: read once, then not before a day has passed.
    let ch = env.omni.channel_analytics(env.ms_ch).await.unwrap();
    assert_eq!(ch["followers"], 120);
    assert_eq!(
        ch["post_metrics"],
        json!(["reactions", "shares", "comments"])
    );
    let reads_before = ch["reads_this_month"].as_i64().unwrap();
    env.omni.collect_metrics(NODE).await.unwrap();
    let ch = env.omni.channel_analytics(env.ms_ch).await.unwrap();
    assert_eq!(ch["reads_this_month"].as_i64().unwrap(), reads_before);
    env.cleanup().await;
}

#[tokio::test]
async fn channels_without_metrics_report_not_supported() {
    let env = Env::new().await;
    let post = env.published_post(vec![env.tg_ch], "Telegram only").await;
    env.omni.tick(NODE).await.unwrap();
    env.omni.collect_metrics(NODE).await.unwrap();
    let a = env.omni.post_analytics(post).await.unwrap();
    assert_eq!(a["deliveries"][0]["collection"], "not_supported");
    assert_eq!(a["deliveries"][0]["metrics"]["reactions"], json!(null));
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM ochna_omni_metric_schedule")
        .fetch_one(&env.db.pool)
        .await
        .unwrap();
    assert_eq!(n, 0, "Telegram deliveries get no schedule");
    env.cleanup().await;
}

#[tokio::test]
async fn publishing_goes_first_and_a_lease_is_respected() {
    let env = Env::new().await;
    let (_, delivery, ext) = sent(&env, "First").await;
    env.ms.set_counts(&ext, 1, 0, 0);
    env.omni.collect_metrics(NODE).await.unwrap(); // seed + followers
    age(&env, delivery, 2).await;
    due(&env).await;

    // A delivery due on the same channel: the read waits.
    let waiting = env.published_post(vec![env.ms_ch], "Second").await;
    assert_eq!(env.omni.collect_metrics(NODE).await.unwrap(), 0);
    env.omni.tick(NODE).await.unwrap();
    assert_eq!(
        env.delivery(waiting, env.ms_ch).await.delivery.state,
        "sent"
    );

    // Another node holds the channel's lease.
    sqlx::query(
        "UPDATE ochna_omni_channels SET metrics_locked_by = 'node-b', \
         metrics_locked_until = now() + interval '5 minutes' WHERE id = $1",
    )
    .bind(env.ms_ch)
    .execute(&env.db.pool)
    .await
    .unwrap();
    assert_eq!(env.omni.collect_metrics(NODE).await.unwrap(), 0);
    // It crashed: the lease runs out and this node takes over.
    sqlx::query(
        "UPDATE ochna_omni_channels SET metrics_locked_until = now() - interval '1 second' WHERE id = $1",
    )
    .bind(env.ms_ch)
    .execute(&env.db.pool)
    .await
    .unwrap();
    assert_eq!(env.omni.collect_metrics(NODE).await.unwrap(), 1);
    assert_eq!(schedule(&env, delivery).await.0, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn a_token_without_the_read_permission_makes_metrics_unavailable() {
    let env = Env::new().await;
    let (post, delivery, _) = sent(&env, "Scoped").await;
    env.omni.collect_metrics(NODE).await.unwrap();
    env.ms
        .set_scopes(&["write:statuses", "write:media", "read:accounts"]);
    age(&env, delivery, 2).await;
    due(&env).await;
    env.omni.collect_metrics(NODE).await.unwrap();
    let ch = env.omni.channel_analytics(env.ms_ch).await.unwrap();
    assert_eq!(ch["metrics_status"], "unavailable");
    assert!(
        ch["metrics_error"]
            .as_str()
            .unwrap()
            .contains("connect the channel again")
    );
    // Publishing is not affected.
    assert_eq!(
        env.omni.get_channel(env.ms_ch).await.unwrap().status,
        "active"
    );
    // No more reads until re-keyed.
    let reads = env.ms.metric_reads();
    due(&env).await;
    env.omni.collect_metrics(NODE).await.unwrap();
    assert_eq!(env.ms.metric_reads(), reads);
    let err = env
        .omni
        .refresh_metrics(&admin(), delivery)
        .await
        .unwrap_err();
    assert!(matches!(err, OmniError::Conflict(_)));

    // Re-keyed with a token that may read: collection resumes.
    env.ms.set_scopes(&[
        "write:statuses",
        "write:media",
        "read:accounts",
        "read:statuses",
    ]);
    env.omni
        .update_channel(
            &admin(),
            env.ms_ch,
            ChannelPatch {
                credentials: Some(json!({"access_token": MS_TOKEN})),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    due(&env).await;
    env.omni.collect_metrics(NODE).await.unwrap();
    assert_eq!(
        env.omni.post_analytics(post).await.unwrap()["deliveries"][0]["channel"]["metrics_status"],
        "ok"
    );
    assert_eq!(schedule(&env, delivery).await.0, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn the_monthly_read_cap_stops_reads() {
    let env = Env::new().await;
    let (_, d1, _) = sent(&env, "One").await;
    let (_, d2, _) = sent(&env, "Two").await;
    env.omni
        .update_channel(
            &admin(),
            env.ms_ch,
            ChannelPatch {
                metrics_monthly_reads: Some(Some(2)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    // The first pass seeds and reads the followers: 1 of 2 reads used.
    assert_eq!(env.omni.collect_metrics(NODE).await.unwrap(), 1);
    age(&env, d1, 2).await;
    age(&env, d2, 2).await;
    due(&env).await;
    assert_eq!(env.omni.collect_metrics(NODE).await.unwrap(), 1);
    assert_eq!(env.ms.metric_reads(), 1);
    due(&env).await;
    assert_eq!(env.omni.collect_metrics(NODE).await.unwrap(), 0);
    let ch = env.omni.channel_analytics(env.ms_ch).await.unwrap();
    assert_eq!(ch["reads_this_month"], 2);
    assert_eq!(ch["monthly_read_cap"], 2);
    // Back to the platform default (none for Mastodon): reads resume.
    env.omni
        .update_channel(
            &admin(),
            env.ms_ch,
            ChannelPatch {
                metrics_monthly_reads: Some(None),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    // Both are due again (the second was never read, the first was made due).
    assert_eq!(env.omni.collect_metrics(NODE).await.unwrap(), 2);
    env.cleanup().await;
}

#[tokio::test]
async fn a_post_deleted_on_the_platform_stops_its_collection() {
    let env = Env::new().await;
    let (_, delivery, ext) = sent(&env, "Gone soon").await;
    env.omni.collect_metrics(NODE).await.unwrap();
    // Deleted by someone on the instance (not through Contentera).
    let client = reqwest::Client::new();
    client
        .delete(format!("{}/api/v1/statuses/{ext}", env.ms.base_url()))
        .bearer_auth(MS_TOKEN)
        .send()
        .await
        .unwrap();
    age(&env, delivery, 2).await;
    due(&env).await;
    env.omni.collect_metrics(NODE).await.unwrap();
    let (_, _, done, _) = schedule(&env, delivery).await;
    assert!(done);
    env.cleanup().await;
}

#[tokio::test]
async fn summaries_group_and_add_up() {
    let env = Env::new().await;
    let (p1, d1, e1) = sent(&env, "Alpha").await;
    let (p2, d2, e2) = sent(&env, "Beta").await;
    let tg_post = env.published_post(vec![env.tg_ch], "Telegram").await;
    env.omni.tick(NODE).await.unwrap();
    env.ms.set_counts(&e1, 10, 3, 2);
    env.ms.set_counts(&e2, 4, 0, 1);
    env.omni.collect_metrics(NODE).await.unwrap();
    age(&env, d1, 2).await;
    age(&env, d2, 2).await;
    due(&env).await;
    env.omni.collect_metrics(NODE).await.unwrap();

    let s = env
        .omni
        .analytics_summary(&SummaryQuery {
            group_by: GroupBy::Channel,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(s["totals"]["posts"], 3);
    assert_eq!(s["totals"]["deliveries"], 3);
    assert_eq!(s["totals"]["reactions"], 14);
    assert_eq!(s["totals"]["engagements"], 20);
    assert_eq!(s["totals"]["views"], json!(null));
    let rows = s["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["key"], env.ms_ch.to_string(), "most engaging first");
    assert_eq!(rows[0]["engagements"], 20);
    assert_eq!(rows[1]["label"], "News on Telegram");
    assert_eq!(rows[1]["engagements"], json!(null));

    let by_post = env
        .omni
        .analytics_summary(&SummaryQuery {
            group_by: GroupBy::Post,
            channel_id: Some(env.ms_ch),
            ..Default::default()
        })
        .await
        .unwrap();
    let keys: Vec<_> = by_post["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["key"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(keys, vec![p1.to_string(), p2.to_string()]);

    let by_day = env
        .omni
        .analytics_summary(&SummaryQuery::default())
        .await
        .unwrap();
    assert_eq!(by_day["rows"].as_array().unwrap().len(), 1);
    assert_eq!(by_day["rows"][0]["deliveries"], 3);

    // A range without sends.
    let empty = env
        .omni
        .analytics_summary(&SummaryQuery {
            from: Some(Utc::now() - chrono::Duration::days(90)),
            to: Some(Utc::now() - chrono::Duration::days(60)),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(empty["totals"]["deliveries"], 0);
    assert!(
        env.omni
            .analytics_summary(&SummaryQuery {
                from: Some(Utc::now() - chrono::Duration::days(400)),
                ..Default::default()
            })
            .await
            .is_err()
    );
    let _ = tg_post;
    env.cleanup().await;
}

#[tokio::test]
async fn refresh_needs_the_publish_ability_and_waits_between_reads() {
    let env = Env::new().await;
    let (post, delivery, ext) = sent(&env, "Refresh me").await;
    env.ms.set_counts(&ext, 3, 0, 0);
    assert!(matches!(
        env.omni.refresh_metrics(&editor(), delivery).await,
        Err(OmniError::Forbidden(_))
    ));
    env.omni.refresh_metrics(&admin(), delivery).await.unwrap();
    env.omni.collect_metrics(NODE).await.unwrap();
    assert_eq!(
        env.omni.post_analytics(post).await.unwrap()["deliveries"][0]["metrics"]["reactions"],
        3
    );
    assert!(matches!(
        env.omni.refresh_metrics(&admin(), delivery).await,
        Err(OmniError::Conflict(_))
    ));
    let (n,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM ochna_activity WHERE action = 'omni.metrics_refresh'")
            .fetch_one(&env.db.pool)
            .await
            .unwrap();
    assert_eq!(n, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn tracked_links_count_people_once_a_day_and_forget_them() {
    use contentera_omni::{NewPost, Visit};
    let env = Env::with(|c| c.tracking_base = Some("https://cms.example/api".into())).await;
    let post = env
        .omni
        .create_post(
            &editor(),
            NewPost {
                body: "Read this".into(),
                link: Some("https://example.com/a?utm_source=newsletter".into()),
                channel_ids: vec![env.tg_ch],
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .id;
    env.omni.approve_post(&admin(), post, None).await.unwrap();
    env.omni.tick(NODE).await.unwrap();
    let (token, destination): (Uuid, String) =
        sqlx::query_as("SELECT token, destination FROM ochna_omni_links")
            .fetch_one(&env.db.pool)
            .await
            .unwrap();
    assert_eq!(
        destination, "https://example.com/a?utm_source=newsletter",
        "the author's own UTM tags are kept"
    );
    let visit = |ip: &str, ua: &str| Visit {
        count: true,
        ip: Some(ip.into()),
        user_agent: Some(ua.into()),
    };
    let phone = "Mozilla/5.0 (Linux; Android 15) Mobile Safari/537.36";
    for v in [
        visit("203.0.113.7", phone),
        visit("203.0.113.7", phone),
        visit("198.51.100.2", phone),
        visit("198.51.100.2", "facebookexternalhit/1.1"),
    ] {
        assert!(env.omni.redirect_link(token, v).await.unwrap().is_some());
    }
    let (clicks, unique, previews): (i64, i64, i64) = sqlx::query_as(
        "SELECT clicks, unique_visitors, previews FROM ochna_omni_click_days WHERE token = $1",
    )
    .bind(token)
    .fetch_one(&env.db.pool)
    .await
    .unwrap();
    assert_eq!((clicks, unique, previews), (3, 2, 1));
    let a = env.omni.post_analytics(post).await.unwrap();
    assert_eq!(a["deliveries"][0]["tracked_clicks"], 3);
    assert_eq!(a["totals"]["tracked_clicks"], 3);

    // Hashes of yesterday stay (a day boundary), older ones go.
    sqlx::query("UPDATE ochna_omni_click_visitors SET day = day - 2")
        .execute(&env.db.pool)
        .await
        .unwrap();
    assert_eq!(env.omni.purge_click_visitors().await.unwrap(), 2);
    let unknown = env
        .omni
        .redirect_link(Uuid::new_v4(), visit("203.0.113.7", phone))
        .await
        .unwrap();
    assert!(unknown.is_none());
    env.cleanup().await;
}
