//! Searchable service logs: a `tracing` layer copies `info`, `warn` and
//! `error` events into a bounded buffer, and the node writes the buffer to
//! PostgreSQL every few seconds.
//!
//! Logging never waits for the database. When it is down or slow the buffer
//! keeps the newest lines and counts the ones it dropped. Fields whose name
//! says they hold a secret or a person's address are not stored.

use std::{
    collections::VecDeque,
    fmt::Write,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use chrono::{DateTime, Utc};
use serde_json::{Map, Value};
use sqlx::PgPool;
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id},
};
use tracing_subscriber::{Layer, layer::Context, registry::LookupSpan};

/// Lines kept while they wait to be written.
const CAPACITY: usize = 5000;
/// Most lines one INSERT stores.
const BATCH: usize = 500;
/// Longest message or field value stored.
const MAX_TEXT: usize = 2000;
const MAX_FIELDS: usize = 24;

/// The module whose own events are not stored: a failing log writer must not
/// feed itself.
const OWN_TARGET: &str = module_path!();

#[derive(Debug, Clone)]
struct Line {
    at: DateTime<Utc>,
    level: &'static str,
    target: String,
    message: String,
    trace_id: Option<String>,
    fields: Value,
}

#[derive(Debug, Default)]
struct Inner {
    lines: VecDeque<Line>,
    dropped: u64,
}

/// Where the layer leaves log lines for the node to store. Clones share it.
#[derive(Debug, Clone, Default)]
pub struct LogBuffer(Arc<Mutex<Inner>>);

impl LogBuffer {
    /// The layer that fills this buffer.
    pub fn layer(&self) -> LogLayer {
        LogLayer(self.clone())
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn push(&self, line: Line) {
        let mut b = self.lock();
        if b.lines.len() >= CAPACITY {
            b.lines.pop_front();
            b.dropped += 1;
        }
        b.lines.push_back(line);
    }

    fn take(&self) -> (Vec<Line>, u64) {
        let mut b = self.lock();
        let n = b.lines.len().min(BATCH);
        let lines = b.lines.drain(..n).collect();
        (lines, std::mem::take(&mut b.dropped))
    }

    /// Give back lines that could not be written.
    fn put_back(&self, lines: Vec<Line>, dropped: u64) {
        let mut b = self.lock();
        b.dropped += dropped;
        for l in lines.into_iter().rev() {
            if b.lines.len() < CAPACITY {
                b.lines.push_front(l);
            } else {
                b.dropped += 1;
            }
        }
    }

    /// Store what is waiting, for this node.
    pub(super) async fn flush(
        &self,
        pool: &PgPool,
        node_id: &str,
        role: &str,
    ) -> Result<(), sqlx::Error> {
        loop {
            let (mut lines, dropped) = self.take();
            if dropped > 0 {
                lines.push(Line {
                    at: Utc::now(),
                    level: "warn",
                    target: OWN_TARGET.into(),
                    message: "log lines were dropped: they came faster than they could be stored"
                        .into(),
                    trace_id: None,
                    fields: serde_json::json!({ "dropped": dropped }),
                });
            }
            if lines.is_empty() {
                return Ok(());
            }
            let full = lines.len() >= BATCH;
            if let Err(e) = insert(pool, node_id, role, &lines).await {
                if dropped > 0 {
                    lines.pop();
                }
                self.put_back(lines, dropped);
                return Err(e);
            }
            if !full {
                return Ok(());
            }
        }
    }
}

async fn insert(
    pool: &PgPool,
    node_id: &str,
    role: &str,
    lines: &[Line],
) -> Result<(), sqlx::Error> {
    let at: Vec<_> = lines.iter().map(|l| l.at).collect();
    let level: Vec<_> = lines.iter().map(|l| l.level.to_string()).collect();
    let target: Vec<_> = lines.iter().map(|l| l.target.clone()).collect();
    let message: Vec<_> = lines.iter().map(|l| l.message.clone()).collect();
    let trace: Vec<_> = lines.iter().map(|l| l.trace_id.clone()).collect();
    let fields: Vec<_> = lines.iter().map(|l| l.fields.clone()).collect();
    sqlx::query(
        "INSERT INTO ochna_monitor_logs (at, node_id, role, level, target, message, trace_id, fields) \
         SELECT t.at, $1, $2, t.level, t.target, t.message, t.trace_id, t.fields \
         FROM unnest($3::timestamptz[], $4::text[], $5::text[], $6::text[], $7::text[], $8::jsonb[]) \
              AS t(at, level, target, message, trace_id, fields)",
    )
    .bind(node_id)
    .bind(role)
    .bind(at)
    .bind(level)
    .bind(target)
    .bind(message)
    .bind(trace)
    .bind(fields)
    .execute(pool)
    .await?;
    Ok(())
}

/// See [`LogBuffer::layer`].
#[derive(Debug)]
pub struct LogLayer(LogBuffer);

/// The `trace_id` of a span, kept in its extensions.
struct TraceId(String);

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for LogLayer {
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, cx: Context<'_, S>) {
        if attrs.metadata().fields().field("trace_id").is_none() {
            return;
        }
        let mut v = Fields::default();
        attrs.record(&mut v);
        if let (Some(span), Some(Value::String(t))) = (cx.span(id), v.map.remove("trace_id")) {
            span.extensions_mut().insert(TraceId(t));
        }
    }

    fn on_event(&self, event: &Event<'_>, cx: Context<'_, S>) {
        let meta = event.metadata();
        let level = match *meta.level() {
            Level::ERROR => "error",
            Level::WARN => "warn",
            Level::INFO => "info",
            _ => return,
        };
        if meta.target() == OWN_TARGET {
            return;
        }
        let mut v = Fields::default();
        event.record(&mut v);
        let trace_id = cx.event_scope(event).and_then(|scope| {
            scope
                .into_iter()
                .find_map(|s| s.extensions().get::<TraceId>().map(|t| t.0.clone()))
        });
        self.0.push(Line {
            at: Utc::now(),
            level,
            target: meta.target().to_string(),
            message: v.message,
            trace_id,
            fields: Value::Object(v.map),
        });
    }
}

#[derive(Default)]
struct Fields {
    message: String,
    map: Map<String, Value>,
}

/// Whether a field may hold a credential or identify a person.
fn is_private(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "ip" | "peer" | "client")
        || [
            "password",
            "secret",
            "token",
            "authorization",
            "cookie",
            "credential",
            "api_key",
            "email",
        ]
        .iter()
        .any(|w| name.contains(w))
}

/// Shorten `s` and take the credentials out of URLs in it
/// (`postgres://user:password@host` becomes `postgres://[removed]@host`).
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(MAX_TEXT));
    let mut rest = s;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '"' | '\'' | '?'))
            .unwrap_or(tail.len());
        rest = match tail[..end].rfind('@') {
            Some(at) => {
                out.push_str("[removed]");
                &tail[at..]
            }
            None => tail,
        };
    }
    out.push_str(rest);
    // PostgreSQL text cannot hold a NUL.
    out.retain(|c| c != '\0');
    if out.len() > MAX_TEXT {
        let cut = (0..=MAX_TEXT).rev().find(|i| out.is_char_boundary(*i));
        out.truncate(cut.unwrap_or(0));
        out.push('…');
    }
    out
}

impl Fields {
    fn put(&mut self, f: &Field, v: Value) {
        if f.name() == "message" {
            self.message = match v {
                Value::String(s) => s,
                other => other.to_string(),
            };
        } else if self.map.len() < MAX_FIELDS {
            let v = if is_private(f.name()) {
                Value::String("[removed]".into())
            } else {
                v
            };
            self.map.insert(f.name().to_string(), v);
        }
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, f: &Field, v: &dyn std::fmt::Debug) {
        let mut s = String::new();
        let _ = write!(s, "{v:?}");
        let text = clean(&s);
        // `%phases` of a request is a JSON object: keep it one.
        let v = match (f.name(), serde_json::from_str::<Value>(&text)) {
            ("phases", Ok(v)) => v,
            _ => Value::String(text),
        };
        self.put(f, v);
    }
    fn record_str(&mut self, f: &Field, v: &str) {
        self.put(f, Value::String(clean(v)));
    }
    fn record_i64(&mut self, f: &Field, v: i64) {
        self.put(f, v.into());
    }
    fn record_u64(&mut self, f: &Field, v: u64) {
        self.put(f, v.into());
    }
    fn record_f64(&mut self, f: &Field, v: f64) {
        self.put(f, v.into());
    }
    fn record_bool(&mut self, f: &Field, v: bool) {
        self.put(f, v.into());
    }
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::prelude::*;

    use super::*;

    #[test]
    fn events_keep_their_trace_and_lose_their_secrets() {
        let buffer = LogBuffer::default();
        let sub = tracing_subscriber::registry().with(buffer.layer());
        tracing::subscriber::with_default(sub, || {
            let span = tracing::info_span!("request", trace_id = %"abc");
            let _in = span.enter();
            let inner = tracing::info_span!("inner");
            let _in = inner.enter();
            tracing::warn!(
                user_email = "a@b.c",
                api_token = "x",
                count = 3,
                "slow {}",
                1
            );
            tracing::debug!("not stored");
        });
        let (lines, dropped) = buffer.take();
        assert_eq!((lines.len(), dropped), (1, 0));
        let l = &lines[0];
        assert_eq!((l.level, l.message.as_str()), ("warn", "slow 1"));
        assert_eq!(l.trace_id.as_deref(), Some("abc"));
        assert_eq!(
            l.fields,
            serde_json::json!({"user_email": "[removed]", "api_token": "[removed]", "count": 3})
        );
    }

    #[test]
    fn urls_lose_their_credentials_and_long_text_is_cut() {
        assert_eq!(
            clean("cannot reach postgres://me:p@ss@db:5432/x and https://a.example/?q=a@b"),
            "cannot reach postgres://[removed]@db:5432/x and https://a.example/?q=a@b"
        );
        assert_eq!(clean("a\0b"), "ab");
        let long = clean(&"é".repeat(MAX_TEXT));
        assert!(long.len() <= MAX_TEXT + '…'.len_utf8());
    }

    #[test]
    fn a_full_buffer_drops_the_oldest_and_counts_them() {
        let b = LogBuffer::default();
        let line = |n: usize| Line {
            at: Utc::now(),
            level: "info",
            target: String::new(),
            message: n.to_string(),
            trace_id: None,
            fields: Value::Null,
        };
        for n in 0..CAPACITY + 3 {
            b.push(line(n));
        }
        let (lines, dropped) = b.take();
        assert_eq!((lines.len(), dropped), (BATCH, 3));
        assert_eq!(lines[0].message, "3");
        b.put_back(lines, dropped);
        let (lines, dropped) = b.take();
        assert_eq!((lines[0].message.as_str(), dropped), ("3", 3));
    }
}
