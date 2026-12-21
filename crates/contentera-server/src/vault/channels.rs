//! An immutable reference is published only after the private write commits.
//! A failed CMS transaction may leave an unreferenced version, never a broken pointer.
use super::*;
use contentera_omni::{ChannelSecrets, OmniError};

fn unavailable(_: Fault) -> OmniError {
    OmniError::Vault("channel secret unavailable".into())
}

impl Vault {
    async fn put_channel(&self, channel: Uuid, value: &Value) -> Result<i64> {
        let mut tx = self.pool.begin().await?;
        self.fence(&mut tx).await?;
        let name = format!("channel-{channel}");
        let (id, rev): (Uuid, i64) = sqlx::query_as(
            "INSERT INTO vault.secrets(namespace,name,revision) VALUES('system',$1,1)
             ON CONFLICT(namespace,name) DO UPDATE SET revision=vault.secrets.revision+1
             WHERE vault.secrets.enabled RETURNING id,revision",
        )
        .bind(&name)
        .fetch_one(&mut *tx)
        .await?;
        let plain = Zeroizing::new(serde_json::to_vec(value).map_err(|_| Fault::Invalid)?);
        let path = format!("system/{name}");
        self.store(&mut tx, id, &path, rev, &plain).await?;
        if self.read_channel(&mut tx, channel, rev).await? != *value {
            return Err(Fault::Unavailable);
        }
        audit(&mut tx, None, Some(id), Some(rev), "channel.store", "ok").await?;
        tx.commit().await?;
        Ok(rev)
    }

    async fn read_channel(&self, db: &mut PgConnection, channel: Uuid, rev: i64) -> Result<Value> {
        let name = format!("channel-{channel}");
        let (id, sealed, wrapped): (Uuid, Vec<u8>, Vec<u8>) = sqlx::query_as(
            "SELECT s.id,v.sealed,v.wrapped_key FROM vault.secrets s
             JOIN vault.versions v ON v.secret_id=s.id
             WHERE s.namespace='system' AND s.name=$1 AND v.revision=$2 AND s.enabled",
        )
        .bind(&name)
        .bind(rev)
        .fetch_one(&mut *db)
        .await?;
        let ctx = self.context(id, &format!("system/{name}"), rev);
        let plain = crypto::decrypt(&self.key, &ctx, &sealed, &wrapped)?;
        let value = serde_json::from_slice(&plain).map_err(|_| Fault::Unavailable)?;
        audit(db, None, Some(id), Some(rev), "channel.use", "ok").await?;
        Ok(value)
    }
}

#[async_trait::async_trait]
impl ChannelSecrets for Vault {
    async fn store_channel(&self, channel: Uuid, value: &Value) -> contentera_omni::Result<i64> {
        self.put_channel(channel, value).await.map_err(unavailable)
    }

    async fn load_channel(&self, channel: Uuid, rev: i64) -> contentera_omni::Result<Value> {
        let mut db = self
            .pool
            .acquire()
            .await
            .map_err(|_| unavailable(Fault::Unavailable))?;
        self.read_channel(&mut db, channel, rev)
            .await
            .map_err(unavailable)
    }
}
