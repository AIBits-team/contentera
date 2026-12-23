//! Change events on NATS JetStream (ADR-028).
//!
//! Every item write and schema change appends to the activity log inside its
//! own transaction; once events are on, a trigger copies each item and schema
//! revision into `ochna_event_outbox` in that same transaction
//! (`contentera-audit` migration `0003_change_events`). A rolled-back write
//! therefore leaves no event, and a committed one always has one.
//!
//! One node relays the outbox (the leader among the `all` and `worker` nodes
//! with NATS configured, [`crate::leader`]): it reads the oldest rows in id
//! order, publishes them to the stream with the activity id as `Nats-Msg-Id`,
//! waits for every acknowledgement and only then deletes the rows. A relay
//! that dies between the publish and the delete publishes the rows again;
//! JetStream drops the copies that arrive within the stream's duplicate
//! window, and consumers drop the rest by the event `id`. Delivery is at least
//! once.
//!
//! Order: events of one item (and of one collection's schema) are published in
//! the order their writes committed, because a writer holds the item's row
//! lock (the DDL lock for schema changes) when the trigger numbers its event.
//! Events of different items are published in outbox id order, which is close
//! to but not exactly commit order.
//!
//! Every node with NATS also listens to the schema events and compares its
//! schema with the database's at once: one more way, next to `LISTEN/NOTIFY`,
//! the poll and the freshness lease (ADR-016), for a schema change to reach
//! every node (and the one that still works through a PostgreSQL pooler that
//! breaks `LISTEN`).
//!
//! Without `CONTENTERA_NATS_URL` nothing here runs and the trigger writes
//! nothing.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use async_nats::jetstream;
use contentera_core::{Error, Result};
use sqlx::{PgPool, Row};

/// Advisory lock key of the relay ('ochnarly').
pub const RELAY_LOCK_KEY: i64 = 0x6f63_686e_6172_6c79;
/// Default stream name (`CONTENTERA_NATS_STREAM`).
pub const DEFAULT_STREAM: &str = "CONTENTERA_EVENTS";
/// Default subject prefix (`CONTENTERA_NATS_SUBJECT_PREFIX`).
pub const DEFAULT_SUBJECT_PREFIX: &str = "contentera.events";
/// Default time between relay passes (`CONTENTERA_EVENTS_RELAY_INTERVAL_MS`).
pub const DEFAULT_RELAY_INTERVAL: Duration = Duration::from_millis(250);
/// Default age of the oldest event the stream keeps
/// (`CONTENTERA_NATS_STREAM_MAX_AGE_SECS`).
pub const DEFAULT_STREAM_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// Default age after which an event still in the outbox is dropped
/// (`CONTENTERA_EVENTS_OUTBOX_RETENTION_HOURS`).
pub const DEFAULT_OUTBOX_RETENTION: Duration = Duration::from_secs(7 * 24 * 3600);
/// Rows one relay transaction publishes.
const RELAY_BATCH: i64 = 500;
/// The stream's duplicate window: a row published again within it is stored
/// once.
const DUPLICATE_WINDOW: Duration = Duration::from_secs(120);
/// Bound of one acknowledgement.
const ACK_TIMEOUT: Duration = Duration::from_secs(5);

/// Connection and stream settings.
#[derive(Clone, PartialEq, Eq)]
pub struct NatsSettings {
    /// `nats://[user:password@]host:port`, several separated by commas.
    pub url: String,
    pub stream: String,
    pub subject_prefix: String,
    pub stream_max_age: Duration,
    pub relay_interval: Duration,
    pub outbox_retention: Duration,
}

impl std::fmt::Debug for NatsSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redacted: Vec<String> = self
            .url
            .split(',')
            .map(|u| match u.split_once('@') {
                Some((head, tail)) => match head.split_once("://") {
                    Some((scheme, _)) => format!("{scheme}://[REDACTED]@{tail}"),
                    None => "[REDACTED]".into(),
                },
                None => u.to_string(),
            })
            .collect();
        f.debug_struct("NatsSettings")
            .field("url", &redacted.join(","))
            .field("stream", &self.stream)
            .field("subject_prefix", &self.subject_prefix)
            .field("stream_max_age", &self.stream_max_age)
            .field("relay_interval", &self.relay_interval)
            .field("outbox_retention", &self.outbox_retention)
            .finish()
    }
}

impl NatsSettings {
    pub fn new(url: impl Into<String>) -> Self {
        NatsSettings {
            url: url.into(),
            stream: DEFAULT_STREAM.into(),
            subject_prefix: DEFAULT_SUBJECT_PREFIX.into(),
            stream_max_age: DEFAULT_STREAM_MAX_AGE,
            relay_interval: DEFAULT_RELAY_INTERVAL,
            outbox_retention: DEFAULT_OUTBOX_RETENTION,
        }
    }

    /// `CONTENTERA_NATS_URL` (unset or empty: no events) and the other
    /// `CONTENTERA_NATS_*` / `CONTENTERA_EVENTS_*` settings.
    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>) -> Result<Option<Self>> {
        let Some(url) = get("CONTENTERA_NATS_URL").filter(|s| !s.trim().is_empty()) else {
            return Ok(None);
        };
        let url = url.trim().to_string();
        for u in url.split(',') {
            let u = u.trim();
            if !(u.starts_with("nats://") || u.starts_with("tls://")) {
                return Err(Error::Config(format!(
                    "CONTENTERA_NATS_URL: '{u}' must start with nats:// or tls://"
                )));
            }
        }
        let mut s = NatsSettings::new(url);
        let token = |key: &str, v: String| -> Result<String> {
            let v = v.trim().to_string();
            let ok = !v.is_empty()
                && v.split('.').all(|t| {
                    !t.is_empty()
                        && t.chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                });
            if ok {
                Ok(v)
            } else {
                Err(Error::Config(format!(
                    "{key} must be dot-separated tokens of letters, digits, '_' and '-', got '{v}'"
                )))
            }
        };
        if let Some(v) = get("CONTENTERA_NATS_STREAM") {
            s.stream = token("CONTENTERA_NATS_STREAM", v)?;
            if s.stream.contains('.') {
                return Err(Error::Config(
                    "CONTENTERA_NATS_STREAM must not contain '.'".into(),
                ));
            }
        }
        if let Some(v) = get("CONTENTERA_NATS_SUBJECT_PREFIX") {
            s.subject_prefix = token("CONTENTERA_NATS_SUBJECT_PREFIX", v)?;
        }
        let number = |key: &str| -> Result<Option<u64>> {
            match get(key).filter(|v| !v.trim().is_empty()) {
                None => Ok(None),
                Some(raw) => raw
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .map(Some)
                    .ok_or_else(|| {
                        Error::Config(format!("{key} must be a positive number, got '{raw}'"))
                    }),
            }
        };
        if let Some(n) = number("CONTENTERA_NATS_STREAM_MAX_AGE_SECS")? {
            s.stream_max_age = Duration::from_secs(n);
        }
        if let Some(n) = number("CONTENTERA_EVENTS_RELAY_INTERVAL_MS")? {
            s.relay_interval = Duration::from_millis(n.max(10));
        }
        if let Some(n) = number("CONTENTERA_EVENTS_OUTBOX_RETENTION_HOURS")? {
            s.outbox_retention = Duration::from_secs(n.saturating_mul(3600));
        }
        Ok(Some(s))
    }

    /// The stream's subjects: everything under the prefix.
    pub fn stream_subjects(&self) -> String {
        format!("{}.>", self.subject_prefix)
    }
}

/// The NATS side of a node: its connection, the relay's counters.
pub struct Events {
    client: async_nats::Client,
    js: jetstream::Context,
    settings: NatsSettings,
    relayed: AtomicU64,
    schema_hints: AtomicU64,
    stream_ready: tokio::sync::OnceCell<()>,
}

impl Events {
    /// Connect in the background: a node starts while NATS is down (the relay
    /// keeps the events in the outbox until it is back).
    pub async fn connect(settings: &NatsSettings, node_id: &str) -> Result<Arc<Events>> {
        let servers: Vec<async_nats::ServerAddr> = settings
            .url
            .split(',')
            .map(|u| {
                u.trim()
                    .parse()
                    .map_err(|e| Error::Config(format!("CONTENTERA_NATS_URL: {e}")))
            })
            .collect::<Result<_>>()?;
        let client = async_nats::ConnectOptions::new()
            .name(format!("contentera-{node_id}"))
            .retry_on_initial_connect()
            .connection_timeout(Duration::from_secs(2))
            .connect(servers)
            .await
            .map_err(|e| Error::Config(format!("nats: {e}")))?;
        let mut js = jetstream::new(client.clone());
        js.set_timeout(ACK_TIMEOUT);
        Ok(Arc::new(Events {
            client,
            js,
            settings: settings.clone(),
            relayed: AtomicU64::new(0),
            schema_hints: AtomicU64::new(0),
            stream_ready: tokio::sync::OnceCell::new(),
        }))
    }

    pub fn settings(&self) -> &NatsSettings {
        &self.settings
    }

    /// The JetStream context of this connection (the job queue, ADR-031).
    pub(crate) fn jetstream(&self) -> &jetstream::Context {
        &self.js
    }

    pub fn is_connected(&self) -> bool {
        self.client.connection_state() == async_nats::connection::State::Connected
    }

    /// Events this node published since it started.
    pub fn relayed(&self) -> u64 {
        self.relayed.load(Ordering::Relaxed)
    }

    /// Schema events this node received (each one made it compare its schema).
    pub fn schema_hints(&self) -> u64 {
        self.schema_hints.load(Ordering::Relaxed)
    }

    /// Flush what is buffered and close the connection (shutdown).
    pub async fn close(&self) {
        let _ = self.client.drain().await;
    }

    /// Create the stream, or update it to the configured subjects and age.
    async fn ensure_stream(&self) -> std::result::Result<(), String> {
        self.stream_ready
            .get_or_try_init(|| async {
                let config = jetstream::stream::Config {
                    name: self.settings.stream.clone(),
                    subjects: vec![self.settings.stream_subjects()],
                    max_age: self.settings.stream_max_age,
                    duplicate_window: DUPLICATE_WINDOW,
                    storage: jetstream::stream::StorageType::File,
                    ..Default::default()
                };
                match self.js.get_stream(&config.name).await {
                    Ok(_) => self
                        .js
                        .update_stream(config)
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("updating stream: {e}")),
                    Err(_) => self
                        .js
                        .create_stream(config)
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("creating stream: {e}")),
                }
            })
            .await
            .map(|_| ())
    }

    /// Publish the outbox, oldest first, until it is empty (or a batch
    /// fails, which leaves its rows for the next pass). Answers how many
    /// events were published.
    pub async fn relay(&self, pool: &PgPool) -> std::result::Result<u64, String> {
        self.ensure_stream().await?;
        let mut total = 0u64;
        loop {
            let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
            // `FOR UPDATE` without `SKIP LOCKED`: a pass that overlaps with the
            // previous leader's waits instead of overtaking its rows.
            let rows = sqlx::query(
                "SELECT id, subject, payload FROM ochna_event_outbox \
                 ORDER BY id LIMIT $1 FOR UPDATE",
            )
            .bind(RELAY_BATCH)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            if rows.is_empty() {
                return Ok(total);
            }
            let mut ids = Vec::with_capacity(rows.len());
            let mut acks = Vec::with_capacity(rows.len());
            for row in &rows {
                let id: i64 = row.try_get("id").map_err(|e| e.to_string())?;
                let subject: String = row.try_get("subject").map_err(|e| e.to_string())?;
                let payload: serde_json::Value =
                    row.try_get("payload").map_err(|e| e.to_string())?;
                let msg_id = payload["id"].to_string();
                let body = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
                let ack = self
                    .js
                    .send_publish(
                        format!("{}.{subject}", self.settings.subject_prefix),
                        jetstream::message::PublishMessage::build()
                            .payload(body.into())
                            .message_id(msg_id),
                    )
                    .await
                    .map_err(|e| format!("publishing event {id}: {e}"))?;
                ids.push(id);
                acks.push(ack);
            }
            for ack in acks {
                ack.await
                    .map_err(|e| format!("event not acknowledged: {e}"))?;
            }
            sqlx::query("DELETE FROM ochna_event_outbox WHERE id = ANY($1)")
                .bind(&ids)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            tx.commit().await.map_err(|e| e.to_string())?;
            let n = ids.len() as u64;
            self.relayed.fetch_add(n, Ordering::Relaxed);
            total += n;
            if (ids.len() as i64) < RELAY_BATCH {
                return Ok(total);
            }
        }
    }

    /// Listen to the schema events and compare this node's schema with the
    /// database's on each one.
    pub fn spawn_schema_listener(
        self: &Arc<Self>,
        schema: contentera_connect::SchemaService,
    ) -> tokio::task::JoinHandle<()> {
        let events = self.clone();
        tokio::spawn(async move {
            use futures_util::StreamExt;
            let subject = format!("{}.schema.>", events.settings.subject_prefix);
            loop {
                match events.client.subscribe(subject.clone()).await {
                    Ok(mut sub) => {
                        while sub.next().await.is_some() {
                            events.schema_hints.fetch_add(1, Ordering::Relaxed);
                            if let Err(e) = schema.refresh_if_stale().await {
                                tracing::debug!(error = %e, "schema check after a schema event failed");
                            }
                        }
                    }
                    Err(e) => tracing::debug!(error = %e, "subscribing to schema events failed"),
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        })
    }
}

/// Turn the outbox trigger on (a node with NATS does it at start). It stays
/// on until an operator turns it off (`UPDATE ochna_event_settings SET
/// enabled = false`); rows nobody relays are dropped after the retention.
pub async fn enable(pool: &PgPool) -> Result<()> {
    sqlx::query("UPDATE ochna_event_settings SET enabled = true WHERE NOT enabled")
        .execute(pool)
        .await?;
    Ok(())
}

/// Drop outbox rows older than `retention` (events that could not be relayed
/// for that long, or that nobody relays because NATS was turned off).
pub async fn purge_outbox(pool: &PgPool, retention: Duration) -> Result<u64> {
    let secs = i64::try_from(retention.as_secs()).unwrap_or(i64::MAX);
    Ok(sqlx::query(
        "DELETE FROM ochna_event_outbox WHERE created_at < now() - make_interval(secs => $1)",
    )
    .bind(secs as f64)
    .execute(pool)
    .await?
    .rows_affected())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn settings() {
        assert!(NatsSettings::from_lookup(&lookup(&[])).unwrap().is_none());
        let s = NatsSettings::from_lookup(&lookup(&[
            (
                "CONTENTERA_NATS_URL",
                "nats://u:secret@a:4222, nats://b:4222",
            ),
            ("CONTENTERA_NATS_STREAM", "SITE_A"),
            ("CONTENTERA_NATS_SUBJECT_PREFIX", "site-a.events"),
            ("CONTENTERA_NATS_STREAM_MAX_AGE_SECS", "60"),
            ("CONTENTERA_EVENTS_RELAY_INTERVAL_MS", "50"),
            ("CONTENTERA_EVENTS_OUTBOX_RETENTION_HOURS", "2"),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(s.stream, "SITE_A");
        assert_eq!(s.stream_subjects(), "site-a.events.>");
        assert_eq!(s.stream_max_age, Duration::from_secs(60));
        assert_eq!(s.relay_interval, Duration::from_millis(50));
        assert_eq!(s.outbox_retention, Duration::from_secs(7200));
        let dbg = format!("{s:?}");
        assert!(!dbg.contains("secret"), "{dbg}");
        for (k, v) in [
            ("CONTENTERA_NATS_URL", "http://a"),
            ("CONTENTERA_NATS_STREAM", "a.b"),
            ("CONTENTERA_NATS_SUBJECT_PREFIX", "a.>"),
            ("CONTENTERA_NATS_SUBJECT_PREFIX", "a..b"),
            ("CONTENTERA_EVENTS_RELAY_INTERVAL_MS", "0"),
        ] {
            let mut pairs = vec![("CONTENTERA_NATS_URL", "nats://a:4222")];
            pairs.retain(|(key, _)| *key != k);
            pairs.push((k, v));
            assert!(
                NatsSettings::from_lookup(&lookup(&pairs)).is_err(),
                "{k}={v}"
            );
        }
    }
}
