//! The engine: channels, posts, approvals and deliveries. The delivery
//! worker is in [`crate::worker`].

use std::sync::Arc;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use contentera_audit::ActivityRecord;
use contentera_connect::{
    ActivityLog, PostgresConnector, Session,
    omni::{
        ChannelSecretRow, ChannelWrite, NewChannelRow, NewDeliveryRow, NewPostRow, PostChange,
        Requeue, TrackedLink,
    },
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    adapters::Adapters,
    channel::{ChannelError, Kind, Media},
    config::OmniConfig,
    error::{OmniError, Result},
    http::truncate,
    model::*,
    secret_ref::canonical_destination,
    vault::Vault,
};

pub const MAX_BODY_CHARS: usize = 20_000;
pub const MAX_CHANNELS_PER_POST: usize = 20;
/// Furthest in the future a post may be scheduled.
pub const MAX_SCHEDULE_AHEAD: ChronoDuration = ChronoDuration::days(366);

/// Audit actions.
pub mod actions {
    pub const CHANNEL_CREATE: &str = "omni.channel_create";
    pub const CHANNEL_UPDATE: &str = "omni.channel_update";
    pub const CHANNEL_DELETE: &str = "omni.channel_delete";
    pub const POST_CREATE: &str = "omni.post_create";
    pub const POST_UPDATE: &str = "omni.post_update";
    pub const POST_APPROVE: &str = "omni.post_approve";
    pub const POST_REJECT: &str = "omni.post_reject";
    pub const POST_CANCEL: &str = "omni.post_cancel";
    pub const POST_RESCHEDULE: &str = "omni.post_reschedule";
    pub const DELIVERY_SENT: &str = "omni.delivery_sent";
    pub const DELIVERY_FAILED: &str = "omni.delivery_failed";
    pub const DELIVERY_RETRY: &str = "omni.delivery_retry";
    pub const DELIVERY_CANCEL: &str = "omni.delivery_cancel";
    pub const DELIVERY_UNPUBLISH: &str = "omni.delivery_unpublish";
    pub const METRICS_REFRESH: &str = "omni.metrics_refresh";
    pub const METRICS_UNAVAILABLE: &str = "omni.metrics_unavailable";
    pub const ANALYTICS_EXPORT: &str = "omni.analytics_export";
}

pub(crate) const CHANNELS_COLLECTION: &str = "ochna_omni_channels";
pub(crate) const POSTS_COLLECTION: &str = "ochna_omni_posts";
pub(crate) const DELIVERIES_COLLECTION: &str = "ochna_omni_deliveries";

/// The engine. Cheap to clone; every node (or a separate service later) owns
/// one. Holds no HTTP-server types.
#[derive(Clone)]
pub struct Omni {
    pub(crate) db: PostgresConnector,
    pub(crate) vault: Arc<Vault>,
    pub(crate) cfg: Arc<OmniConfig>,
    pub(crate) adapters: Adapters,
    pub(crate) audit: ActivityLog,
}

fn page(p: Paging) -> (i64, i64) {
    (p.limit.clamp(0, 500), p.offset.max(0))
}

/// Something was looked up that has to be there.
fn found<T>(what: &'static str, row: Option<T>) -> Result<T> {
    row.ok_or(OmniError::NotFound(what))
}

fn actor_json(caller: &Caller) -> Value {
    serde_json::to_value(caller.actor).unwrap_or(Value::Null)
}

/// Turn a failed synchronous platform call into an API error.
fn platform_error(e: ChannelError) -> OmniError {
    if e.credentials_invalid || matches!(e.status, Some(400..=499) if e.status != Some(429)) {
        OmniError::Credentials(format!(
            "the platform refused the credentials or the target: {}",
            e.message
        ))
    } else {
        OmniError::Platform(format!("the platform could not be reached: {}", e.message))
    }
}

impl Omni {
    /// Migrate and build the engine on `pool`.
    pub async fn start(pool: PgPool, vault: Vault, cfg: OmniConfig) -> Result<Omni> {
        contentera_connect::omni::migrate(&pool)
            .await
            .map_err(|e| OmniError::Internal(e.to_string()))?;
        let adapters = Adapters::new(&cfg)?;
        let omni = Omni {
            audit: ActivityLog::new(pool.clone()),
            db: PostgresConnector::new(pool),
            vault: Arc::new(vault),
            cfg: Arc::new(cfg),
            adapters,
        };
        omni.reencrypt_credentials().await?;
        Ok(omni)
    }

    /// Discovery uses the same catalog and limits as channel creation.
    pub fn integrations(&self) -> Vec<Value> {
        Kind::ALL
            .into_iter()
            .filter(|kind| *kind != Kind::CustomHttp || !self.cfg.custom_endpoints.is_empty())
            .map(|kind| {
                let caps = Adapters::capabilities(kind, &Value::Null);
                let metrics = Adapters::metrics_support(kind);
                json!({
                    "post_metrics": metrics.post,
                    "account_metrics": metrics.account,
                    "kind": kind,
                    "max_text": caps.max_text,
                    "max_caption": caps.max_caption,
                    "max_media": caps.max_media,
                    "can_delete": caps.can_delete,
                    "can_lookup": caps.can_lookup,
                    "idempotency_window_secs": caps.idempotency_window.map(|w| w.as_secs())
                })
            })
            .collect()
    }

    /// Whether credentials may name secrets of the Secret Manager.
    pub fn stored_secrets(&self) -> bool {
        self.vault.managed()
    }

    pub fn config(&self) -> &OmniConfig {
        &self.cfg
    }

    /// The activity log service (read side).
    pub fn audit(&self) -> &ActivityLog {
        &self.audit
    }

    pub fn db(&self) -> &PostgresConnector {
        &self.db
    }

    /// Re-seal credentials that were sealed with a previous key (after a key
    /// rotation). Rows that cannot be opened are left alone and logged.
    async fn reencrypt_credentials(&self) -> Result<()> {
        for (id, env) in self.db.sealed_credentials().await? {
            if env.starts_with("sm1.") {
                self.vault.load(id, &env).await?;
                continue;
            }
            if self.vault.managed() {
                let value = self.vault.open(id, &env)?;
                let reference = self.vault.save(id, &value).await?;
                if !self.db.reseal_credentials(id, &env, &reference).await? {
                    return Err(OmniError::Vault(
                        "channel changed during migration, retry startup".into(),
                    ));
                }
                continue;
            }
            if self.vault.is_current(&env) {
                continue;
            }
            match self
                .vault
                .open(id, &env)
                .and_then(|v| self.vault.seal(id, &v))
            {
                Ok(new) => {
                    self.db.reseal_credentials(id, &env, &new).await?;
                    tracing::info!(channel = %id, "re-encrypted channel credentials with the current key");
                }
                Err(_) => {
                    tracing::error!(channel = %id, "channel credentials cannot be decrypted with the configured keys");
                }
            }
        }
        Ok(())
    }

    /// Add what `caller` did to the activity log, in the same transaction.
    pub(crate) async fn log(
        &self,
        session: &mut Session,
        caller: &Caller,
        action: &str,
        collection: &str,
        key: Uuid,
        summary: Value,
    ) -> Result<()> {
        let activity = ActivityRecord::new(caller.actor, action)
            .item(collection, key.to_string())
            .ip(caller.ip.clone())
            .summary(summary);
        session
            .record(None, activity)
            .await
            .map_err(|e| OmniError::Internal(e.to_string()))
    }

    /// Like [`log`](Self::log), for the code that still has its own
    /// transaction.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn log_on(
        &self,
        conn: &mut sqlx::PgConnection,
        actor: contentera_audit::Actor,
        ip: Option<String>,
        action: &str,
        collection: &str,
        key: Uuid,
        summary: Value,
    ) -> Result<()> {
        contentera_connect::log::record(
            conn,
            ActivityRecord::new(actor, action)
                .item(collection, key.to_string())
                .ip(ip)
                .summary(summary),
            None,
        )
        .await?;
        Ok(())
    }

    // ------------------------------------------------------------ channels

    pub async fn list_channels(&self, paging: Paging) -> Result<Vec<ChannelRecord>> {
        let (limit, offset) = page(paging);
        Ok(self.db.channels(limit, offset).await?)
    }

    pub async fn get_channel(&self, id: Uuid) -> Result<ChannelRecord> {
        found("channel", self.db.channel(id).await?)
    }

    fn check_rate(
        &self,
        kind: Kind,
        config: &Value,
        rate: Option<i32>,
        burst: Option<i32>,
    ) -> Result<(i32, i32)> {
        let caps = Adapters::capabilities(kind, config);
        let default_rate = self
            .cfg
            .default_rate_per_minute
            .unwrap_or(caps.default_rate_per_minute) as i32;
        let rate = rate.unwrap_or(default_rate);
        let burst = burst.unwrap_or_else(|| (caps.default_burst as i32).min(rate.max(1)));
        if !(1..=6000).contains(&rate) {
            return Err(OmniError::invalid(
                "rate_per_minute must be between 1 and 6000",
            ));
        }
        if !(1..=1000).contains(&burst) {
            return Err(OmniError::invalid("burst must be between 1 and 1000"));
        }
        Ok((rate, burst))
    }

    /// The credentials to call the platform with: references to stored secrets
    /// replaced by their values. Never store or return the result.
    pub(crate) async fn usable(
        &self,
        kind: Kind,
        config: &Value,
        credentials: &Value,
    ) -> Result<Value> {
        crate::secret_ref::resolve(&self.vault, &self.adapters, kind, config, credentials).await
    }

    /// Validate with the platform; returns the account label and the extra
    /// config the platform told us.
    async fn check_with_platform(
        &self,
        kind: Kind,
        config: &Value,
        credentials: &Value,
    ) -> Result<(String, serde_json::Map<String, Value>)> {
        let adapter = self.adapters.build(kind, config, credentials)?;
        let info = adapter
            .validate_credentials()
            .await
            .map_err(platform_error)?;
        Ok((info.display_name, info.config))
    }

    /// Check a draft against the same policy as creation without persisting it.
    pub async fn test_custom_http(&self, draft: NewChannel) -> Result<()> {
        if draft.kind != Kind::CustomHttp.as_str() {
            return Err(OmniError::invalid("expected custom_http"));
        }
        let creds = self
            .usable(Kind::CustomHttp, &draft.config, &draft.credentials)
            .await?;
        self.check_with_platform(Kind::CustomHttp, &draft.config, &creds)
            .await?;
        Ok(())
    }

    /// Connect a channel: validate the shape, check the credentials against
    /// the platform, encrypt and store them.
    pub async fn create_channel(&self, caller: &Caller, new: NewChannel) -> Result<ChannelRecord> {
        let kind = Kind::parse(&new.kind)
            .ok_or_else(|| OmniError::invalid("unknown publishing channel kind"))?;
        let name = new.name.trim().to_string();
        if name.is_empty() || name.chars().count() > 200 {
            return Err(OmniError::invalid("name must be 1-200 characters"));
        }
        let config_in = if new.config.is_null() {
            json!({})
        } else {
            new.config.clone()
        };
        let creds = self.usable(kind, &config_in, &new.credentials).await?;
        let mut config = self.adapters.normalize(kind, &config_in, &creds)?;
        let (label, learned) = self.check_with_platform(kind, &config, &creds).await?;
        for (k, v) in learned {
            if config.get(&k).is_none() {
                config[k] = v;
            }
        }
        let (rate, burst) = self.check_rate(kind, &config, new.rate_per_minute, new.burst)?;
        let id = Uuid::new_v4();
        let sealed = self.vault.save(id, &new.credentials).await?;
        let mut session = self.db.session().await?;
        let row = session
            .add_channel(&NewChannelRow {
                id,
                kind: kind.as_str().to_string(),
                name: name.clone(),
                config,
                credentials: sealed,
                account_label: label,
                rate_per_minute: rate,
                burst,
                created_by: actor_json(caller),
            })
            .await?
            .ok_or_else(name_taken)?;
        self.log(
            &mut session,
            caller,
            actions::CHANNEL_CREATE,
            CHANNELS_COLLECTION,
            id,
            json!({ "kind": kind.as_str(), "name": name }),
        )
        .await?;
        session.commit().await?;
        Ok(row)
    }

    /// The stored credentials: may hold references, see [`Self::usable`].
    async fn channel_secret(&self, id: Uuid) -> Result<(Kind, Value, Value)> {
        let ChannelSecretRow {
            kind,
            config,
            credentials,
        } = found("channel", self.db.channel_secret(id).await?)?;
        let kind =
            Kind::parse(&kind).ok_or_else(|| OmniError::Internal("unknown channel kind".into()))?;
        Ok((kind, config, self.vault.load(id, &credentials).await?))
    }

    /// Change a channel. New credentials or config are validated against the
    /// platform first; replacing credentials re-activates a channel whose
    /// token had been rejected.
    pub async fn update_channel(
        &self,
        caller: &Caller,
        id: Uuid,
        patch: ChannelPatch,
    ) -> Result<ChannelRecord> {
        let current = self.get_channel(id).await?;
        let (kind, old_config, old_creds) = self.channel_secret(id).await?;
        let mut changed: Vec<&str> = Vec::new();

        let name = match &patch.name {
            Some(n) => {
                let n = n.trim().to_string();
                if n.is_empty() || n.chars().count() > 200 {
                    return Err(OmniError::invalid("name must be 1-200 characters"));
                }
                changed.push("name");
                n
            }
            None => current.name.clone(),
        };
        let mut status = current.status.clone();
        if let Some(s) = &patch.status {
            if !["active", "disabled"].contains(&s.as_str()) {
                return Err(OmniError::invalid("status must be active or disabled"));
            }
            status = s.clone();
            changed.push("status");
        }
        let creds = patch
            .credentials
            .clone()
            .unwrap_or_else(|| old_creds.clone());
        let mut config = match &patch.config {
            Some(c) => {
                let mut merged = c.clone();
                // keep what the platform told us unless the client overrides it
                if let (Some(m), Some(old)) = (merged.as_object_mut(), old_config.as_object())
                    && let Some(v) = old.get("max_characters")
                {
                    m.entry("max_characters").or_insert(v.clone());
                }
                merged
            }
            None => old_config.clone(),
        };
        let mut label = current.account_label.clone();
        if patch.config.is_some() || patch.credentials.is_some() {
            // The stored token would go to the new host: ask for it again, so
            // that editing a channel does not reveal it.
            let host = |c: &Value| c["instance_url"].as_str().map(str::to_owned);
            if patch.credentials.is_none()
                && host(&config).and_then(|u| canonical_destination("omni.mastodon", &u).ok())
                    != host(&old_config)
            {
                return Err(OmniError::invalid(
                    "supply the credentials again to change the instance",
                ));
            }
            let usable = self.usable(kind, &config, &creds).await?;
            config = self.adapters.normalize(kind, &config, &usable)?;
            if kind == Kind::CustomHttp && config != old_config {
                return Err(OmniError::invalid(
                    "custom channel mappings and destination are immutable; create a new channel",
                ));
            }
            let (l, learned) = self.check_with_platform(kind, &config, &usable).await?;
            label = Some(l);
            for (k, v) in learned {
                if patch.config.as_ref().and_then(|c| c.get(&k)).is_none() {
                    config[k] = v;
                }
            }
            if patch.config.is_some() {
                changed.push("config");
            }
            if patch.credentials.is_some() {
                changed.push("credentials");
                if status == "credentials_invalid" {
                    status = "active".into();
                }
            }
        }
        let (rate, burst) = self.check_rate(
            kind,
            &config,
            patch.rate_per_minute.or(Some(current.rate_per_minute)),
            patch.burst.or(Some(current.burst)),
        )?;
        if patch.rate_per_minute.is_some() || patch.burst.is_some() {
            changed.push("rate");
        }
        let monthly_reads = match patch.metrics_monthly_reads {
            Some(Some(n)) if !(0..=10_000_000).contains(&n) => {
                return Err(OmniError::invalid(
                    "metrics_monthly_reads must be between 0 and 10000000",
                ));
            }
            Some(v) => {
                changed.push("metrics_monthly_reads");
                v
            }
            None => current.metrics_monthly_reads,
        };
        if changed.is_empty() {
            return Err(OmniError::invalid("nothing to update"));
        }
        let sealed = match patch.credentials {
            Some(_) => Some(self.vault.save(id, &creds).await?),
            None => None,
        };
        let mut session = self.db.session().await?;
        let row = session
            .write_channel(
                id,
                &ChannelWrite {
                    name,
                    status,
                    config,
                    credentials: sealed,
                    account_label: label,
                    rate_per_minute: rate,
                    burst,
                    metrics_monthly_reads: monthly_reads,
                },
            )
            .await?
            .ok_or_else(name_taken)?;
        // Never put values in the log: only which settings changed.
        self.log(
            &mut session,
            caller,
            actions::CHANNEL_UPDATE,
            CHANNELS_COLLECTION,
            id,
            json!({ "changed": changed }),
        )
        .await?;
        session.signal_deliveries().await?;
        session.commit().await?;
        Ok(row)
    }

    /// Check the stored credentials against the platform now.
    pub async fn validate_channel(&self, id: Uuid) -> Result<ChannelRecord> {
        let (kind, config, creds) = self.channel_secret(id).await?;
        let creds = self.usable(kind, &config, &creds).await?;
        let adapter = self.adapters.build(kind, &config, &creds)?;
        match adapter.validate_credentials().await {
            Ok(info) => {
                let channel = self.db.set_channel_valid(id, &info.display_name).await?;
                found("channel", channel)
            }
            Err(e) => {
                let message = truncate(&e.message, 500);
                self.db
                    .set_channel_failed(id, &message, e.credentials_invalid)
                    .await?;
                Err(platform_error(e))
            }
        }
    }

    pub async fn delete_channel(&self, caller: &Caller, id: Uuid) -> Result<()> {
        let mut session = self.db.session().await?;
        let name = found("channel", session.lock_channel(id).await?)?;
        if session.is_channel_used(id).await? {
            return Err(OmniError::conflict(
                "the channel has posts or deliveries; disable it instead (its history is kept)",
            ));
        }
        session.drop_channel(id).await?;
        self.log(
            &mut session,
            caller,
            actions::CHANNEL_DELETE,
            CHANNELS_COLLECTION,
            id,
            json!({ "name": name }),
        )
        .await?;
        session.commit().await?;
        Ok(())
    }

    // --------------------------------------------------------------- posts

    /// Check the content of a post against every target channel.
    async fn validate_post(
        &self,
        session: &mut Session,
        channel_ids: &[Uuid],
        body: &str,
        link: &Option<String>,
        media: &[Media],
    ) -> Result<()> {
        if channel_ids.is_empty() {
            return Err(OmniError::invalid(
                "channel_ids must name at least one channel",
            ));
        }
        if channel_ids.len() > MAX_CHANNELS_PER_POST {
            return Err(OmniError::invalid(format!(
                "a post can target at most {MAX_CHANNELS_PER_POST} channels"
            )));
        }
        let mut unique = channel_ids.to_vec();
        unique.sort();
        unique.dedup();
        if unique.len() != channel_ids.len() {
            return Err(OmniError::invalid("channel_ids contains a channel twice"));
        }
        if body.chars().count() > MAX_BODY_CHARS {
            return Err(OmniError::invalid(format!(
                "body is longer than {MAX_BODY_CHARS} characters"
            )));
        }
        if body.trim().is_empty() && media.is_empty() && link.is_none() {
            return Err(OmniError::invalid(
                "a post needs a body, a link or an image",
            ));
        }
        if let Some(l) = link {
            let ok = url::Url::parse(l)
                .map(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some())
                .unwrap_or(false);
            if !ok {
                return Err(OmniError::invalid("link must be an http(s) URL"));
            }
        }
        for m in media {
            let ok = url::Url::parse(&m.url)
                .map(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some())
                .unwrap_or(false);
            if !ok {
                return Err(OmniError::invalid("media url must be an http(s) URL"));
            }
        }
        let channels = session.channel_targets(channel_ids).await?;
        if channels.len() != channel_ids.len() {
            return Err(OmniError::invalid(
                "channel_ids names a channel that does not exist",
            ));
        }
        let tracked = self.tracked_link(link.as_deref(), Uuid::nil(), None)?;
        let effective = tracked.as_ref().map(|pair| &pair.0).or(link.as_ref());
        let text = match (effective, body.is_empty()) {
            (Some(l), true) => l.clone(),
            (Some(l), false) => format!("{body}\n\n{l}"),
            (None, _) => body.to_string(),
        };
        for channel in channels {
            let name = channel.name;
            let kind = Kind::parse(&channel.kind)
                .ok_or_else(|| OmniError::Internal("unknown kind".into()))?;
            let caps = Adapters::capabilities(kind, &channel.config);
            crate::adapters::validate_media(kind, media, &self.cfg).map_err(OmniError::invalid)?;
            if kind == Kind::YouTube && body.trim().is_empty() {
                return Err(OmniError::invalid(
                    "YouTube requires a video title in the post body",
                ));
            }
            if media.len() > caps.max_media {
                return Err(OmniError::invalid(format!(
                    "channel '{name}' ({kind}) accepts at most {} media file(s)",
                    caps.max_media
                )));
            }
            let limit = if media.is_empty() {
                caps.max_text
            } else {
                caps.max_caption
            };
            let len = (caps.length)(&text);
            if len > limit {
                return Err(OmniError::invalid(format!(
                    "the text is {len} characters, channel '{name}' ({kind}) allows {limit}"
                )));
            }
        }
        Ok(())
    }

    fn check_schedule(publish_at: Option<DateTime<Utc>>) -> Result<()> {
        if let Some(t) = publish_at
            && t > Utc::now() + MAX_SCHEDULE_AHEAD
        {
            return Err(OmniError::invalid("publish_at is more than a year ahead"));
        }
        Ok(())
    }

    fn check_source(collection: &Option<String>, item: &Option<String>) -> Result<()> {
        match (collection, item) {
            (None, None) => Ok(()),
            (Some(c), Some(i)) => {
                let ident = !c.is_empty()
                    && c.len() <= 63
                    && c.starts_with(|ch: char| ch.is_ascii_lowercase())
                    && c.chars()
                        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_');
                if !ident {
                    return Err(OmniError::invalid(
                        "source_collection is not a collection name",
                    ));
                }
                if i.is_empty() || i.len() > 200 {
                    return Err(OmniError::invalid("source_item must be 1-200 characters"));
                }
                Ok(())
            }
            _ => Err(OmniError::invalid(
                "source_collection and source_item go together",
            )),
        }
    }

    /// Create a post. It always starts as `pending_approval`: whoever writes
    /// it only proposes, someone with the publish ability approves.
    pub async fn create_post(&self, caller: &Caller, new: NewPost) -> Result<PostRecord> {
        Self::check_schedule(new.publish_at)?;
        Self::check_source(&new.source_collection, &new.source_item)?;
        let title = new
            .title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        if title.as_ref().is_some_and(|t| t.chars().count() > 200) {
            return Err(OmniError::invalid("title is longer than 200 characters"));
        }
        let id = Uuid::new_v4();
        let mut session = self.db.session().await?;
        self.validate_post(
            &mut session,
            &new.channel_ids,
            &new.body,
            &new.link,
            &new.media,
        )
        .await?;
        let source = new
            .source_collection
            .as_ref()
            .map(|c| json!({ "collection": c, "item": new.source_item }));
        let row = session
            .add_post(&NewPostRow {
                id,
                title,
                body: new.body,
                link: new.link,
                media: media_json(&new.media)?,
                channel_ids: new.channel_ids,
                publish_at: new.publish_at,
                source_collection: new.source_collection,
                source_item: new.source_item,
                created_by: actor_json(caller),
            })
            .await?;
        self.log(
            &mut session,
            caller,
            actions::POST_CREATE,
            POSTS_COLLECTION,
            id,
            json!({
                "channels": row.channel_ids,
                "publish_at": row.publish_at,
                "source": source,
            }),
        )
        .await?;
        session.commit().await?;
        Ok(row)
    }

    pub async fn get_post(&self, id: Uuid) -> Result<PostDetail> {
        let post = found("post", self.db.post(id).await?)?;
        let deliveries = self.db.post_deliveries(id).await?;
        Ok(PostDetail { post, deliveries })
    }

    pub async fn list_posts(&self, filter: &PostFilter, paging: Paging) -> Result<Vec<PostRecord>> {
        let (limit, offset) = page(paging);
        Ok(self.db.posts(filter, limit, offset).await?)
    }

    /// Edit a post that is still waiting for approval.
    pub async fn update_post(
        &self,
        caller: &Caller,
        id: Uuid,
        patch: PostPatch,
    ) -> Result<PostRecord> {
        let mut session = self.db.session().await?;
        let cur = found("post", session.lock_post(id).await?)?;
        if cur.status != "pending_approval" {
            return Err(OmniError::conflict(format!(
                "a post that is {} can no longer be edited",
                cur.status
            )));
        }
        let title = match patch.title {
            Some(t) => t.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()),
            None => cur.title.clone(),
        };
        let body = patch.body.unwrap_or_else(|| cur.body.clone());
        let link = patch.link.unwrap_or_else(|| cur.link.clone());
        let media: Vec<Media> = match patch.media {
            Some(m) => m,
            None => serde_json::from_value(cur.media.clone()).unwrap_or_default(),
        };
        let channels = patch.channel_ids.unwrap_or_else(|| cur.channel_ids.clone());
        let publish_at = patch.publish_at.unwrap_or(cur.publish_at);
        Self::check_schedule(publish_at)?;
        self.validate_post(&mut session, &channels, &body, &link, &media)
            .await?;
        let row = session
            .change_post(
                id,
                &PostChange {
                    title,
                    body,
                    link,
                    media: media_json(&media)?,
                    channel_ids: channels,
                    publish_at,
                },
            )
            .await?;
        self.log(
            &mut session,
            caller,
            actions::POST_UPDATE,
            POSTS_COLLECTION,
            id,
            json!({}),
        )
        .await?;
        session.commit().await?;
        Ok(row)
    }

    /// How long after its time a delivery is still worth sending.
    fn max_age(&self) -> ChronoDuration {
        ChronoDuration::from_std(self.cfg.max_age).unwrap_or(ChronoDuration::days(1))
    }

    fn require_publish(caller: &Caller) -> Result<()> {
        if caller.can_approve {
            Ok(())
        } else {
            Err(OmniError::Forbidden(
                "this needs the publish ability (and, for an agent, publish autonomy)".into(),
            ))
        }
    }

    /// Approve a post: create one queued delivery per channel, due at
    /// `publish_at` (or now). Needs the publish ability.
    pub async fn approve_post(
        &self,
        caller: &Caller,
        id: Uuid,
        note: Option<String>,
    ) -> Result<PostDetail> {
        Self::require_publish(caller)?;
        let mut session = self.db.session().await?;
        let post = found("post", session.lock_post(id).await?)?;
        if post.status != "pending_approval" {
            return Err(OmniError::conflict(format!(
                "the post is {}, not pending approval",
                post.status
            )));
        }
        // The channels may have been removed or disabled since the post was written.
        let targets = session.channel_targets(&post.channel_ids).await?;
        if targets.len() != post.channel_ids.len() {
            return Err(OmniError::conflict("a target channel no longer exists"));
        }
        let campaign = id.to_string();
        for channel in targets {
            let delivery = Uuid::new_v4();
            let token = Uuid::new_v4();
            let link = self.tracked_link(
                post.link.as_deref(),
                token,
                Some((Kind::parse(&channel.kind), &campaign)),
            )?;
            session
                .add_delivery(&NewDeliveryRow {
                    id: delivery,
                    post_id: id,
                    channel_id: channel.id,
                    max_attempts: self.cfg.max_attempts,
                    publish_at: post.publish_at,
                    max_age: self.max_age(),
                    idempotency_key: format!("contentera-{delivery}"),
                    link: link.map(|(public_url, destination)| TrackedLink {
                        token,
                        public_url,
                        destination,
                    }),
                })
                .await?;
        }
        session
            .decide_post(id, "approved", &actor_json(caller), note.as_deref())
            .await?;
        self.log(
            &mut session,
            caller,
            actions::POST_APPROVE,
            POSTS_COLLECTION,
            id,
            json!({ "channels": post.channel_ids, "publish_at": post.publish_at, "note": note }),
        )
        .await?;
        session.signal_deliveries().await?;
        session.commit().await?;
        self.get_post(id).await
    }

    pub async fn reject_post(
        &self,
        caller: &Caller,
        id: Uuid,
        note: Option<String>,
    ) -> Result<PostRecord> {
        Self::require_publish(caller)?;
        let mut session = self.db.session().await?;
        let post = found("post", session.lock_post(id).await?)?;
        if post.status != "pending_approval" {
            return Err(OmniError::conflict(format!(
                "the post is {}, not pending approval",
                post.status
            )));
        }
        let row = session
            .decide_post(id, "rejected", &actor_json(caller), note.as_deref())
            .await?;
        self.log(
            &mut session,
            caller,
            actions::POST_REJECT,
            POSTS_COLLECTION,
            id,
            json!({ "note": note }),
        )
        .await?;
        session.commit().await?;
        Ok(row)
    }

    /// Cancel a post: nothing further is sent. Deliveries already sent stay
    /// (use `unpublish`); one that is being sent right now may still finish.
    pub async fn cancel_post(&self, caller: &Caller, id: Uuid) -> Result<PostDetail> {
        let mut session = self.db.session().await?;
        let post = found("post", session.lock_post(id).await?)?;
        if !matches!(post.status.as_str(), "pending_approval" | "approved") {
            return Err(OmniError::conflict(format!(
                "the post is already {}",
                post.status
            )));
        }
        let cancelled = session.cancel_post(id).await?;
        self.log(
            &mut session,
            caller,
            actions::POST_CANCEL,
            POSTS_COLLECTION,
            id,
            json!({ "cancelled_deliveries": cancelled }),
        )
        .await?;
        session.commit().await?;
        self.get_post(id).await
    }

    /// Change when an approved post goes out (queued deliveries only).
    pub async fn reschedule_post(
        &self,
        caller: &Caller,
        id: Uuid,
        publish_at: Option<DateTime<Utc>>,
    ) -> Result<PostDetail> {
        Self::require_publish(caller)?;
        Self::check_schedule(publish_at)?;
        let mut session = self.db.session().await?;
        let post = found("post", session.lock_post(id).await?)?;
        if !matches!(post.status.as_str(), "pending_approval" | "approved") {
            return Err(OmniError::conflict(format!("the post is {}", post.status)));
        }
        session
            .reschedule_post(id, publish_at, self.max_age())
            .await?;
        self.log(
            &mut session,
            caller,
            actions::POST_RESCHEDULE,
            POSTS_COLLECTION,
            id,
            json!({ "publish_at": publish_at }),
        )
        .await?;
        session.signal_deliveries().await?;
        session.commit().await?;
        self.get_post(id).await
    }

    // ---------------------------------------------------------- deliveries

    pub async fn list_deliveries(
        &self,
        filter: &DeliveryFilter,
        paging: Paging,
    ) -> Result<Vec<DeliveryRecord>> {
        let (limit, offset) = page(paging);
        Ok(self.db.deliveries(filter, limit, offset).await?)
    }

    pub async fn get_delivery(&self, id: Uuid) -> Result<DeliveryDetail> {
        let delivery = found("delivery", self.db.delivery(id).await?)?;
        let attempts = self.db.delivery_attempts(id).await?;
        Ok(DeliveryDetail { delivery, attempts })
    }

    /// Queue a failed delivery again. If a previous attempt may have reached
    /// the platform (`ambiguous`), the caller must confirm that a duplicate is
    /// acceptable (`allow_duplicate`); the delivery then gets a new
    /// idempotency key.
    pub async fn retry_delivery(
        &self,
        caller: &Caller,
        id: Uuid,
        allow_duplicate: bool,
    ) -> Result<DeliveryDetail> {
        Self::require_publish(caller)?;
        let mut session = self.db.session().await?;
        let d = found("delivery", session.lock_delivery(id).await?)?;
        if d.state != "failed" {
            return Err(OmniError::conflict(format!(
                "the delivery is {}, only a failed one can be retried",
                d.state
            )));
        }
        let post_status = found("post", session.post_status(d.post_id).await?)?;
        if post_status != "approved" {
            return Err(OmniError::conflict(format!("the post is {post_status}")));
        }
        if d.ambiguous && !allow_duplicate {
            return Err(OmniError::conflict(
                "an earlier attempt may have published this post already (outcome unknown). \
                 Check the platform; if the post is missing, retry with allow_duplicate=true",
            ));
        }
        let key = if d.ambiguous {
            format!("contentera-{}-r{}", d.id, d.attempt)
        } else {
            d.idempotency_key.clone()
        };
        session
            .requeue_delivery(
                id,
                &Requeue {
                    more_attempts: self.cfg.max_attempts,
                    max_age: self.max_age(),
                    idempotency_key: key,
                },
            )
            .await?;
        session.end_channel_backoff(d.channel_id).await?;
        self.log(
            &mut session,
            caller,
            actions::DELIVERY_RETRY,
            DELIVERIES_COLLECTION,
            id,
            json!({ "post": d.post_id, "channel": d.channel_id, "allow_duplicate": allow_duplicate && d.ambiguous }),
        )
        .await?;
        session.signal_deliveries().await?;
        session.commit().await?;
        self.get_delivery(id).await
    }

    /// Cancel a delivery that has not started.
    pub async fn cancel_delivery(&self, caller: &Caller, id: Uuid) -> Result<DeliveryDetail> {
        let mut session = self.db.session().await?;
        let d = found("delivery", session.lock_delivery(id).await?)?;
        if d.state != "queued" {
            return Err(OmniError::conflict(format!(
                "the delivery is {}; only a queued one can be cancelled",
                d.state
            )));
        }
        session.cancel_delivery(id).await?;
        self.log(
            &mut session,
            caller,
            actions::DELIVERY_CANCEL,
            DELIVERIES_COLLECTION,
            id,
            json!({ "post": d.post_id }),
        )
        .await?;
        session.commit().await?;
        self.get_delivery(id).await
    }

    /// Delete a sent post from its platform.
    pub async fn unpublish_delivery(&self, caller: &Caller, id: Uuid) -> Result<DeliveryDetail> {
        Self::require_publish(caller)?;
        let d = self.get_delivery(id).await?.delivery;
        if d.state != "sent" || d.unpublished_at.is_some() {
            return Err(OmniError::conflict(
                "only a sent delivery that is still published can be unpublished",
            ));
        }
        let external = d
            .external_id
            .clone()
            .ok_or_else(|| OmniError::Internal("sent without an id".into()))?;
        let (kind, config, creds) = self.channel_secret(d.channel_id).await?;
        let creds = self.usable(kind, &config, &creds).await?;
        let adapter = self.adapters.build(kind, &config, &creds)?;
        if !adapter.capabilities().can_delete {
            return Err(OmniError::conflict(
                "this platform adapter cannot delete posts",
            ));
        }
        adapter.delete(&external).await.map_err(platform_error)?;
        let mut session = self.db.session().await?;
        session.set_delivery_unpublished(id).await?;
        self.log(
            &mut session,
            caller,
            actions::DELIVERY_UNPUBLISH,
            DELIVERIES_COLLECTION,
            id,
            json!({ "post": d.post_id }),
        )
        .await?;
        session.commit().await?;
        self.get_delivery(id).await
    }

    pub async fn status(&self) -> Result<Status> {
        let deliveries = self.db.count_deliveries().await?;
        let attention = self.db.count_refused_channels().await?;
        Ok(Status {
            deliveries: deliveries.into_iter().collect(),
            channels_needing_attention: attention,
            vault_key_id: self.vault.key_id().to_string(),
        })
    }
}

fn name_taken() -> OmniError {
    OmniError::conflict("a channel with this name already exists")
}

fn media_json(media: &[Media]) -> Result<Value> {
    serde_json::to_value(media).map_err(|e| OmniError::Internal(e.to_string()))
}
