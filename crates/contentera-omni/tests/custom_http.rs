mod common;

use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::IntoResponse,
};
use common::{Env, admin, editor};
use contentera_omni::{adapters::Adapters, *};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

const SECRET: &str = "integration-secret-value";
fn credentials() -> Value {
    json!({"company_key":SECRET})
}
fn config(endpoint: &str) -> Value {
    json!({"endpoint":endpoint,"method":"POST",
        "authentication":{"type":"bearer","credential":"company_key"},
        "payload":{"heading":"{{post.title}}","details":{"text":"{{post.body}}","link":"{{post.link}}"},
                   "media":"{{post.media}}","flags":[true,1,"{{delivery.idempotency_key}}"]},
        "response":{"external_id":"$.items.0.id","url":"$.items.0.url"}})
}

#[test]
fn closed_by_default_and_static_mappings_only() {
    let url = "https://publisher.example/posts";
    let good = config(url);
    let disabled = Adapters::new(&OmniConfig::default()).unwrap();
    assert!(
        disabled
            .build(Kind::CustomHttp, &good, &credentials())
            .is_err()
    );
    let a = Adapters::new(&OmniConfig {
        custom_endpoints: vec![url.into(), "https://127.0.0.1/posts".into()],
        ..Default::default()
    })
    .unwrap();
    assert!(a.build(Kind::CustomHttp, &good, &credentials()).is_ok());
    for (key, value) in [
        ("endpoint", json!("https://127.0.0.1/posts")),
        ("endpoint", json!("https://publisher.example/other")),
        (
            "endpoint",
            json!("https://publisher.example/posts?token=secret"),
        ),
        ("method", json!("DELETE")),
        ("headers", json!({"Authorization":"bad"})),
        ("payload", json!({"value":"{{credentials.company_key}}"})),
        ("payload", json!({"value":"prefix {{post.body}}"})),
        ("payload", json!({"{{post.title}}":1})),
        ("payload", json!({"token":SECRET})),
        ("response", json!({"external_id":"$..id"})),
        ("response", json!({"external_id":"$.items[*]"})),
    ] {
        let mut bad = good.clone();
        bad[key] = value;
        let err = a
            .normalize(Kind::CustomHttp, &bad, &credentials())
            .unwrap_err();
        assert!(!err.to_string().contains(SECRET));
    }
    let mut public = good.clone();
    public["authentication"] = json!({"type":"none"});
    assert!(a.normalize(Kind::CustomHttp, &public, &json!({})).is_ok());
    assert!(
        a.normalize(Kind::CustomHttp, &public, &credentials())
            .is_err()
    );
}

#[derive(Default)]
struct Calls {
    heads: usize,
    writes: Vec<(String, Value)>,
}
async fn mock() -> (String, Arc<Mutex<Calls>>, tokio::task::JoinHandle<()>) {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let record = calls.clone();
    let app = Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            let record = record.clone();
            async move {
                let mut calls = record.lock().unwrap();
                if headers.get("authorization").and_then(|v| v.to_str().ok())
                    != Some("Bearer integration-secret-value")
                {
                    return (StatusCode::UNAUTHORIZED, SECRET).into_response();
                }
                if method == Method::HEAD {
                    calls.heads += 1;
                    return StatusCode::OK.into_response();
                }
                assert_eq!(method, Method::POST);
                assert_eq!(headers["content-type"], "application/json");
                calls.writes.push((
                    headers["idempotency-key"].to_str().unwrap().into(),
                    serde_json::from_slice(&body).unwrap(),
                ));
                match uri.path() {
                    "/limited" => (
                        StatusCode::TOO_MANY_REQUESTS,
                        [("retry-after", "17")],
                        SECRET,
                    )
                        .into_response(),
                    "/down" => (StatusCode::SERVICE_UNAVAILABLE, SECRET).into_response(),
                    "/redirect" => axum::response::Redirect::temporary("/posts").into_response(),
                    "/missing" => axum::Json(json!({"unmapped":SECRET})).into_response(),
                    "/echo" => axum::Json(json!({"items":[{"id":SECRET}]})).into_response(),
                    "/huge" => "x".repeat(65537).into_response(),
                    "/posts" => axum::Json(
                        json!({"items":[{"id":42,"url":"https://publisher.example/p/42"}]}),
                    )
                    .into_response(),
                    _ => StatusCode::NOT_FOUND.into_response(),
                }
            }
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, calls, task)
}

#[tokio::test]
async fn approved_post_maps_typed_values_and_records_remote_id() {
    let (base, calls, task) = mock().await;
    let endpoint = format!("{base}/posts");
    let env = Env::with(|cfg| {
        cfg.custom_endpoints = vec![
            endpoint.clone(),
            format!("{base}/other"),
            format!("{base}/missing"),
        ]
    })
    .await;
    let registry = env.omni.integrations();
    assert_eq!(registry.len(), 9);
    assert!(!json!(registry).to_string().contains(&base));
    let ch = env
        .omni
        .create_channel(
            &admin(),
            NewChannel {
                name: "Company".into(),
                kind: "custom_http".into(),
                credentials: credentials(),
                config: config(&endpoint),
                rate_per_minute: None,
                burst: None,
            },
        )
        .await
        .unwrap();
    assert!(!json!(ch).to_string().contains(SECRET));
    let patch = ChannelPatch {
        config: Some(config(&format!("{base}/other"))),
        ..Default::default()
    };
    assert!(
        env.omni
            .update_channel(&admin(), ch.id, patch)
            .await
            .is_err()
    );
    let text = "hello \"world\"\n{{post.title}}";
    let post = env
        .omni
        .create_post(
            &editor(),
            NewPost {
                channel_ids: vec![ch.id],
                title: Some("An article".into()),
                body: text.into(),
                media: vec![Media {
                    url: "https://example.org/img".into(),
                    alt: Some("cover".into()),
                }],
                ..Default::default()
            },
        )
        .await
        .unwrap();
    env.omni.tick("mock").await.unwrap();
    assert!(calls.lock().unwrap().writes.is_empty());
    env.omni
        .approve_post(&admin(), post.id, None)
        .await
        .unwrap();
    env.omni.tick("mock").await.unwrap();
    let d = env.delivery(post.id, ch.id).await.delivery;
    assert_eq!(d.state, "sent");
    assert_eq!(d.external_id.as_deref(), Some("42"));
    assert_eq!(
        d.external_url.as_deref(),
        Some("https://publisher.example/p/42")
    );
    {
        let calls = calls.lock().unwrap();
        assert_eq!(calls.heads, 1);
        assert_eq!(calls.writes.len(), 1);
        let (key, data) = &calls.writes[0];
        assert_eq!(key, &d.idempotency_key);
        assert_eq!(
            *data,
            json!({"heading":"An article","details":{"text":text,"link":null},
            "media":[{"url":"https://example.org/img","alt":"cover"}],"flags":[true,1,key]})
        );
    }
    let missing = env
        .omni
        .create_channel(
            &admin(),
            NewChannel {
                name: "Missing ID".into(),
                kind: "custom_http".into(),
                credentials: credentials(),
                config: config(&format!("{base}/missing")),
                rate_per_minute: Some(600),
                burst: Some(10),
            },
        )
        .await
        .unwrap()
        .id;
    let post = env.published_post(vec![missing], "uncertain").await;
    env.omni.tick("mock").await.unwrap();
    env.make_due().await;
    env.omni.tick("mock").await.unwrap();
    let failure = env.delivery(post, missing).await.delivery;
    assert_eq!(failure.last_error_class.as_deref(), Some("outcome_unknown"));
    assert_eq!(calls.lock().unwrap().writes.len(), 2);
    task.abort();
    env.cleanup().await;
}

#[tokio::test]
async fn failures_do_not_follow_redirects_or_leak_bodies() {
    let (base, calls, task) = mock().await;
    let paths = ["limited", "down", "redirect", "missing", "echo", "huge"];
    let a = Adapters::new(&OmniConfig {
        allow_insecure_urls: true,
        custom_endpoints: paths.iter().map(|p| format!("{base}/{p}")).collect(),
        ..Default::default()
    })
    .unwrap();
    let request = PublishRequest {
        title: None,
        text: "hello".into(),
        media: vec![],
        link: None,
        idempotency_key: "stable".into(),
    };
    for p in paths {
        let cfg = config(&format!("{base}/{p}"));
        let connector = a.build(Kind::CustomHttp, &cfg, &credentials()).unwrap();
        let e = connector.publish(&request).await.unwrap_err();
        assert!(!e.to_string().contains(SECRET));
        match p {
            "limited" => assert_eq!(
                connector.classify_error(&e),
                ErrorClass::RateLimited {
                    retry_after: Some(Duration::from_secs(17))
                }
            ),
            "redirect" => assert_eq!(connector.classify_error(&e), ErrorClass::Permanent),
            _ => assert!(e.outcome_unknown),
        }
    }
    assert_eq!(calls.lock().unwrap().writes.len(), paths.len());
    let bad = a
        .build(
            Kind::CustomHttp,
            &config(&format!("{base}/limited")),
            &json!({"company_key":"wrong-secret"}),
        )
        .unwrap();
    assert!(
        bad.validate_credentials()
            .await
            .unwrap_err()
            .credentials_invalid
    );
    task.abort();
}
