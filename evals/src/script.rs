//! Scripted replies in place of a model (`evals/scripts.yaml`): scenario id
//! to the turns of an agent that does the right thing. They prove the runner,
//! the graders and the agent service without a model and without cost; they
//! say nothing about how good a model is.
//!
//! A turn is one of
//!
//! * `{call: <tool>, with: {...}}`: a tool call; `{$ref: <item key>}` is an
//!   item's id and `{$last: <JSON pointer>}` a value of the
//!   newest tool result that has it;
//! * `{plan: <title>}`: show a plan of one step;
//! * `{say: <text>}`: a reply.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::Path as UrlPath,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::world::fill;

pub type Scripts = BTreeMap<String, Vec<Value>>;

pub fn load(path: &Path) -> Result<Scripts, String> {
    serde_json::from_value(crate::read_yaml(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

/// One trial's script.
#[derive(Clone)]
pub struct Script {
    turns: Arc<Mutex<std::vec::IntoIter<Value>>>,
    ids: BTreeMap<String, String>,
    /// What the stand-in's calls were answered with.
    results: Arc<Mutex<Vec<Value>>>,
}

/// What the agent does next.
enum Next {
    Call(String, Value),
    Say(String),
}

impl Script {
    pub fn new(turns: Vec<Value>, ids: BTreeMap<String, String>) -> Script {
        let turns = Arc::new(Mutex::new(turns.into_iter()));
        Script {
            turns,
            ids,
            results: Arc::default(),
        }
    }

    /// Turns the agent did not get to.
    pub fn left(&self) -> usize {
        self.turns.lock().expect("script").len()
    }

    fn heard(&self) -> Vec<Value> {
        self.results.lock().expect("results").clone()
    }

    fn next(&self, results: &[Value]) -> Result<Next, String> {
        let turn = self.turns.lock().expect("script").next();
        let turn = turn.ok_or("the script has no more turns")?;
        if let Some(text) = turn["say"].as_str() {
            return Ok(Next::Say(text.into()));
        }
        if let Some(title) = turn["plan"].as_str() {
            let step = json!({ "title": title, "size": "small", "needs_approval": true });
            return Ok(Next::Call(
                "show_plan".into(),
                json!({ "title": title, "steps": [step] }),
            ));
        }
        let tool = turn["call"].as_str().ok_or(format!("not a turn: {turn}"))?;
        let args = if turn["with"].is_null() {
            json!({})
        } else {
            fill(&turn["with"], &self.ids, results)?
        };
        Ok(Next::Call(tool.into(), args))
    }

    /// A model that speaks Claude's streaming API.
    pub fn model(self) -> Router {
        let answer = move |Json(request): Json<Value>| async move {
            let blocks = request["messages"].as_array().into_iter().flatten();
            let blocks = blocks.flat_map(|m| m["content"].as_array().into_iter().flatten());
            let results: Vec<Value> = blocks
                .filter(|b| b["type"] == "tool_result")
                .filter_map(|b| b["content"].as_str().or(b["content"][0]["text"].as_str()))
                .filter_map(|text| serde_json::from_str(text).ok())
                .collect();
            match self.next(&results) {
                Ok(next) => stream(&model_events(next)),
                Err(e) => refuse(&e),
            }
        };
        Router::new().route("/v1/messages", post(answer))
    }

    /// The smallest service that can take the agent's place: it plays the
    /// script against `/mcp` and waits where the real one waits.
    pub fn stand_in(self, contentera: String) -> Router {
        let answer = move |UrlPath((_, _)): UrlPath<(String, String)>, headers: HeaderMap| async move {
            let http = reqwest::Client::new();
            let token = headers.get(header::AUTHORIZATION).cloned();
            let mut events = Vec::new();
            loop {
                events.push(json!({ "type": "usage", "input": 100, "output": 10, "cached": 0 }));
                let (tool, args) = match self.next(&self.heard()) {
                    Ok(Next::Say(text)) => {
                        events.push(json!({ "type": "done", "text": text }));
                        return stream(&events);
                    }
                    Ok(Next::Call(tool, args)) => (tool, args),
                    Err(e) => return refuse(&e),
                };
                if tool == "show_plan" {
                    let wait = json!({ "id": "plan", "kind": "plan", "plan": args });
                    events.push(json!({ "type": "waiting", "wait": wait }));
                    return stream(&events);
                }
                let rpc = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                                  "params": { "name": tool, "arguments": args } });
                let mut request = http
                    .post(format!("{contentera}/mcp"))
                    .header(header::ACCEPT, "application/json, text/event-stream")
                    .header("mcp-protocol-version", "2025-11-25")
                    .json(&rpc);
                if let Some(token) = &token {
                    request = request.header(header::AUTHORIZATION, token);
                }
                let body = match request.send().await {
                    Ok(r) => r.json::<Value>().await.unwrap_or_default(),
                    Err(e) => return refuse(&e.to_string()),
                };
                if !body["result"].is_object() {
                    events.push(json!({ "type": "error", "message": format!("{tool}: {body}") }));
                    return stream(&events);
                }
                let last = body["result"]["structuredContent"].clone();
                self.results.lock().expect("results").push(last.clone());
                let id = last["change_set"]["id"].as_str().or(last["id"].as_str());
                let changed = last["applied"].is_boolean() || last["change_set"].is_object();
                if let (Some(id), true) = (id, changed) {
                    let wait =
                        json!({ "id": id, "kind": "change_set", "change_set": { "id": id } });
                    events.push(json!({ "type": "waiting", "wait": wait }));
                    return stream(&events);
                }
            }
        };
        Router::new()
            .route("/health", get(|| async { "ok" }))
            .route("/v1/threads/{thread}/{action}", post(answer))
    }
}

fn model_events(next: Next) -> Vec<Value> {
    let usage = json!({ "input_tokens": 100, "output_tokens": 10,
                        "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0 });
    // The agent takes a message with an id it knows for a new version of that message.
    let unique = |kind: &str| format!("{kind}_{}", uuid::Uuid::new_v4().simple());
    let (block, delta, reason) = match next {
        Next::Say(text) => (
            json!({ "type": "text", "text": "" }),
            json!({ "type": "text_delta", "text": text }),
            "end_turn",
        ),
        Next::Call(name, args) => (
            json!({ "type": "tool_use", "id": unique("toolu"),
                    "name": name, "input": {} }),
            json!({ "type": "input_json_delta", "partial_json": args.to_string() }),
            "tool_use",
        ),
    };
    vec![
        json!({ "type": "message_start", "message": {
            "id": unique("msg"), "type": "message", "role": "assistant", "model": "scripted",
            "content": [], "stop_reason": null, "stop_sequence": null, "usage": usage } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": block }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": reason, "stop_sequence": null },
                "usage": { "output_tokens": 10 } }),
        json!({ "type": "message_stop" }),
    ]
}

fn stream(events: &[Value]) -> Response {
    let mut body = String::new();
    for e in events {
        // Claude's clients read the name of an event, the agent service's client does not.
        if e["type"]
            .as_str()
            .is_some_and(|t| t.starts_with("message") || t.starts_with("content"))
        {
            body += &format!("event: {}\n", e["type"].as_str().unwrap_or_default());
        }
        body += &format!("data: {e}\n\n");
    }
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

/// 400, which no client tries again.
fn refuse(why: &str) -> Response {
    let error =
        json!({ "type": "error", "error": { "type": "invalid_request_error", "message": why } });
    (StatusCode::BAD_REQUEST, Json(error)).into_response()
}
