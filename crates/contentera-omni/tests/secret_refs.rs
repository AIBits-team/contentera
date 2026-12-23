//! Channels that name a stored secret instead of carrying its value.

mod common;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use common::{Env, KEY, TG_TOKEN, admin, test_config};
use contentera_omni::{ChannelPatch, ChannelSecrets, NewChannel, Omni, OmniError, Result, Vault};
use serde_json::{Value, json};
use uuid::Uuid;

const CHAT: &str = "-1001234";
const PATH: &str = "integrations/news";

/// The Secret Manager in memory: one bound secret and the channel documents.
#[derive(Default)]
struct Store {
    channels: Mutex<HashMap<(Uuid, i64), Value>>,
    bound: Mutex<HashMap<(String, String, String), String>>,
}

impl Store {
    fn bind(&self, value: &str) {
        let key = (PATH.into(), "omni.telegram".into(), CHAT.into());
        self.bound.lock().unwrap().insert(key, value.into());
    }
}

#[async_trait]
impl ChannelSecrets for Store {
    async fn store_channel(&self, channel: Uuid, value: &Value) -> Result<i64> {
        let mut all = self.channels.lock().unwrap();
        let revision = all.keys().filter(|k| k.0 == channel).count() as i64 + 1;
        all.insert((channel, revision), value.clone());
        Ok(revision)
    }
    async fn load_channel(&self, channel: Uuid, revision: i64) -> Result<Value> {
        let all = self.channels.lock().unwrap();
        all.get(&(channel, revision))
            .cloned()
            .ok_or_else(|| OmniError::Vault("missing".into()))
    }
    async fn bound_secret(&self, path: &str, consumer: &str, to: &str) -> Result<Option<String>> {
        let key = (path.into(), consumer.into(), to.into());
        Ok(self.bound.lock().unwrap().get(&key).cloned())
    }
}

fn draft(name: &str, path: &str, chat: &str) -> NewChannel {
    NewChannel {
        kind: "telegram".into(),
        name: name.into(),
        config: json!({ "chat_id": chat }),
        credentials: json!({ "bot_token": { "secret_ref": path } }),
        rate_per_minute: Some(6000),
        burst: Some(100),
    }
}

async fn managed() -> (Env, Arc<Store>) {
    let mut env = Env::new().await;
    let store = Arc::new(Store::default());
    let vault = Vault::new(KEY, []).unwrap().with_channels(store.clone());
    env.omni = Omni::start(
        contentera_connect::PostgresConnector::new(env.db.pool.clone()),
        vault,
        test_config(&env.tg, &env.fb),
    )
    .await
    .unwrap();
    (env, store)
}

#[tokio::test]
async fn a_replaced_or_unbound_secret_takes_effect_on_the_next_delivery() {
    let (env, store) = managed().await;
    store.bind(&format!("{TG_TOKEN}\n"));
    let channel = env
        .omni
        .create_channel(&admin(), draft("By reference", PATH, CHAT))
        .await
        .unwrap();
    assert!(!json!(channel).to_string().contains(TG_TOKEN));
    // The channel's own record holds the name, never the value.
    let stored = store.load_channel(channel.id, 1).await.unwrap();
    assert_eq!(stored, json!({ "bot_token": { "secret_ref": PATH } }));

    let first = env.published_post(vec![channel.id], "first").await;
    env.omni.tick("t").await.unwrap();
    assert_eq!(env.delivery(first, channel.id).await.delivery.state, "sent");

    // Unbound (or disabled): the delivery waits, nothing is sent.
    store.bound.lock().unwrap().clear();
    let second = env.published_post(vec![channel.id], "second").await;
    env.omni.tick("t").await.unwrap();
    let waiting = env.delivery(second, channel.id).await.delivery;
    assert_ne!(waiting.state, "sent");
    assert_ne!(waiting.state, "failed");
    assert!(matches!(
        env.omni.validate_channel(channel.id).await,
        Err(OmniError::SecretNotBound(_))
    ));
    // The channel can still be renamed or switched off meanwhile.
    let off = ChannelPatch {
        name: Some("Renamed".into()),
        ..Default::default()
    };
    env.omni
        .update_channel(&admin(), channel.id, off)
        .await
        .unwrap();

    store.bind(TG_TOKEN);
    env.make_due().await;
    env.omni.tick("t").await.unwrap();
    assert_eq!(
        env.delivery(second, channel.id).await.delivery.state,
        "sent"
    );

    // A replaced value is used at once, without touching the channel.
    store.bind("123456:another-token");
    assert!(matches!(
        env.omni.validate_channel(channel.id).await,
        Err(OmniError::Credentials(_))
    ));
    env.cleanup().await;
}

#[tokio::test]
async fn a_channel_editor_cannot_send_a_secret_elsewhere() {
    let (env, store) = managed().await;
    store.bind(TG_TOKEN);
    let refused = |draft| {
        let omni = env.omni.clone();
        async move {
            match omni.create_channel(&admin(), draft).await {
                Err(e @ OmniError::SecretNotBound(_)) => e.to_string(),
                other => panic!("expected a refusal, got {other:?}"),
            }
        }
    };
    let elsewhere = refused(draft("a", PATH, "-999")).await;
    let missing = refused(draft("b", "integrations/none", CHAT)).await;
    assert_eq!(elsewhere, missing, "existence must not show");

    let mut other_kind = draft("c", PATH, CHAT);
    other_kind.kind = "mastodon".into();
    other_kind.config = json!({ "instance_url": env.ms.base_url() });
    other_kind.credentials = json!({ "access_token": { "secret_ref": PATH } });
    refused(other_kind).await;

    // Moving a working channel to another destination asks again.
    let channel = env
        .omni
        .create_channel(&admin(), draft("d", PATH, CHAT))
        .await
        .unwrap();
    let moved = ChannelPatch {
        config: Some(json!({ "chat_id": "-999" })),
        ..Default::default()
    };
    assert!(matches!(
        env.omni.update_channel(&admin(), channel.id, moved).await,
        Err(OmniError::SecretNotBound(_))
    ));
    env.cleanup().await;
}

#[tokio::test]
async fn references_need_the_secret_manager_and_the_exact_shape() {
    let env = Env::new().await;
    assert!(matches!(
        env.omni
            .create_channel(&admin(), draft("a", PATH, CHAT))
            .await,
        Err(OmniError::Invalid(_))
    ));
    env.cleanup().await;

    let (env, store) = managed().await;
    store.bind(TG_TOKEN);
    let mut extra = draft("b", PATH, CHAT);
    extra.credentials["bot_token"]["to"] = json!("elsewhere");
    assert!(matches!(
        env.omni.create_channel(&admin(), extra).await,
        Err(OmniError::Invalid(_))
    ));
    env.cleanup().await;
}

#[tokio::test]
async fn moving_a_mastodon_channel_needs_its_token_again() {
    let env = Env::new().await;
    let moved = |url: &str| ChannelPatch {
        config: Some(json!({ "instance_url": url })),
        ..Default::default()
    };
    // Same instance, another spelling: nothing moves.
    let same = format!("{}/", env.ms.base_url());
    let who = admin();
    let update = env.omni.update_channel(&who, env.ms_ch, moved(&same));
    update.await.unwrap();
    let other = moved("http://127.0.0.1:9");
    let refused = env.omni.update_channel(&admin(), env.ms_ch, other).await;
    assert!(matches!(refused, Err(OmniError::Invalid(_))));
    env.cleanup().await;
}
