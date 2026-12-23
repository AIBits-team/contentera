//! Rows and inputs of the engine. Output types never carry credentials: the
//! `credentials` column is not selected by any of the queries that fill them.

use chrono::{DateTime, Utc};
use contentera_audit::Actor;
pub use contentera_connect::omni::{
    AttemptRecord, ChannelRecord, DeliveryFilter, DeliveryRecord, PostFilter, PostRecord,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::channel::Media;

/// Who is asking, resolved by the caller of the engine (the server turns an
/// `Accountability` and the permission policy into this, see [`crate::authz`]).
#[derive(Debug, Clone)]
pub struct Caller {
    pub actor: Actor,
    pub ip: Option<String>,
    /// May approve and reject posts and retry deliveries (the `publish`
    /// ability: [`crate::authz`]). Re-checked by the engine.
    pub can_approve: bool,
}

impl Caller {
    /// The engine itself (worker, recovery).
    pub fn system() -> Caller {
        Caller {
            actor: Actor::system(),
            ip: None,
            can_approve: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewChannel {
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub config: Value,
    /// Secret; encrypted at rest, never returned.
    pub credentials: Value,
    #[serde(default)]
    pub rate_per_minute: Option<i32>,
    #[serde(default)]
    pub burst: Option<i32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelPatch {
    pub name: Option<String>,
    /// `active` or `disabled`.
    pub status: Option<String>,
    pub config: Option<Value>,
    pub credentials: Option<Value>,
    pub rate_per_minute: Option<i32>,
    pub burst: Option<i32>,
    /// Cap of metric reads per month; `Some(None)` (JSON `null`) returns to the platform default.
    #[serde(default, deserialize_with = "some_nullable")]
    pub metrics_monthly_reads: Option<Option<i32>>,
}

fn some_nullable<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<i32>>, D::Error> {
    Ok(Some(Option::deserialize(d)?))
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPost {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub media: Vec<Media>,
    pub channel_ids: Vec<Uuid>,
    /// Not before this time; `None` = as soon as approved.
    #[serde(default)]
    pub publish_at: Option<DateTime<Utc>>,
    /// The CMS item this post announces (both or neither).
    #[serde(default)]
    pub source_collection: Option<String>,
    #[serde(default)]
    pub source_item: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostPatch {
    #[serde(default, deserialize_with = "nullable")]
    pub title: Option<Option<String>>,
    pub body: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub link: Option<Option<String>>,
    pub media: Option<Vec<Media>>,
    pub channel_ids: Option<Vec<Uuid>>,
    #[serde(default, deserialize_with = "nullable")]
    pub publish_at: Option<Option<DateTime<Utc>>>,
}

/// `Option<Option<T>>` for PATCH bodies: absent = leave alone, `null` = clear.
fn nullable<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(d)?))
}

#[derive(Debug, Clone, Serialize)]
pub struct DeliveryDetail {
    #[serde(flatten)]
    pub delivery: DeliveryRecord,
    pub attempts: Vec<AttemptRecord>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PostDetail {
    #[serde(flatten)]
    pub post: PostRecord,
    pub deliveries: Vec<DeliveryRecord>,
}

/// Page of a list.
#[derive(Debug, Clone, Copy)]
pub struct Paging {
    pub limit: i64,
    pub offset: i64,
}

impl Default for Paging {
    fn default() -> Self {
        Paging {
            limit: 50,
            offset: 0,
        }
    }
}

/// A delivery a worker took.
#[derive(Debug, Clone)]
pub struct Claimed {
    pub delivery_id: Uuid,
    pub post_id: Uuid,
    pub channel_id: Uuid,
    pub attempt: i32,
    pub node: String,
    pub idempotency_key: String,
    /// An earlier attempt may have reached the platform.
    pub ambiguous: bool,
    pub first_ambiguous_at: Option<DateTime<Utc>>,
    pub started_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub deliveries: std::collections::BTreeMap<String, i64>,
    pub channels_needing_attention: i64,
    pub vault_key_id: String,
}
