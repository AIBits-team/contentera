//! Where the keys of AI providers are kept.

use contentera_omni::Vault;
use serde_json::Value;
use uuid::Uuid;

/// A key could not be stored or read. The reason is in the log.
#[derive(Debug)]
pub struct KeyError;

type Result<T> = std::result::Result<T, KeyError>;

/// The Secret Manager, or [`SealedKeys`].
#[async_trait::async_trait]
pub trait KeyStore: Send + Sync {
    /// Keep the value for this connection. The answer is what the
    /// connection's row holds; it is useless without the store.
    async fn store(&self, connection: Uuid, value: &Value) -> Result<String>;
    async fn load(&self, connection: Uuid, reference: &str) -> Result<Value>;
    /// The connection is gone.
    async fn retire(&self, connection: Uuid) -> Result<()>;
}

/// Sealed with `CONTENTERA_AI_SECRET_KEY`, in the row of the connection.
pub struct SealedKeys(Vault);

impl SealedKeys {
    pub fn new(key: &str) -> std::result::Result<Self, String> {
        Vault::new(key, []).map(SealedKeys)
    }
}

#[async_trait::async_trait]
impl KeyStore for SealedKeys {
    async fn store(&self, connection: Uuid, value: &Value) -> Result<String> {
        self.0.seal(connection, value).map_err(|_| KeyError)
    }

    async fn load(&self, connection: Uuid, reference: &str) -> Result<Value> {
        self.0.open(connection, reference).map_err(|_| {
            tracing::error!(%connection, "an AI key cannot be opened: was CONTENTERA_AI_SECRET_KEY changed?");
            KeyError
        })
    }

    async fn retire(&self, _: Uuid) -> Result<()> {
        Ok(())
    }
}
