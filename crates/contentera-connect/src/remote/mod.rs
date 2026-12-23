//! Database Connect in another process: `client` calls it, `server` is it.

pub(crate) mod client;
pub(crate) mod server;
#[cfg(feature = "through-service")]
mod through;

pub(crate) mod proto {
    #![allow(clippy::pedantic)]
    tonic::include_proto!("contentera.connect.v1");
}

/// See `HelloReply.protocol`.
pub(crate) const PROTOCOL: u32 = 1;

/// Marks a call from a node that serves agents: it runs on the smaller pool
/// whose statements have a time limit.
pub(crate) const AGENTS: &str = "contentera-agents";

/// A message is as large as the data in it: both sides are ours.
pub(crate) const LARGEST: usize = 1 << 30;

/// The secret that both sides know.
#[derive(Clone)]
pub struct ServiceToken(pub(crate) tonic::metadata::AsciiMetadataValue);

impl std::fmt::Debug for ServiceToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ServiceToken(..)")
    }
}

impl ServiceToken {
    pub fn parse(raw: &str) -> Result<Self, String> {
        if raw.len() < 32 || !raw.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("a service token has at least 32 visible ASCII characters".into());
        }
        let mut value: tonic::metadata::AsciiMetadataValue = format!("Bearer {raw}")
            .parse()
            .map_err(|_| "the service token is not a valid header".to_string())?;
        value.set_sensitive(true);
        Ok(ServiceToken(value))
    }
}
