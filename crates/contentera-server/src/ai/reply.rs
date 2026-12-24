//! What a provider streams, as events of the Messages format.

use std::mem;

use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{PLAN_USED, PLAN_USED_TEXT, Protocol, Used, request::keep};

/// Reads the events of one reply. [`Reader::read`] answers the events for the
/// browser; the last one is `message_stop` or `error`.
pub struct Reader {
    model: String,
    said: Said,
    started: bool,
    /// The text block that is open.
    open: Option<usize>,
    blocks: usize,
    /// What the provider reported.
    pub used: Option<Used>,
    /// Characters of the reply so far.
    pub seen: usize,
}

enum Said {
    Messages,
    Chat {
        text: String,
        calls: Vec<Map<String, Value>>,
        /// Fields the provider may want back, such as its reasoning.
        extra: Map<String, Value>,
        finish: Option<String>,
    },
    Responses,
}

fn count(v: &Value) -> i64 {
    v.as_i64().unwrap_or(0).max(0)
}

pub fn error(message: impl Into<String>) -> Value {
    json!({ "type": "error", "error": { "type": "api_error", "message": message.into() } })
}

/// Text of a delta: Mistral sends parts instead of a string.
fn delta_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect(),
        _ => String::new(),
    }
}

/// Add a streamed piece: texts and lists grow, the rest is replaced.
fn merge(into: &mut Map<String, Value>, piece: &Map<String, Value>) {
    for (key, new) in piece {
        match (into.get_mut(key), new) {
            (_, Value::Null) => {}
            (Some(Value::Object(old)), Value::Object(new)) => merge(old, new),
            (Some(Value::Array(old)), Value::Array(new)) => old.extend(new.iter().cloned()),
            (Some(Value::String(old)), Value::String(new))
                if matches!(
                    key.as_str(),
                    "arguments" | "reasoning_content" | "reasoning"
                ) =>
            {
                old.push_str(new)
            }
            (Some(Value::String(old)), Value::String(new)) if new.is_empty() && !old.is_empty() => {
            }
            _ => {
                into.insert(key.clone(), new.clone());
            }
        }
    }
}

impl Reader {
    pub fn new(protocol: Protocol, model: &str) -> Self {
        Reader {
            model: model.to_string(),
            said: match protocol {
                Protocol::Messages => Said::Messages,
                Protocol::Chat => Said::Chat {
                    text: String::new(),
                    calls: Vec::new(),
                    extra: Map::new(),
                    finish: None,
                },
                Protocol::Responses => Said::Responses,
            },
            started: false,
            open: None,
            blocks: 0,
            used: None,
            seen: 0,
        }
    }

    pub fn read(&mut self, event: Value) -> Vec<Value> {
        match self.said {
            Said::Messages => self.read_messages(event),
            Said::Chat { .. } => self.read_chat(&event),
            Said::Responses => self.read_responses(&event),
        }
    }

    /// The provider closed the stream, or said that it is done.
    pub fn end(&mut self) -> Vec<Value> {
        let Said::Chat {
            text,
            calls,
            extra,
            finish: Some(finish),
        } = &mut self.said
        else {
            return vec![error("the reply was cut off")];
        };
        let (text, mut calls, mut extra) = (mem::take(text), mem::take(calls), mem::take(extra));
        for call in &mut calls {
            call.remove("index");
        }
        let reason = match finish.as_str() {
            "length" => "max_tokens",
            "content_filter" => "refusal",
            _ if !calls.is_empty() => "tool_use",
            _ => "end_turn",
        };
        let mut out = self.start();
        out.extend(self.close());
        let own = calls.iter().any(|c| {
            c.keys()
                .any(|k| !matches!(k.as_str(), "id" | "type" | "function"))
        });
        if !calls.is_empty() && (own || !extra.is_empty()) {
            extra.insert("role".into(), json!("assistant"));
            extra.insert("content".into(), json!(text));
            extra.insert("tool_calls".into(), json!(calls));
            let block = keep(&self.model, &Value::Object(extra));
            out.extend(self.block(block, None));
        }
        for call in calls {
            let call = Value::Object(call);
            let f = &call["function"];
            match self.call(&call["id"], &f["name"], &f["arguments"]) {
                Some(events) => out.extend(events),
                None => return vec![error("the model sent an unreadable tool call")],
            }
        }
        out.extend(self.stop(reason));
        out
    }

    fn start(&mut self) -> Vec<Value> {
        if mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        vec![json!({ "type": "message_start", "message": {
            "id": format!("msg_{}", Uuid::new_v4().simple()), "type": "message", "role": "assistant",
            "model": self.model, "content": [], "stop_reason": null,
            "usage": { "input_tokens": 0, "output_tokens": 0 },
        } })]
    }

    fn text(&mut self, text: &str) -> Vec<Value> {
        if text.is_empty() {
            return Vec::new();
        }
        self.seen += text.len();
        let mut out = self.start();
        let index = match self.open {
            Some(i) => i,
            None => {
                let i = self.blocks;
                self.blocks += 1;
                self.open = Some(i);
                out.push(json!({ "type": "content_block_start", "index": i, "content_block": { "type": "text", "text": "" } }));
                i
            }
        };
        out.push(json!({ "type": "content_block_delta", "index": index, "delta": { "type": "text_delta", "text": text } }));
        out
    }

    fn close(&mut self) -> Option<Value> {
        let index = self.open.take()?;
        Some(json!({ "type": "content_block_stop", "index": index }))
    }

    fn block(&mut self, block: Value, delta: Option<Value>) -> Vec<Value> {
        let index = self.blocks;
        self.blocks += 1;
        let mut out =
            vec![json!({ "type": "content_block_start", "index": index, "content_block": block })];
        if let Some(delta) = delta {
            out.push(json!({ "type": "content_block_delta", "index": index, "delta": delta }));
        }
        out.push(json!({ "type": "content_block_stop", "index": index }));
        out
    }

    /// `None`: the arguments are not an object.
    fn call(&mut self, id: &Value, name: &Value, arguments: &Value) -> Option<Vec<Value>> {
        let arguments = arguments.as_str().unwrap_or("").trim();
        let arguments = if arguments.is_empty() {
            "{}"
        } else {
            arguments
        };
        serde_json::from_str::<Map<String, Value>>(arguments).ok()?;
        self.seen += arguments.len();
        Some(self.block(
            json!({ "type": "tool_use", "id": id, "name": name, "input": {} }),
            Some(json!({ "type": "input_json_delta", "partial_json": arguments })),
        ))
    }

    fn stop(&mut self, reason: &str) -> Vec<Value> {
        let u = self.used.unwrap_or_default();
        vec![
            json!({ "type": "message_delta", "delta": { "stop_reason": reason, "stop_sequence": null }, "usage": {
                "input_tokens": u.fresh, "cache_read_input_tokens": u.cached,
                "cache_creation_input_tokens": u.cache_write, "output_tokens": u.output,
            } }),
            json!({ "type": "message_stop" }),
        ]
    }

    fn read_messages(&mut self, event: Value) -> Vec<Value> {
        let usage = match event["type"].as_str() {
            Some("message_start") => &event["message"]["usage"],
            Some("message_delta") => &event["usage"],
            Some("content_block_delta") => {
                let d = &event["delta"];
                let piece = d["text"].as_str().or(d["partial_json"].as_str());
                self.seen += piece.map_or(0, str::len);
                &Value::Null
            }
            Some("error") => {
                let why = event["error"]["message"].as_str().unwrap_or("it failed");
                return vec![error(why)];
            }
            _ => &Value::Null,
        };
        // Every report has the totals so far.
        if usage.is_object() {
            let used = self.used.get_or_insert_default();
            for (field, total) in [
                ("input_tokens", &mut used.fresh),
                ("cache_read_input_tokens", &mut used.cached),
                ("cache_creation_input_tokens", &mut used.cache_write),
                ("output_tokens", &mut used.output),
            ] {
                *total = (*total).max(count(&usage[field]));
            }
        }
        vec![event]
    }

    fn read_chat(&mut self, event: &Value) -> Vec<Value> {
        if !event["error"].is_null() {
            let why = event["error"]["message"].as_str().unwrap_or("it failed");
            return vec![error(why)];
        }
        let usage = &event["usage"];
        if usage.is_object() {
            let input = count(&usage["prompt_tokens"]);
            let details = &usage["prompt_tokens_details"];
            let cached = count(&details["cached_tokens"]).min(input);
            let cache_write = count(&details["cache_write_tokens"]).min(input - cached);
            self.used = Some(Used {
                fresh: input - cached - cache_write,
                cached,
                cache_write,
                // Gemini leaves its thinking out of `completion_tokens`.
                output: count(&usage["completion_tokens"])
                    .max(count(&usage["total_tokens"]) - input),
            });
        }
        let choice = &event["choices"][0];
        let delta = &choice["delta"];
        let piece = delta_text(&delta["content"]);
        let Said::Chat {
            text,
            calls,
            extra,
            finish,
        } = &mut self.said
        else {
            return Vec::new();
        };
        text.push_str(&piece);
        if let Some(reason) = choice["finish_reason"].as_str() {
            *finish = Some(reason.to_string());
        }
        if let Some(fields) = delta.as_object() {
            let own = fields
                .iter()
                .filter(|(k, _)| k.starts_with("reasoning") || *k == "extra_content");
            merge(extra, &own.map(|(k, v)| (k.clone(), v.clone())).collect());
        }
        for new in delta["tool_calls"].as_array().into_iter().flatten() {
            let Some(mut new) = new.as_object().cloned() else {
                continue;
            };
            let index = new.remove("index").and_then(|i| i.as_u64());
            let id = new.get("id").and_then(Value::as_str).unwrap_or("");
            // Some servers give every call the index 0, but its own id.
            let known = calls.iter_mut().rev().find(|c| {
                if id.is_empty() {
                    index.is_none() || c["index"] == json!(index)
                } else {
                    c["id"] == id
                }
            });
            match known {
                Some(call) => merge(call, &new),
                None => {
                    if id.is_empty() {
                        let id = format!("call_{}", Uuid::new_v4().simple());
                        new.insert("id".into(), json!(id));
                    }
                    new.insert("type".into(), json!("function"));
                    new.insert("index".into(), json!(index));
                    calls.push(new);
                }
            }
        }
        self.text(&piece)
    }

    fn read_responses(&mut self, event: &Value) -> Vec<Value> {
        let response = &event["response"];
        let kind = event["type"].as_str().unwrap_or("");
        match kind {
            "response.output_text.delta" | "response.refusal.delta" => {
                self.text(event["delta"].as_str().unwrap_or(""))
            }
            "response.completed" | "response.incomplete" => {
                let usage = &response["usage"];
                let input = count(&usage["input_tokens"]);
                let details = &usage["input_tokens_details"];
                let cached = count(&details["cached_tokens"]).min(input);
                let cache_write = count(&details["cache_write_tokens"]).min(input - cached);
                self.used = Some(Used {
                    fresh: input - cached - cache_write,
                    cached,
                    cache_write,
                    output: count(&usage["output_tokens"]),
                });
                let items = response["output"].as_array().cloned().unwrap_or_default();
                let mut out = self.start();
                out.extend(self.close());
                let calls = items.iter().filter(|i| i["type"] == "function_call");
                let calls: Vec<Value> = calls.cloned().collect();
                let reason = match response["incomplete_details"]["reason"].as_str() {
                    Some("content_filter") => "refusal",
                    Some(_) => "max_tokens",
                    None if calls.is_empty() => "end_turn",
                    None => "tool_use",
                };
                if reason == "tool_use" {
                    if items.iter().any(|i| i["type"] == "reasoning") {
                        let block = keep(&self.model, &Value::Array(items));
                        out.extend(self.block(block, None));
                    }
                    for c in calls {
                        match self.call(&c["call_id"], &c["name"], &c["arguments"]) {
                            Some(events) => out.extend(events),
                            None => return vec![error("the model sent an unreadable tool call")],
                        }
                    }
                }
                out.extend(self.stop(reason));
                out
            }
            "response.failed" | "error" => {
                if response["error"]["code"] == PLAN_USED || event["code"] == PLAN_USED {
                    return vec![error(PLAN_USED_TEXT)];
                }
                let why = response["error"]["message"]
                    .as_str()
                    .or(event["message"].as_str());
                vec![error(why.unwrap_or("it failed"))]
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(protocol: Protocol, events: &[Value]) -> (Vec<Value>, Option<Used>) {
        let mut reader = Reader::new(protocol, "m");
        let mut out: Vec<Value> = events.iter().flat_map(|e| reader.read(e.clone())).collect();
        if matches!(reader.said, Said::Chat { .. }) {
            out.extend(reader.end());
        }
        (out, reader.used)
    }

    fn chat(delta: Value, finish: Option<&str>) -> Value {
        json!({ "choices": [{ "delta": delta, "finish_reason": finish }] })
    }

    fn reason(events: &[Value]) -> &str {
        let last = events.iter().find(|e| e["type"] == "message_delta");
        last.unwrap()["delta"]["stop_reason"].as_str().unwrap()
    }

    #[test]
    fn calls_that_share_an_index() {
        let call = |id: &str| json!({ "tool_calls": [{ "index": 0, "id": id, "function": { "name": id, "arguments": "" } }] });
        let (out, _) = all(
            Protocol::Chat,
            &[chat(call("a"), None), chat(call("b"), Some("stop"))],
        );
        let names: Vec<&Value> = out
            .iter()
            .filter(|e| e["type"] == "content_block_start")
            .map(|e| &e["content_block"]["name"])
            .collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(reason(&out), "tool_use");
    }

    #[test]
    fn a_reply_that_ends_early() {
        let (out, _) = all(Protocol::Chat, &[chat(json!({ "content": "Hal" }), None)]);
        assert_eq!(out.last().unwrap()["type"], "error");
        let cut = json!({ "tool_calls": [{ "index": 0, "id": "a", "function": { "name": "a", "arguments": "{\"of\":" } }] });
        let (out, _) = all(Protocol::Chat, &[chat(cut, Some("length"))]);
        assert_eq!(out.last().unwrap()["type"], "error");
        let (out, _) = all(
            Protocol::Chat,
            &[chat(json!({ "content": "Hal" }), Some("length"))],
        );
        assert_eq!(reason(&out), "max_tokens");
    }

    #[test]
    fn a_refusal() {
        let (out, _) = all(
            Protocol::Responses,
            &[
                json!({ "type": "response.refusal.delta", "delta": "No." }),
                json!({ "type": "response.incomplete", "response": { "output": [], "incomplete_details": { "reason": "content_filter" } } }),
            ],
        );
        assert_eq!(reason(&out), "refusal");
        let (out, _) = all(Protocol::Chat, &[chat(json!({}), Some("content_filter"))]);
        assert_eq!(reason(&out), "refusal");
    }

    #[test]
    fn cached_tokens_are_part_of_the_input() {
        let usage = json!({ "prompt_tokens": 100, "completion_tokens": 7, "prompt_tokens_details": { "cached_tokens": 60, "cache_write_tokens": 30 } });
        let end = json!({ "choices": [], "usage": usage });
        let (_, used) = all(Protocol::Chat, &[chat(json!({}), Some("stop")), end]);
        let used = used.unwrap();
        assert_eq!(
            (used.fresh, used.cached, used.cache_write, used.output),
            (10, 60, 30, 7)
        );
    }
}
