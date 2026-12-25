//! Passes the answer of a provider on to the browser and counts what it used.

use std::{collections::VecDeque, sync::Arc};

use axum::body::Bytes;
use chrono::{Datelike, NaiveDate, Utc};
use contentera_connect::{Database, ai::AiUse};
use futures_util::Stream;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    Price, Protocol, Used, dollars,
    reply::{Reader, error},
};

/// Records what a reply used, also when the person stops it half way.
pub struct Meter {
    pub db: Database,
    /// `None`: nobody pays for it (the model set up on this machine).
    pub connection: Option<Uuid>,
    /// The id in the list of models, and the provider's name for it.
    pub id: String,
    pub model: String,
    pub price: Option<Price>,
    /// Size of the request, for providers that do not report the input.
    pub asked: usize,
}

/// Characters per token, roughly.
const PER_TOKEN: usize = 4;

pub fn this_month() -> NaiveDate {
    let today = Utc::now().date_naive();
    today.with_day(1).unwrap_or(today)
}

impl Meter {
    /// What the reply used. What the provider did not say yet is estimated.
    fn used(&self, reader: &Reader) -> Used {
        let mut used = reader.used.unwrap_or(Used {
            fresh: (self.asked / PER_TOKEN) as i64,
            ..Used::default()
        });
        used.output = used
            .output
            .max(if reader.used.is_none_or(|u| u.output <= 1) {
                (reader.seen / PER_TOKEN) as i64
            } else {
                0
            });
        used
    }

    fn cost(&self, used: &Used) -> Option<i64> {
        self.price.as_ref().map(|p| p.cost(used))
    }

    async fn record(&self, used: Used) {
        let Some(connection) = self.connection else {
            return;
        };
        let cost = self.cost(&used).unwrap_or(0);
        let used = AiUse {
            input_tokens: used.input(),
            cached_tokens: used.cached,
            output_tokens: used.output,
            cost,
        };
        let added = self
            .db
            .add_ai_use(connection, this_month(), &self.model, used)
            .await;
        if let Err(e) = added {
            tracing::error!(error = %e, %connection, "the cost of an AI reply was not recorded");
        }
    }
}

struct Relay {
    response: reqwest::Response,
    buffer: Vec<u8>,
    reader: Reader,
    out: VecDeque<Value>,
    done: bool,
    /// Taken when the use is recorded.
    meter: Option<Arc<Meter>>,
}

impl Drop for Relay {
    fn drop(&mut self) {
        if let Some(meter) = self.meter.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let used = meter.used(&self.reader);
            runtime.spawn(async move { meter.record(used).await });
        }
    }
}

/// The data of the events that are complete. The rest stays in the buffer.
fn frames(buffer: &mut Vec<u8>) -> Vec<String> {
    let mut found = Vec::new();
    let mut start = 0;
    let mut data = String::new();
    let mut kept = 0;
    while let Some(end) = buffer[start..].iter().position(|b| *b == b'\n') {
        let line = String::from_utf8_lossy(&buffer[start..start + end]);
        let line = line.trim_end_matches('\r');
        start += end + 1;
        if let Some(more) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(more.strip_prefix(' ').unwrap_or(more));
        } else if line.is_empty() {
            if !data.is_empty() {
                found.push(std::mem::take(&mut data));
            }
            kept = start;
        }
    }
    buffer.drain(..kept);
    found
}

impl Relay {
    const LARGEST_EVENT: usize = 8 * 1024 * 1024;

    async fn next(&mut self) -> Option<Bytes> {
        loop {
            if let Some(event) = self.out.pop_front() {
                let kind = event["type"].as_str().unwrap_or("message");
                return Some(format!("event: {kind}\ndata: {event}\n\n").into());
            }
            if self.done {
                return None;
            }
            let events = match self.response.chunk().await {
                Ok(Some(part)) => {
                    self.buffer.extend_from_slice(&part);
                    self.read()
                }
                Ok(None) => {
                    // The last event can come without its empty line.
                    self.buffer.extend_from_slice(b"\n\n");
                    let mut events = self.read();
                    if !events.iter().any(ends) {
                        events.extend(self.reader.end());
                    }
                    events
                }
                Err(e) => {
                    tracing::warn!(error = %e.without_url(), "an AI reply was cut off");
                    vec![error("the reply was cut off")]
                }
            };
            for event in events {
                if ends(&event) {
                    self.done = true;
                    self.finish(event).await;
                    break;
                }
                self.out.push_back(event);
            }
        }
    }

    fn read(&mut self) -> Vec<Value> {
        let mut events = Vec::new();
        for data in frames(&mut self.buffer) {
            if data == "[DONE]" {
                events.extend(self.reader.end());
            } else {
                match serde_json::from_str(&data) {
                    Ok(event) => events.extend(self.reader.read(event)),
                    Err(_) => events.push(error("the provider sent something unreadable")),
                }
            }
            if events.iter().any(ends) {
                break;
            }
        }
        if self.buffer.len() > Self::LARGEST_EVENT {
            events.push(error("the provider sent too much at once"));
        }
        events
    }

    /// Record the use before the browser learns that the reply is complete,
    /// so that its next question meets the limit.
    async fn finish(&mut self, last: Value) {
        if let Some(meter) = self.meter.take() {
            let used = meter.used(&self.reader);
            meter.record(used).await;
            self.out.push_back(json!({
                "type": "contentera_usage", "model": meter.id,
                "input_tokens": used.input(), "cached_input_tokens": used.cached,
                "output_tokens": used.output, "cost": meter.cost(&used).map(dollars),
            }));
        }
        self.out.push_back(last);
    }
}

fn ends(event: &Value) -> bool {
    event["type"] == "message_stop" || event["type"] == "error"
}

/// The reply as an event stream in the Messages format, with a
/// `contentera_usage` event before the last one.
pub fn relay(
    response: reqwest::Response,
    protocol: Protocol,
    meter: Meter,
) -> impl Stream<Item = Result<Bytes, std::convert::Infallible>> {
    let relay = Relay {
        response,
        buffer: Vec::new(),
        reader: Reader::new(protocol, &meter.model),
        out: VecDeque::new(),
        done: false,
        meter: Some(Arc::new(meter)),
    };
    futures_util::stream::unfold(relay, |mut relay| async move {
        let part = relay.next().await?;
        Some((Ok(part), relay))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_can_arrive_in_pieces() {
        let mut buffer = b"event: a\r\ndata: {\"x\":".to_vec();
        assert!(frames(&mut buffer).is_empty());
        buffer.extend_from_slice(b"1}\r\n\r\n: hello\n\ndata: two\n\ndata: thr");
        assert_eq!(frames(&mut buffer), ["{\"x\":1}", "two"]);
        assert_eq!(buffer, b"data: thr");
    }
}
