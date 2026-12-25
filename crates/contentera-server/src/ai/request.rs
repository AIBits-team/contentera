//! A turn of the conversation, in the words of each provider.
//!
//! The browser always sends the Messages format. What a provider wants back
//! word for word in the next step (encrypted reasoning, signatures of tool
//! calls) travels through the browser inside a `thinking` block whose
//! signature starts with [`KEPT`].

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Protocol;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    /// From the list of models; absent: the default.
    #[serde(default)]
    pub model: Option<String>,
    pub system: String,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub tools: Vec<Tool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub role: Role,
    pub content: Content,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Content {
    Text(String),
    Blocks(Vec<Value>),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub input_schema: Value,
}

const KEPT: &str = "contentera.";

/// What `model` said, in its provider's own words, as a block for the browser.
pub fn keep(model: &str, said: &Value) -> Value {
    let kept = json!({ "model": model, "said": said }).to_string();
    json!({ "type": "thinking", "thinking": "", "signature": format!("{KEPT}{}", STANDARD.encode(kept)) })
}

fn kept(block: &Value) -> Option<&str> {
    (block["type"] == "thinking")
        .then(|| block["signature"].as_str()?.strip_prefix(KEPT))
        .flatten()
}

/// The assistant's turn as `model` itself said it.
fn said(blocks: &[Value], model: &str) -> Option<Value> {
    let raw = STANDARD
        .decode(blocks.iter().find_map(kept)?)
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())?;
    (raw["model"] == model).then(|| raw["said"].clone())
}

/// The text of a text block, or of what a tool answered.
fn text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn blocks(content: &Content) -> Vec<Value> {
    match content {
        Content::Text(t) => vec![json!({ "type": "text", "text": t })],
        Content::Blocks(b) => b.clone(),
    }
}

fn arguments(call: &Value) -> String {
    match &call["input"] {
        Value::Null => "{}".into(),
        input => input.to_string(),
    }
}

impl Turn {
    /// The body of a request, without what only a chat needs.
    pub fn body(&self, protocol: Protocol, model: &str) -> Value {
        match protocol {
            Protocol::Messages => self.messages_body(model),
            Protocol::Chat => self.chat_body(model),
            Protocol::Responses => self.responses_body(model),
        }
    }

    fn messages_body(&self, model: &str) -> Value {
        let messages: Vec<Value> = self
            .messages
            .iter()
            .map(|m| {
                let content: Vec<Value> = blocks(&m.content)
                    .into_iter()
                    .filter(|b| kept(b).is_none())
                    .collect();
                json!({ "role": m.role, "content": content })
            })
            .collect();
        let mut body = json!({ "model": model, "messages": messages });
        if !self.system.is_empty() {
            body["system"] = json!(self.system);
        }
        if !self.tools.is_empty() {
            body["tools"] = json!(self.tools);
        }
        body
    }

    fn chat_body(&self, model: &str) -> Value {
        let mut messages = Vec::new();
        if !self.system.is_empty() {
            messages.push(json!({ "role": "system", "content": self.system }));
        }
        for m in &self.messages {
            let blocks = blocks(&m.content);
            let texts = blocks.iter().filter(|b| b["type"] == "text");
            let spoken = texts
                .map(|b| text(&b["text"]))
                .collect::<Vec<_>>()
                .join("\n");
            match m.role {
                Role::User => {
                    for b in blocks.iter().filter(|b| b["type"] == "tool_result") {
                        messages.push(json!({ "role": "tool", "tool_call_id": b["tool_use_id"], "content": text(&b["content"]) }));
                    }
                    if !spoken.is_empty() {
                        messages.push(json!({ "role": "user", "content": spoken }));
                    }
                }
                Role::Assistant => {
                    if let Some(said) = said(&blocks, model) {
                        messages.push(said);
                        continue;
                    }
                    let calls: Vec<Value> = blocks
                        .iter()
                        .filter(|b| b["type"] == "tool_use")
                        .map(|b| {
                            json!({ "id": b["id"], "type": "function",
                            "function": { "name": b["name"], "arguments": arguments(b) } })
                        })
                        .collect();
                    let mut message = json!({ "role": "assistant", "content": spoken });
                    if !calls.is_empty() {
                        message["tool_calls"] = json!(calls);
                    }
                    messages.push(message);
                }
            }
        }
        let mut body = json!({ "model": model, "messages": messages });
        if !self.tools.is_empty() {
            body["tools"] = self
                .tools
                .iter()
                .map(|t| {
                    json!({ "type": "function", "function": { "name": t.name,
                        "description": t.description, "parameters": t.input_schema } })
                })
                .collect();
        }
        body
    }

    fn responses_body(&self, model: &str) -> Value {
        let mut input = Vec::new();
        for m in &self.messages {
            let blocks = blocks(&m.content);
            if m.role == Role::Assistant
                && let Some(Value::Array(items)) = said(&blocks, model)
            {
                input.extend(items);
                continue;
            }
            let kind = if m.role == Role::User {
                "input_text"
            } else {
                "output_text"
            };
            for b in &blocks {
                match b["type"].as_str() {
                    Some("text") => input.push(json!({ "role": m.role,
                        "content": [{ "type": kind, "text": b["text"] }] })),
                    Some("tool_use") => input.push(json!({ "type": "function_call",
                        "call_id": b["id"], "name": b["name"], "arguments": arguments(b) })),
                    Some("tool_result") => input.push(json!({ "type": "function_call_output",
                        "call_id": b["tool_use_id"], "output": text(&b["content"]) })),
                    _ => {}
                }
            }
        }
        let mut body = json!({ "model": model, "input": input });
        if !self.system.is_empty() {
            body["instructions"] = json!(self.system);
        }
        if !self.tools.is_empty() {
            body["tools"] = self
                .tools
                .iter()
                .map(|t| {
                    json!({ "type": "function", "name": t.name, "description": t.description,
                        "parameters": t.input_schema, "strict": false })
                })
                .collect();
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(replayed: Value) -> Turn {
        serde_json::from_value(json!({
            "system": "Be kind.",
            "messages": [
                { "role": "user", "content": "How many?" },
                { "role": "assistant", "content": [
                    replayed,
                    { "type": "text", "text": "Let me look." },
                    { "type": "tool_use", "id": "c1", "name": "count", "input": { "of": "posts" } },
                ] },
                { "role": "user", "content": [
                    { "type": "tool_result", "tool_use_id": "c1", "content": "{\"n\":3}" },
                ] },
            ],
            "tools": [{ "name": "count", "description": "Counts", "input_schema": { "type": "object" } }],
        }))
        .unwrap()
    }

    #[test]
    fn chat_completions() {
        let said = json!({ "role": "assistant", "content": null, "tool_calls": [{ "id": "c1", "extra_content": { "google": { "thought_signature": "s" } } }] });
        let body = turn(keep("gemini", &said)).body(Protocol::Chat, "gemini");
        assert_eq!(body["messages"][2], said);
        assert_eq!(
            body["messages"][3],
            json!({ "role": "tool", "tool_call_id": "c1", "content": "{\"n\":3}" })
        );
        // Another model does not get what was kept for this one.
        let body = turn(keep("gemini", &said)).body(Protocol::Chat, "other");
        assert_eq!(
            body["messages"][2],
            json!({ "role": "assistant", "content": "Let me look.", "tool_calls": [{ "id": "c1", "type": "function",
                "function": { "name": "count", "arguments": "{\"of\":\"posts\"}" } }] })
        );
        assert_eq!(body["tools"][0]["function"]["name"], "count");
    }

    #[test]
    fn responses() {
        let said = json!([{ "type": "reasoning", "encrypted_content": "x" }, { "type": "function_call", "call_id": "c1" }]);
        let body = turn(keep("gpt", &said)).body(Protocol::Responses, "gpt");
        assert_eq!(body["instructions"], "Be kind.");
        assert_eq!(body["input"][1], said[0]);
        assert_eq!(body["input"][2], said[1]);
        assert_eq!(
            body["input"][3],
            json!({ "type": "function_call_output", "call_id": "c1", "output": "{\"n\":3}" })
        );
        let body = turn(keep("gpt", &said)).body(Protocol::Responses, "gpt-2");
        assert_eq!(body["input"][2]["type"], "function_call");
        assert_eq!(body["input"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn messages_keep_the_thinking_of_claude_and_nothing_of_the_others() {
        let own = json!({ "type": "thinking", "thinking": "", "signature": "EqQB" });
        let body = turn(own.clone()).body(Protocol::Messages, "claude");
        assert_eq!(body["messages"][1]["content"][0], own);
        let body = turn(keep("gpt", &json!([]))).body(Protocol::Messages, "claude");
        assert_eq!(body["messages"][1]["content"][0]["type"], "text");
    }
}
