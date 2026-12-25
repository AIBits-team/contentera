//! The assistant's agent service behind `/agent/service`, against a stand-in
//! for it on this machine.

mod common;

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::any,
};
use common::{Client, Env, test_options};
use contentera_server::routes::agent_service::AgentService;
use serde_json::{Value, json};

type Seen = Arc<Mutex<Vec<(String, String, Value)>>>;

async fn answer(
    State(seen): State<Seen>,
    uri: Uri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let token = headers["authorization"].to_str().unwrap().to_string();
    let message = body["message"].as_str().unwrap_or_default().to_string();
    seen.lock()
        .unwrap()
        .push((uri.path().to_string(), token, body));
    match message.as_str() {
        "busy" => (
            StatusCode::CONFLICT,
            Json(json!({ "error": { "code": "busy", "message": "Still at work." } })),
        )
            .into_response(),
        "page" => ([("content-type", "text/html")], "<h1>Hello</h1>").into_response(),
        "away" => (StatusCode::FOUND, [("location", "http://127.0.0.1:1/")]).into_response(),
        _ => (
            [("content-type", "text/event-stream")],
            "data: {\"type\":\"done\",\"text\":\"Hi\"}\n\n",
        )
            .into_response(),
    }
}

async fn stand_in() -> (AgentService, Seen) {
    let seen = Seen::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(any(answer)).with_state(seen.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (AgentService::new(&address).unwrap(), seen)
}

async fn agent(env: &Env) -> (Client, String) {
    let (_, b) = env.admin.post("/agents", json!({ "name": "Helper" })).await;
    let id = b["data"]["id"].as_str().unwrap();
    let uri = format!("/agents/{id}/tokens");
    let (_, b) = env.admin.post(&uri, json!({ "name": "run" })).await;
    let token = b["data"]["token"].as_str().unwrap().to_string();
    (env.admin.with_token(&token), token)
}

const THREAD: &str = "/agent/service/threads/0b9c4f0e-54a5-4a0b-8d43-0d5f0f6a7c11";

#[tokio::test(flavor = "multi_thread")]
async fn messages_reach_the_service_with_the_agents_token() {
    let (service, seen) = stand_in().await;
    let mut opts = test_options();
    opts.agent_service = Some(service);
    let env = Env::with_options(opts).await;
    let (helper, token) = agent(&env).await;
    let (_, b) = env.admin.get("/agent/service").await;
    assert_eq!(b, json!({ "data": { "available": true } }));

    let messages = format!("{THREAD}/messages");
    let reply = helper
        .request(
            Method::POST,
            &messages,
            &[("content-type", "application/json")],
            json!({ "message": "Hello" }).to_string().into(),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.headers["content-type"], "text/event-stream");
    assert_eq!(
        String::from_utf8_lossy(&reply.body),
        "data: {\"type\":\"done\",\"text\":\"Hi\"}\n\n"
    );
    assert_eq!(
        seen.lock().unwrap().pop().unwrap(),
        (
            messages.replace("/agent/service", "/v1"),
            format!("Bearer {token}"),
            json!({ "message": "Hello" })
        )
    );

    // Its own refusals arrive as they are; anything else is not the service.
    let (s, b) = helper.post(&messages, json!({ "message": "busy" })).await;
    assert_eq!(
        (s, &b["error"]["code"]),
        (StatusCode::CONFLICT, &json!("busy"))
    );
    for odd in ["page", "away"] {
        let (s, b) = helper.post(&messages, json!({ "message": odd })).await;
        assert_eq!(s, StatusCode::BAD_GATEWAY, "{b}");
        assert_eq!(b["error"]["code"], "agent_service_unavailable");
    }

    // Nothing is sent for a person, a stranger, or another route.
    let before = seen.lock().unwrap().len();
    let hello = json!({ "message": "Hello" });
    let (s, _) = env.admin.post(&messages, hello.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = env
        .admin
        .with_token("contentera_agt_unknown")
        .post(&messages, hello.clone())
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = helper
        .post(&format!("{THREAD}/delete"), hello.clone())
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = helper
        .post("/agent/service/threads/..%2F..%2Fhealth/messages", hello)
        .await;
    assert!(s.is_client_error(), "{s}");
    assert_eq!(seen.lock().unwrap().len(), before);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_service_it_is_not_offered() {
    let env = Env::new().await;
    let (helper, _) = agent(&env).await;
    let (_, b) = env.admin.get("/agent/service").await;
    assert_eq!(b, json!({ "data": { "available": false } }));
    let (s, b) = helper
        .post(&format!("{THREAD}/messages"), json!({ "message": "Hello" }))
        .await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(b["error"]["code"], "agent_service_disabled");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_service_that_is_gone_is_said_so() {
    let mut opts = test_options();
    opts.agent_service = Some(AgentService::new("http://127.0.0.1:1").unwrap());
    let env = Env::with_options(opts).await;
    let (helper, _) = agent(&env).await;
    let (s, b) = helper
        .post(&format!("{THREAD}/messages"), json!({ "message": "Hello" }))
        .await;
    assert_eq!(s, StatusCode::BAD_GATEWAY);
    assert_eq!(b["error"]["code"], "agent_service_unavailable");
    env.cleanup().await;
}
