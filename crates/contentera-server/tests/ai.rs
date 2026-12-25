//! Connecting AI providers and talking to them, against stand-ins for the
//! providers on this machine.

mod common;

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::any,
};
use common::{Client, Env, count, test_options};
use contentera_server::{
    ServerOptions,
    ai::{Provider, SealedKeys},
};
use futures_util::StreamExt;
use serde_json::{Value, json};
use sqlx::Row;

const KEY: &str = "sk-ant-api03-0123456789-good";

/// One provider: accepts [`KEY`] and answers with what a test prepared.
#[derive(Clone, Default)]
struct Mock {
    base: String,
    models: Value,
    /// The next answers of the chat.
    replies: Arc<Mutex<Vec<String>>>,
    /// Path, headers and body of every request.
    seen: Arc<Mutex<Vec<(String, HeaderMap, Value)>>>,
    key: Arc<Mutex<String>>,
}

impl Mock {
    async fn start(models: Value) -> Mock {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock = Mock {
            base: format!("http://{}/v1", listener.local_addr().unwrap()),
            models,
            key: Arc::new(Mutex::new(KEY.into())),
            ..Mock::default()
        };
        let app = Router::new().fallback(any(answer)).with_state(mock.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        mock
    }

    fn will_say(&self, events: &[Value]) {
        let text = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        self.replies.lock().unwrap().push(text);
    }

    fn last(&self) -> (String, HeaderMap, Value) {
        self.seen.lock().unwrap().last().unwrap().clone()
    }

    fn requests(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

async fn answer(State(m): State<Mock>, uri: Uri, headers: HeaderMap, body: String) -> Response {
    let body = serde_json::from_str(&body).unwrap_or(Value::Null);
    let path = uri.path().to_string();
    m.seen
        .lock()
        .unwrap()
        .push((path.clone(), headers.clone(), body));
    let key = m.key.lock().unwrap().clone();
    let given = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    if given("x-api-key") != Some(&key) && given("authorization") != Some(&format!("Bearer {key}"))
    {
        let error = json!({ "error": { "message": format!("bad key {key}") } });
        return (StatusCode::UNAUTHORIZED, Json(error)).into_response();
    }
    match path.as_str() {
        "/v1/models" => Json(m.models.clone()).into_response(),
        "/v1/messages/count_tokens" | "/v1/responses/input_tokens" => {
            Json(json!({ "input_tokens": 77 })).into_response()
        }
        "/v1/messages" | "/v1/chat/completions" | "/v1/responses" => {
            let reply = m.replies.lock().unwrap().remove(0);
            ([("content-type", "text/event-stream")], reply).into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn claude_models() -> Value {
    json!({ "has_more": false, "data": [
        { "type": "model", "id": "claude-opus-5-6", "display_name": "Claude Opus 5.6", "created_at": "2026-12-01T00:00:00Z", "max_input_tokens": 1_000_000, "max_tokens": 128_000 },
        { "type": "model", "id": "claude-haiku-5-5", "display_name": "Claude Haiku 5.5", "created_at": "2026-10-01T00:00:00Z" },
        { "type": "model", "id": "claude-opus-4-8", "display_name": "Claude Opus 4.8", "created_at": "2026-04-01T00:00:00Z" },
    ] })
}

fn claude_says(text: &str) -> Vec<Value> {
    vec![
        json!({ "type": "message_start", "message": { "usage": { "input_tokens": 1120, "cache_read_input_tokens": 4000, "output_tokens": 1 } } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 640 } }),
        json!({ "type": "message_stop" }),
    ]
}

fn options(providers: &[(Provider, &Mock)]) -> ServerOptions {
    let mut opts = test_options();
    opts.ai.keys = Some(Arc::new(SealedKeys::new(&"0a".repeat(32)).unwrap()));
    opts.ai.addresses = providers
        .iter()
        .map(|(p, m)| (*p, m.base.clone()))
        .collect();
    opts
}

fn turn(messages: Value) -> Value {
    json!({ "system": "Be kind.", "messages": messages,
        "tools": [{ "name": "count", "description": "Counts", "input_schema": { "type": "object" } }] })
}

fn hello() -> Value {
    turn(json!([{ "role": "user", "content": "Hello" }]))
}

/// The events of a reply.
async fn ask(c: &Client, body: Value) -> Vec<Value> {
    let reply = c
        .request(
            axum::http::Method::POST,
            "/agent/model",
            &[("content-type", "application/json")],
            body.to_string().into(),
        )
        .await;
    let text = String::from_utf8(reply.body).unwrap();
    assert_eq!(reply.status, StatusCode::OK, "{text}");
    text.lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .map(|d| serde_json::from_str(d).unwrap())
        .collect()
}

fn of<'a>(events: &'a [Value], kind: &str) -> &'a Value {
    events
        .iter()
        .find(|e| e["type"] == kind)
        .unwrap_or_else(|| panic!("no {kind} in {events:#?}"))
}

fn text(events: &[Value]) -> String {
    events
        .iter()
        .filter_map(|e| e["delta"]["text"].as_str())
        .collect()
}

/// The assistant's turn, as the browser sends it back.
fn blocks(events: &[Value]) -> Vec<Value> {
    let mut all: Vec<Value> = Vec::new();
    for e in events {
        match e["type"].as_str().unwrap() {
            "content_block_start" => all.push(e["content_block"].clone()),
            "content_block_delta" => {
                let last = all.last_mut().unwrap();
                if let Some(json) = e["delta"]["partial_json"].as_str() {
                    last["input"] = serde_json::from_str(json).unwrap();
                } else {
                    let so_far = last["text"].as_str().unwrap().to_string();
                    last["text"] = json!(so_far + e["delta"]["text"].as_str().unwrap());
                }
            }
            _ => {}
        }
    }
    all
}

async fn connect(c: &Client, body: Value) -> Value {
    let (s, b) = c.post("/ai/connections", body).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    b["data"].clone()
}

async fn only_connection(c: &Client) -> Value {
    let (_, b) = c.get("/ai/connections").await;
    assert_eq!(b["data"]["connections"].as_array().unwrap().len(), 1, "{b}");
    b["data"]["connections"][0].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_from_claude() {
    let claude = Mock::start(claude_models()).await;
    let env = Env::with_options(options(&[(Provider::Anthropic, &claude)])).await;
    let pool = env.db.pool(1).await;
    let admin = &env.admin;

    // Before: nobody answers.
    let (s, b) = admin.post("/agent/model", hello()).await;
    assert_eq!(
        (s, &b["error"]["code"]),
        (StatusCode::FORBIDDEN, &json!("ai_not_connected"))
    );
    assert_eq!(admin.get("/ai/models").await.1, json!({ "data": [] }));

    // A wrong key. The provider's own words can repeat it, so they stay here.
    let wrong = json!({ "key": "sk-ant-api03-0123456789-wrong" });
    for path in ["/ai/connections/try", "/ai/connections"] {
        let (s, b) = admin.post(path, wrong.clone()).await;
        assert_eq!(
            (s, &b["error"]["code"]),
            (StatusCode::BAD_REQUEST, &json!("ai_key_refused"))
        );
        assert_eq!(b["error"]["message"], "Claude did not accept the key");
    }
    assert_eq!(count(&pool, "ochna_ai_connections").await, 0);

    // The right one is recognized, with models and prices.
    let (s, b) = admin
        .post("/ai/connections/try", json!({ "key": KEY }))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["provider"], "anthropic");
    assert_eq!(
        b["data"]["chosen"],
        json!(["claude-opus-5-6", "claude-haiku-5-5"])
    );
    assert_eq!(b["data"]["models"][0]["price"]["output"], "20.00");
    assert_eq!(count(&pool, "ochna_ai_connections").await, 0);

    let made = connect(admin, json!({ "key": KEY, "monthly_limit": "0.02" })).await;
    assert_eq!(made["key_hint"], "good");
    let (_, all) = admin.get("/ai/connections").await;
    assert!(!all.to_string().contains(KEY), "{all}");
    let stored: String = sqlx::query("SELECT row_to_json(c)::text FROM ochna_ai_connections c")
        .fetch_one(&pool)
        .await
        .unwrap()
        .get(0);
    assert!(!stored.contains("0123456789"), "{stored}");
    let (_, log) = admin.get("/activity?action=ai.connect").await;
    assert_eq!(log["data"].as_array().unwrap().len(), 1, "{log}");
    assert!(!log.to_string().contains("0123456789"));

    let (_, b) = admin.get("/ai/models").await;
    let first = &b["data"][0];
    assert_eq!(first["model"], "claude-opus-5-6");
    assert_eq!(first["default"], true);
    assert_eq!(first["price"]["currency"], "USD");
    assert_eq!(b["data"].as_array().unwrap().len(), 2);
    let (_, b) = admin.get("/agent/model").await;
    assert_eq!(b, json!({ "model": "Claude Opus 5.6" }));

    // A reply, with its cost before the end.
    claude.will_say(&claude_says("Hi there"));
    let events = ask(admin, hello()).await;
    assert_eq!(text(&events), "Hi there");
    let usage = &events[events.len() - 2];
    assert_eq!(
        *usage,
        json!({ "type": "contentera_usage", "model": first["id"], "input_tokens": 5120,
            "cached_input_tokens": 4000, "output_tokens": 640, "cost": "0.01808" })
    );
    assert_eq!(events.last().unwrap()["type"], "message_stop");
    let (path, headers, sent) = claude.last();
    assert_eq!(path, "/v1/messages");
    assert_eq!(headers["x-api-key"], KEY);
    assert!(headers.get("authorization").is_none());
    assert_eq!(sent["max_tokens"], 32000);
    assert_eq!(sent["system"], "Be kind.");

    let (_, b) = admin.post("/agent/model/count", hello()).await;
    assert_eq!(b, json!({ "input_tokens": 77 }));

    // The second reply passes the limit; the third is not asked for.
    claude.will_say(&claude_says("Again"));
    ask(admin, hello()).await;
    let asked = claude.requests();
    let (s, b) = admin.post("/agent/model", hello()).await;
    assert_eq!(
        (s, &b["error"]["code"]),
        (StatusCode::TOO_MANY_REQUESTS, &json!("ai_limit_reached"))
    );
    assert_eq!(claude.requests(), asked);
    let c = only_connection(admin).await;
    assert_eq!(
        (&c["spent"], &c["status"]),
        (&json!("0.03616"), &json!("limit_reached"))
    );
    let path = format!("/ai/connections/{}", c["id"].as_str().unwrap());
    let (_, b) = admin.patch(&path, json!({ "monthly_limit": null })).await;
    assert_eq!(b["data"]["status"], "ready", "{b}");

    // Claude no longer accepts the key. A new one makes it work again.
    *claude.key.lock().unwrap() = "sk-ant-api03-0123456789-newer".into();
    let (_, b) = admin.post("/agent/model", hello()).await;
    assert_eq!(b["error"]["code"], "ai_key_refused");
    let c = only_connection(admin).await;
    assert_eq!(
        (&c["status"], &c["trouble"]),
        (&json!("needs_attention"), &json!("key_refused"))
    );
    let (s, _) = admin.patch(&path, json!({ "key": KEY })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, b) = admin
        .patch(&path, json!({ "key": "sk-ant-api03-0123456789-newer" }))
        .await;
    assert_eq!(
        (s, &b["data"]["status"]),
        (StatusCode::OK, &json!("ready")),
        "{b}"
    );
    assert_eq!(b["data"]["key_hint"], "ewer");
    assert_eq!(b["data"]["models"][0]["enabled"], true);

    // Someone who can only write to the table cannot send the key elsewhere.
    let thief = Mock::start(claude_models()).await;
    sqlx::query("UPDATE ochna_ai_connections SET address = $1")
        .bind(&thief.base)
        .execute(&pool)
        .await
        .unwrap();
    let (_, b) = admin.post("/agent/model", hello()).await;
    assert_eq!(b["error"]["code"], "ai_keys_unavailable", "{b}");
    assert_eq!(thief.requests(), 0);

    let (s, _) = admin.delete(&path).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(count(&pool, "ochna_ai_models").await, 0);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn openai_gets_its_reasoning_back() {
    let openai = Mock::start(json!({ "object": "list", "data": [
        { "id": "gpt-6.2-sol", "object": "model", "created": 1_790_000_000 },
        { "id": "text-embedding-3-large", "object": "model", "created": 1 },
        { "id": "gpt-6-luna", "object": "model", "created": 1_780_000_000 },
    ] }))
    .await;
    let env = Env::with_options(options(&[(Provider::OpenAi, &openai)])).await;
    let made = connect(&env.admin, json!({ "provider": "openai", "key": KEY })).await;
    let models = made["models"].as_array().unwrap();
    assert_eq!(models.len(), 2, "{models:?}");
    assert_eq!(models[0]["name"], "GPT-6.2 Sol");

    let output = json!([
        { "type": "reasoning", "id": "rs_1", "encrypted_content": "secret thoughts", "summary": [] },
        { "type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "count", "arguments": "{\"of\":\"posts\"}" },
    ]);
    openai.will_say(&[
        json!({ "type": "response.created", "response": {} }),
        json!({ "type": "response.output_text.delta", "delta": "Let me " }),
        json!({ "type": "response.output_text.delta", "delta": "look." }),
        json!({ "type": "response.completed", "response": { "output": output, "usage": {
            "input_tokens": 1000, "input_tokens_details": { "cached_tokens": 400 }, "output_tokens": 100 } } }),
    ]);
    let events = ask(&env.admin, hello()).await;
    assert_eq!(text(&events), "Let me look.");
    assert_eq!(
        of(&events, "message_delta")["delta"]["stop_reason"],
        "tool_use"
    );
    // 600 at $2, 400 at $0.10 and 100 at $10 for a million.
    assert_eq!(of(&events, "contentera_usage")["cost"], "0.00224");
    let said = blocks(&events);
    assert_eq!(said[2]["input"], json!({ "of": "posts" }));
    let (path, _, sent) = openai.last();
    assert_eq!(path, "/v1/responses");
    assert_eq!(sent["store"], false);

    openai.will_say(&[
        json!({ "type": "response.output_text.delta", "delta": "Three." }),
        json!({ "type": "response.completed", "response": { "output": [], "usage": { "input_tokens": 1, "output_tokens": 1 } } }),
    ]);
    let next = turn(json!([
        { "role": "user", "content": "Hello" },
        { "role": "assistant", "content": said },
        { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "call_1", "content": "3" }] },
    ]));
    let events = ask(&env.admin, next).await;
    assert_eq!(
        of(&events, "message_delta")["delta"]["stop_reason"],
        "end_turn"
    );
    let input = &openai.last().2["input"];
    assert_eq!(input[1], output[0]);
    assert_eq!(input[2], output[1]);
    assert_eq!(input[3]["output"], "3");

    // It fails after it started.
    openai.will_say(&[
        json!({ "type": "response.failed", "response": { "error": { "message": "overheated" } } }),
    ]);
    let events = ask(&env.admin, hello()).await;
    assert_eq!(
        events.last().unwrap()["error"]["message"],
        "overheated",
        "{events:?}"
    );
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn gemini_gets_its_signature_back() {
    let google = Mock::start(json!({ "object": "list", "data": [
        { "id": "models/gemini-3.8-flash", "object": "model" },
        { "id": "models/gemini-3.8-flash-preview-tts", "object": "model" },
    ] }))
    .await;
    let env = Env::with_options(options(&[(Provider::Google, &google)])).await;
    connect(&env.admin, json!({ "provider": "google", "key": KEY })).await;
    let call = |id: &str, of: &str| {
        json!({ "index": 0, "id": id, "type": "function",
            "function": { "name": "count", "arguments": json!({ "of": of }).to_string() },
            "extra_content": { "google": { "thought_signature": format!("sig {id}") } } })
    };
    google.will_say(&[
        json!({ "choices": [{ "index": 0, "delta": { "role": "assistant", "tool_calls": [call("a", "posts")] } }] }),
        json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [call("b", "pages")] }, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 150 } }),
    ]);
    let events = ask(&env.admin, hello()).await;
    assert_eq!(
        of(&events, "message_delta")["delta"]["stop_reason"],
        "tool_use"
    );
    // The thinking is in the total only.
    assert_eq!(of(&events, "contentera_usage")["output_tokens"], 50);
    let said = blocks(&events);
    assert_eq!(said.len(), 3, "{said:?}");

    google.will_say(&[
        json!({ "choices": [{ "delta": { "content": "Done" }, "finish_reason": "stop" }] }),
    ]);
    let next = turn(json!([
        { "role": "user", "content": "Hello" },
        { "role": "assistant", "content": said },
        { "role": "user", "content": [
            { "type": "tool_result", "tool_use_id": "a", "content": "3" },
            { "type": "tool_result", "tool_use_id": "b", "content": "4" },
        ] },
    ]));
    assert_eq!(text(&ask(&env.admin, next).await), "Done");
    let messages = &google.last().2["messages"];
    let calls = messages[2]["tool_calls"].as_array().unwrap();
    assert_eq!(
        calls[1]["extra_content"]["google"]["thought_signature"],
        "sig b"
    );
    assert!(calls[1].get("index").is_none());
    assert_eq!(messages[4]["tool_call_id"], "b");
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_platform() {
    let own =
        Mock::start(json!({ "object": "list", "data": [{ "id": "house-7b", "object": "model" }] }))
            .await;
    let env = Env::with_options(options(&[])).await;
    let pool = env.db.pool(1).await;
    let admin = &env.admin;
    // The address without `/v1` is enough.
    let host = own.base.trim_end_matches("/v1");
    let made = connect(
        admin,
        json!({ "provider": "custom", "address": host, "name": "Our own", "key": KEY }),
    )
    .await;
    assert_eq!(made["address"], own.base);
    assert_eq!(made["models"][0]["price"], Value::Null);
    let path = format!("/ai/connections/{}", made["id"].as_str().unwrap());

    // It sends its call in pieces, without saying what it used.
    let pieces = [
        json!({ "delta": { "content": "Hm" } }),
        json!({ "delta": { "tool_calls": [{ "index": 0, "id": "x", "function": { "name": "count", "arguments": "{\"of\":" } }] } }),
        json!({ "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": "\"posts\"}" } }] } }),
        json!({ "delta": {}, "finish_reason": "tool_calls" }),
    ];
    let pieces: Vec<Value> = pieces.iter().map(|p| json!({ "choices": [p] })).collect();
    own.will_say(&pieces);
    let events = ask(admin, hello()).await;
    assert_eq!(
        blocks(&events)[1],
        json!({ "type": "tool_use", "id": "x", "name": "count", "input": { "of": "posts" } })
    );
    let usage = of(&events, "contentera_usage");
    assert_eq!(usage["cost"], Value::Null);
    assert!(usage["input_tokens"].as_i64().unwrap() > 10, "{usage}");

    // An administrator knows the price. Checking again keeps it.
    let price =
        json!({ "models": [{ "model": "house-7b", "price": { "input": "1", "output": "2.5" } }] });
    let (s, b) = admin.put(&format!("{path}/models"), price).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (_, b) = admin.post(&format!("{path}/check"), json!({})).await;
    assert_eq!(b["data"]["models"][0]["price"]["source"], "manual", "{b}");
    let (s, _) = admin
        .put(
            &format!("{path}/models"),
            json!({ "models": [], "default": "nothing" }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // The person leaves while it writes: what it wrote so far counts.
    own.will_say(&[
        json!({ "choices": [{ "delta": { "content": "a".repeat(400) } }] }),
        json!({ "choices": [{ "delta": { "content": "b" }, "finish_reason": "stop" }] }),
    ]);
    let reply = common::raw(admin, "/agent/model", hello()).await;
    let mut body = reply.into_body().into_data_stream();
    body.next().await.unwrap().unwrap();
    drop(body);
    let mut requests = 0;
    for _ in 0..100 {
        requests = sqlx::query_scalar::<_, i64>(
            "SELECT requests FROM ochna_ai_usage WHERE cost > 0 OR requests > 1",
        )
        .fetch_optional(&pool)
        .await
        .unwrap()
        .unwrap_or(0);
        if requests == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(requests, 2);

    // Addresses that no key may go to.
    for bad in [
        "http://169.254.169.254/latest",
        "http://8.8.8.8/v1",
        "nonsense://x",
    ] {
        let body = json!({ "provider": "custom", "address": bad, "key": KEY });
        let (s, b) = admin.post("/ai/connections/try", body).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}: {b}");
    }
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn who_may_use_a_connection() {
    let claude = Mock::start(claude_models()).await;
    let env = Env::with_options(options(&[(Provider::Anthropic, &claude)])).await;
    let role = env.role("writers").await;
    let (_, writer) = env.user("writer", Some(&role)).await;
    let made = connect(&env.admin, json!({ "key": KEY })).await;
    let path = format!("/ai/connections/{}", made["id"].as_str().unwrap());

    // Without the admin app there are no models.
    assert_eq!(writer.get("/ai/models").await.0, StatusCode::FORBIDDEN);
    let app = json!({ "app_access": true });
    let (s, b) = env.admin.patch(&format!("/roles/{role}"), app).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    // A session keeps what it had when it began.
    let (_, writer) = env.user("writer", Some(&role)).await;
    let models = async || {
        let (s, b) = writer.get("/ai/models").await;
        assert_eq!(s, StatusCode::OK, "{b}");
        b["data"].as_array().unwrap().len()
    };
    assert_eq!(models().await, 2);
    for (access, sees) in [
        (json!({ "access": "owner" }), 0),
        (json!({ "access": "roles", "roles": [role] }), 2),
        (
            json!({ "access": "roles", "roles": [uuid::Uuid::new_v4()] }),
            0,
        ),
    ] {
        let (s, b) = env.admin.patch(&path, access.clone()).await;
        assert_eq!(s, StatusCode::OK, "{b}");
        assert_eq!(models().await, sees, "{access}");
    }
    let (s, b) = writer.post("/agent/model", hello()).await;
    assert_eq!(
        (s, &b["error"]["code"]),
        (StatusCode::FORBIDDEN, &json!("ai_not_connected"))
    );

    // Managing them is for administrators, and an agent is not a person.
    assert_eq!(writer.get("/ai/connections").await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        writer
            .post("/ai/connections", json!({ "key": KEY }))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let (_, agent) = env.admin.post("/agents", json!({ "name": "bot" })).await;
    let agent = agent["data"]["id"].as_str().unwrap();
    let (_, token) = env
        .admin
        .post(&format!("/agents/{agent}/tokens"), json!({ "name": "t" }))
        .await;
    let bot = env
        .admin
        .with_token(token["data"]["token"].as_str().unwrap());
    assert_eq!(bot.get("/ai/models").await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        bot.post("/agent/model", hello()).await.0,
        StatusCode::FORBIDDEN
    );
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_a_place_for_keys() {
    let own = Mock::start(json!({ "data": [{ "id": "house-7b" }] })).await;
    let mut opts = options(&[]);
    opts.ai.keys = None;
    let env = Env::with_options(opts).await;
    let pool = env.db.pool(1).await;
    let (_, b) = env.admin.get("/ai/connections").await;
    assert_eq!(b["data"]["can_store_keys"], false);
    let body = json!({ "provider": "custom", "address": own.base, "key": KEY });
    for path in ["/ai/connections/try", "/ai/connections"] {
        let (s, b) = env.admin.post(path, body.clone()).await;
        assert_eq!(
            (s, &b["error"]["code"]),
            (StatusCode::CONFLICT, &json!("ai_keys_not_set_up"))
        );
    }
    assert_eq!(count(&pool, "ochna_ai_connections").await, 0);
    env.cleanup().await;
}

/// The sign-in of OpenAI and its API, with tokens it counts up.
#[derive(Clone, Default)]
struct Accounts {
    base: String,
    /// What it gives next: person, nonce, seconds.
    next: Arc<Mutex<(String, String, i64)>>,
    /// How many tokens it gave; only the last pair works.
    given: Arc<Mutex<usize>>,
    revoked: Arc<Mutex<Vec<String>>>,
    asked: Arc<Mutex<Vec<Value>>>,
}

/// The first test vector of RFC 8032, in the format of PKCS 8.
fn test_key() -> (jsonwebtoken::EncodingKey, &'static str) {
    let der = "302e020100300506032b6570042204209d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
    let der: Vec<u8> = (0..der.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&der[i..i + 2], 16).unwrap())
        .collect();
    (
        jsonwebtoken::EncodingKey::from_ed_der(&der),
        "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo",
    )
}

impl Accounts {
    async fn start() -> Accounts {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = Accounts {
            base: format!("http://{}", listener.local_addr().unwrap()),
            ..Accounts::default()
        };
        let app = Router::new()
            .fallback(any(accounts_answer))
            .with_state(a.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        a
    }

    fn gives(&self, person: &str, nonce: &Value, seconds: i64) {
        let nonce = nonce.as_str().unwrap().to_string();
        *self.next.lock().unwrap() = (person.into(), nonce, seconds);
    }
}

async fn accounts_answer(
    State(a): State<Accounts>,
    uri: Uri,
    h: HeaderMap,
    body: String,
) -> Response {
    let form: std::collections::HashMap<String, String> =
        reqwest::Url::parse(&format!("http://x/?{body}"))
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
    let bearer = h
        .get("authorization")
        .map(|v| v.to_str().unwrap().to_string());
    let last = *a.given.lock().unwrap();
    let no = |status: StatusCode, b: Value| (status, Json(b)).into_response();
    match uri.path() {
        "/.well-known/openid-configuration" => Json(json!({
            "jwks_uri": format!("{}/keys", a.base), "revocation_endpoint": format!("{}/revoke", a.base) }))
        .into_response(),
        "/keys" => Json(json!({ "keys": [{ "kty": "OKP", "crv": "Ed25519", "kid": "k1",
            "alg": "EdDSA", "x": test_key().1 }] }))
        .into_response(),
        "/revoke" => {
            a.revoked.lock().unwrap().push(form["token"].clone());
            StatusCode::OK.into_response()
        }
        "/api/accounts/oauth/token" => {
            // So that two requests at the same time can meet here.
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            if form["client_id"] != "oaiapp_1" {
                return no(StatusCode::BAD_REQUEST, json!({ "error": "invalid_client" }));
            }
            let good = match form["grant_type"].as_str() {
                "refresh_token" => form["refresh_token"] == format!("refresh-{last}"),
                _ => form["code"] == "good" && form["code_verifier"].len() == 43,
            };
            if !good {
                return no(StatusCode::BAD_REQUEST, json!({ "error": { "code": "invalid_grant" } }));
            }
            *a.given.lock().unwrap() += 1;
            let n = last + 1;
            let (person, nonce, seconds) = a.next.lock().unwrap().clone();
            let mut header = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::EdDSA);
            header.kid = Some("k1".into());
            let claims = json!({ "iss": a.base, "aud": "oaiapp_1", "sub": person, "nonce": nonce,
                "exp": chrono::Utc::now().timestamp() + 600 });
            let id = jsonwebtoken::encode(&header, &claims, &test_key().0).unwrap();
            Json(json!({ "access_token": format!("access-{n}"), "refresh_token": format!("refresh-{n}"),
                "id_token": id, "token_type": "Bearer", "expires_in": seconds,
                "scope": "openid resource.invoke chatgpt.tokens.use.direct" }))
            .into_response()
        }
        _ if bearer != Some(format!("Bearer access-{last}")) => {
            no(StatusCode::UNAUTHORIZED, json!({ "detail": "no" }))
        }
        "/v1/models" => Json(json!({ "models": [
            { "slug": "gpt-6.2-sol", "display_name": "GPT-6.2 Sol", "visibility": "list" },
            { "slug": "gpt-secret", "display_name": "Secret", "visibility": "hide" } ] }))
        .into_response(),
        "/v1/responses" => {
            let body: Value = serde_json::from_str(&body).unwrap();
            let used_up = body["input"].to_string().contains("too much");
            a.asked.lock().unwrap().push(body);
            let done = if used_up {
                json!({ "type": "response.failed", "response": { "error": { "code": "subscription_sharing_usage_limit_exceeded" } } })
            } else {
                json!({ "type": "response.completed", "response": { "output": [], "usage": { "input_tokens": 9, "output_tokens": 2 } } })
            };
            let hi = json!({ "type": "response.output_text.delta", "delta": "Hi" });
            ([("content-type", "text/event-stream")], format!("data: {hi}\n\ndata: {done}\n\n")).into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_with_chatgpt() {
    let openai = Accounts::start().await;
    let mut opts = options(&[]);
    opts.ai.accounts = Some(openai.base.clone());
    let api = format!("{}/v1", openai.base);
    opts.ai.addresses.insert(Provider::ChatGpt, api);
    let env = Env::with_options(opts).await;
    let pool = env.db.pool(1).await;
    let admin = &env.admin;
    let back = "http://127.0.0.1:8081/developer/ai-models";
    let begin = async |connection: Value| {
        let body = json!({ "provider": "chatgpt", "redirect": back, "connection": connection });
        let (s, b) = admin.post("/ai/sign-in", body).await;
        assert_eq!(s, StatusCode::OK, "{b}");
        b["data"].clone()
    };
    let finish = async |start: &Value, connection: &Value, nonce: &Value| {
        let body = json!({ "provider": "chatgpt", "redirect": back, "connection": connection, "code": "good",
            "client_id": "oaiapp_1", "verifier": start["verifier"], "nonce": nonce });
        admin.post("/ai/sign-in/finish", body).await
    };

    // Only on the person's own computer, and never with a key.
    let far =
        json!({ "provider": "chatgpt", "redirect": "https://cms.example.com/developer/ai-models" });
    let (s, _) = admin.post("/ai/sign-in", far).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = admin
        .post(
            "/ai/connections",
            json!({ "provider": "chatgpt", "key": KEY }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // An answer that belongs to another start is not taken.
    let start = begin(Value::Null).await;
    assert!(
        start["url"]
            .as_str()
            .unwrap()
            .contains("dynamic_agent_client")
    );
    openai.gives("ann", &json!("other"), 60);
    let (s, b) = finish(&start, &Value::Null, &start["nonce"]).await;
    assert_eq!(s, StatusCode::BAD_GATEWAY, "{b}");
    assert_eq!(count(&pool, "ochna_ai_connections").await, 0);

    openai.gives("ann", &start["nonce"], 60);
    let (s, b) = finish(&start, &Value::Null, &start["nonce"]).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let made = &b["data"];
    assert_eq!(
        (&made["access"], &made["billing"]),
        (&json!("owner"), &json!("plan"))
    );
    assert_eq!(made["models"].as_array().unwrap().len(), 1, "{made}");
    assert_eq!(made["models"][0]["price"], Value::Null);
    assert_eq!(made["key_hint"], Value::Null);
    let stored: String = sqlx::query("SELECT row_to_json(c)::text FROM ochna_ai_connections c")
        .fetch_one(&pool)
        .await
        .unwrap()
        .get(0);
    assert!(!stored.contains("access-") && !stored.contains("refresh-"));
    let path = format!("/ai/connections/{}", made["id"].as_str().unwrap());
    let (s, _) = admin.patch(&path, json!({ "access": "everyone" })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // It is about to end. Two requests at the same time renew it once.
    openai.gives("ann", &json!(""), 3600);
    let before = *openai.given.lock().unwrap();
    let (one, two) = tokio::join!(ask(admin, hello()), ask(admin, hello()));
    assert_eq!((text(&one), text(&two)), ("Hi".into(), "Hi".into()));
    assert_eq!(*openai.given.lock().unwrap(), before + 1);
    assert_eq!(of(&one, "contentera_usage")["cost"], Value::Null);
    let sent = openai.asked.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        (&sent["store"], &sent["stream"]),
        (&json!(false), &json!(true))
    );
    assert!(sent.get("max_output_tokens").is_none());

    // The plan has nothing left.
    let events = ask(
        admin,
        turn(json!([{ "role": "user", "content": "too much" }])),
    )
    .await;
    let why = events.last().unwrap()["error"]["message"].to_string();
    assert!(why.contains("ChatGPT plan has reached its limit"), "{why}");

    // OpenAI ends the sign-in. The same person signs in again, nobody else.
    *openai.given.lock().unwrap() += 1;
    let (_, b) = admin.post("/agent/model", hello()).await;
    assert_eq!(b["error"]["code"], "ai_key_refused", "{b}");
    let c = only_connection(admin).await;
    assert_eq!(c["trouble"], "key_refused");
    let start = begin(c["id"].clone()).await;
    assert!(
        start["url"]
            .as_str()
            .unwrap()
            .contains("client_id=oaiapp_1")
    );
    openai.gives("bob", &start["nonce"], 3600);
    let (s, b) = finish(&start, &c["id"], &start["nonce"]).await;
    assert_eq!(s, StatusCode::BAD_GATEWAY, "{b}");
    openai.gives("ann", &start["nonce"], 3600);
    let (s, b) = finish(&start, &c["id"], &start["nonce"]).await;
    assert_eq!(
        (s, &b["data"]["status"]),
        (StatusCode::OK, &json!("ready")),
        "{b}"
    );
    assert_eq!(text(&ask(admin, hello()).await), "Hi");

    let (s, _) = admin.delete(&path).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let last = format!("refresh-{}", openai.given.lock().unwrap());
    assert_eq!(*openai.revoked.lock().unwrap(), [last]);
    env.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_with_openrouter() {
    let seen: Arc<Mutex<Value>> = Arc::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let app = Router::new()
        .route(
            "/v1/auth/keys",
            axum::routing::post(async |State(seen): State<Arc<Mutex<Value>>>, Json(b): Json<Value>| {
                let good = b["code"] == "good";
                *seen.lock().unwrap() = b;
                if good {
                    Json(json!({ "key": "sk-or-v1-0123456789-made" })).into_response()
                } else {
                    (StatusCode::FORBIDDEN, Json(json!({ "error": { "message": "Invalid code" } }))).into_response()
                }
            }),
        )
        .route("/v1/key", any(async || Json(json!({ "data": {} }))))
        .route("/v1/models", any(async || Json(json!({ "data": [
            { "id": "openai/gpt-6.2-sol", "name": "OpenAI: GPT-6.2 Sol", "supported_parameters": ["tools"],
              "pricing": { "prompt": "0.000002", "completion": "0.00001" } }] }))))
        .with_state(seen.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut opts = options(&[]);
    opts.ai.addresses.insert(Provider::OpenRouter, base);
    let env = Env::with_options(opts).await;
    let back = "https://cms.example.com/developer/ai-models";
    let (s, b) = env
        .admin
        .post(
            "/ai/sign-in",
            json!({ "provider": "openrouter", "redirect": back }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let finish = async |code: &str| {
        let body = json!({ "provider": "openrouter", "redirect": back, "code": code,
            "verifier": b["data"]["verifier"], "monthly_limit": "50" });
        env.admin.post("/ai/sign-in/finish", body).await
    };
    let (_, bad) = finish("bad").await;
    assert_eq!(bad["error"]["code"], "ai_unavailable", "{bad}");
    let (s, made) = finish("good").await;
    assert_eq!(s, StatusCode::OK, "{made}");
    assert_eq!(seen.lock().unwrap()["code_verifier"], b["data"]["verifier"]);
    let c = only_connection(&env.admin).await;
    assert_eq!(
        (&c["key_hint"], &c["access"]),
        (&json!("made"), &json!("everyone"))
    );
    assert_eq!(number(&c["monthly_limit"]), 50.0);
    env.cleanup().await;
}

fn number(amount: &Value) -> f64 {
    amount.as_str().unwrap().parse().unwrap()
}
