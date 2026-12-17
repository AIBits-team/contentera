mod common;
use common::{Env, admin, editor};
use contentera_omni::{
    adapters::Adapters,
    testing::{Fault, publishing::MockPublishing},
    *,
};
use serde_json::{Value, json};
use std::time::Duration;

fn channels() -> [(Kind, Value, &'static str); 5] {
    [
        (
            Kind::LinkedIn,
            json!({"author":"urn:li:person:member"}),
            "urn:li:share:10",
        ),
        (Kind::X, json!({}), "20"),
        (Kind::Zalo, json!({"user_id":"123"}), "30"),
        (Kind::YouTube, json!({"privacy":"private"}), "40"),
        (Kind::TikTok, json!({"privacy":"SELF_ONLY"}), "50"),
    ]
}
fn config(m: &MockPublishing) -> OmniConfig {
    OmniConfig {
        publishing_mock_base: Some(m.url()),
        video_origin: Some(m.url()),
        allow_insecure_urls: true,
        media_poll_interval: Duration::from_millis(1),
        ..Default::default()
    }
}
fn credentials() -> Value {
    json!({"access_token":"fixture-secret"})
}
fn video(m: &MockPublishing) -> Media {
    Media {
        url: format!("{}/video.mp4", m.url()),
        alt: None,
    }
}

#[tokio::test]
async fn contracts_and_faults() {
    let m = MockPublishing::start().await;
    let adapters = Adapters::new(&config(&m)).unwrap();
    for (kind, cfg, id) in channels() {
        assert_eq!(Kind::parse(kind.as_str()), Some(kind));
        assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
        let mut leaked = cfg.clone();
        leaked["access_token"] = json!("secret");
        assert!(adapters.normalize(kind, &leaked, &credentials()).is_err());
        let cfg = adapters.normalize(kind, &cfg, &credentials()).unwrap();
        let a = adapters.build(kind, &cfg, &credentials()).unwrap();
        assert!(
            !a.validate_credentials()
                .await
                .unwrap()
                .display_name
                .is_empty()
        );
        let mut req = PublishRequest {
            text: if kind == Kind::LinkedIn {
                "hello @me (#topic)"
            } else {
                "hello"
            }
            .into(),
            link: Some("https://example.org".into()),
            media: vec![],
            title: None,
            idempotency_key: "k".into(),
        };
        if a.capabilities().max_media == 1 {
            assert!(a.publish(&req).await.is_err());
            req.media.push(Media {
                url: "https://untrusted.example/file".into(),
                alt: None,
            });
            assert!(a.publish(&req).await.is_err());
            req.media = vec![video(&m)];
        }
        assert_eq!(a.publish(&req).await.unwrap().external_id, id);
        m.inject(Fault::RateLimit(13));
        let e = a.publish(&req).await.unwrap_err();
        assert_eq!(
            a.classify_error(&e),
            ErrorClass::RateLimited {
                retry_after: Some(Duration::from_secs(13))
            }
        );
        m.inject(Fault::AuthExpired);
        assert!(a.publish(&req).await.unwrap_err().credentials_invalid);
        m.inject(Fault::Reject);
        let e = a.publish(&req).await.unwrap_err();
        assert_eq!(a.classify_error(&e), ErrorClass::Permanent);
        assert!(!e.to_string().contains("fixture-secret"));
        m.inject(Fault::ServerError(503));
        let e = a.publish(&req).await.unwrap_err();
        assert!(e.outcome_unknown);
        assert_eq!(a.classify_error(&e), ErrorClass::Retryable);
        let before = m.accepted();
        m.inject(Fault::AcceptThenDrop);
        assert!(a.publish(&req).await.unwrap_err().outcome_unknown);
        assert_eq!(m.accepted(), before + 1);
        if kind == Kind::TikTok {
            m.fail_poll();
            let e = a.publish(&req).await.unwrap_err();
            assert!(e.outcome_unknown);
            assert_eq!(a.classify_error(&e), ErrorClass::Retryable);
        }
    }
    let requests = m.requests();
    let linkedin = requests.iter().find(|r| r.path == "/rest/posts").unwrap();
    assert_eq!(
        linkedin.json()["commentary"],
        "hello \\@me \\(\\#topic\\)\n\nhttps://example.org"
    );
    let x = requests.iter().find(|r| r.path == "/2/tweets").unwrap();
    assert_eq!(x.json()["text"], "hello\n\nhttps://example.org");
    assert!(
        requests
            .iter()
            .filter(|r| r.path.ends_with("/fetch/"))
            .count()
            >= 3
    );
}

#[tokio::test]
async fn scheduler_persists_channels_and_fences_ambiguous_writes() {
    let m = MockPublishing::start().await;
    let env = Env::with(|c| {
        c.publishing_mock_base = Some(m.url());
        c.video_origin = Some(m.url());
    })
    .await;
    for (kind, config, id) in channels() {
        let ch = env
            .omni
            .create_channel(
                &admin(),
                NewChannel {
                    kind: kind.to_string(),
                    name: kind.to_string(),
                    config,
                    credentials: credentials(),
                    rate_per_minute: Some(6000),
                    burst: Some(10),
                },
            )
            .await
            .unwrap()
            .id;
        let mut post = NewPost {
            body: "hello".into(),
            channel_ids: vec![ch],
            ..Default::default()
        };
        if matches!(kind, Kind::YouTube | Kind::TikTok) {
            assert!(env.omni.create_post(&editor(), post.clone()).await.is_err());
            post.media.push(video(&m));
        }
        let post_id = env
            .omni
            .create_post(&editor(), post.clone())
            .await
            .unwrap()
            .id;
        env.omni
            .approve_post(&admin(), post_id, None)
            .await
            .unwrap();
        env.omni.tick("d8").await.unwrap();
        let sent = env.delivery(post_id, ch).await.delivery;
        assert_eq!(sent.state, "sent");
        assert_eq!(sent.external_id.as_deref(), Some(id));
        let next = env.omni.create_post(&editor(), post).await.unwrap().id;
        env.omni.approve_post(&admin(), next, None).await.unwrap();
        m.inject(Fault::AcceptThenDrop);
        let before = m.accepted();
        env.omni.tick("d8").await.unwrap();
        env.make_due().await;
        env.omni.tick("d8").await.unwrap();
        assert_eq!(env.delivery(next, ch).await.delivery.state, "failed");
        assert_eq!(m.accepted(), before + 1);
    }
    env.cleanup().await;
}
