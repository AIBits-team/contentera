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

    async fn read_bound(&self, path: &str, consumer: &str, to: &str) -> Result<Option<String>> {
        let mut db = self.pool.acquire().await?;
        let found: Option<(Uuid, i64, Vec<u8>, Vec<u8>)> = sqlx::query_as(
            "SELECT s.id,s.revision,v.sealed,v.wrapped_key FROM vault.bindings b
             JOIN vault.secrets s ON s.id=b.secret_id
             JOIN vault.versions v ON v.secret_id=s.id AND v.revision=s.revision
             WHERE s.namespace||'/'||s.name=$1 AND s.namespace<>'system' AND s.enabled
               AND b.consumer=$2 AND b.destination=$3",
        )
        .bind(path)
        .bind(consumer)
        .bind(to)
        .fetch_optional(&mut *db)
        .await?;
        let target = Some((consumer, to));
        let Some((id, rev, sealed, wrapped)) = found else {
            audit_target(&mut db, None, None, None, "secret.use", "denied", target).await?;
            return Ok(None);
        };
        let ctx = self.context(id, path, rev);
        let plain = crypto::decrypt(&self.key, &ctx, &sealed, &wrapped)?;
        let value = std::str::from_utf8(&plain).map_err(|_| Fault::Unavailable)?;
        // Record the use before handing out the value.
        let (id, rev) = (Some(id), Some(rev));
        audit_target(&mut db, None, id, rev, "secret.use", "ok", target).await?;
        Ok(Some(value.to_owned()))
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

    async fn bound_secret(
        &self,
        path: &str,
        consumer: &str,
        destination: &str,
    ) -> contentera_omni::Result<Option<String>> {
        self.read_bound(path, consumer, destination)
            .await
            .map_err(|_| OmniError::Vault("stored secret unavailable".into()))
    }
}
