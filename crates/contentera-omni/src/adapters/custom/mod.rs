//! Operator-approved HTTP publishers. Channels never control headers or hosts dynamically.
mod mapping;

use super::only_keys;
use crate::{
    channel::*,
    config::OmniConfig,
    error::OmniError,
    urlcheck::{is_private, parse_public_url},
};
use async_trait::async_trait;
use reqwest::{Client, Method, Response};
use serde_json::{Map, Value};
use std::time::Duration;
use url::{Host, Url};

pub(super) fn capabilities() -> Capabilities {
    Capabilities {
        max_text: 65536,
        max_caption: 65536,
        max_media: 16,
        idempotency_window: None,
        can_lookup: false,
        can_delete: false,
        length: |s| s.chars().count(),
        default_rate_per_minute: 60,
        default_burst: 1,
    }
}

fn endpoint(cfg: &OmniConfig, raw: &str) -> crate::Result<Url> {
    // Test-only loopback transport. No environment setting enables it in a normal build.
    let local = cfg!(feature = "test-support")
        && cfg.allow_insecure_urls
        && raw.starts_with("http://127.0.0.1:");
    let url = parse_public_url(raw, local).map_err(OmniError::invalid)?;
    if (local && url.host_str() != Some("127.0.0.1"))
        || url.host().is_some_and(|h| match h {
            Host::Ipv4(ip) => ip.is_multicast(),
            Host::Ipv6(ip) => ip.is_multicast(),
            Host::Domain(_) => false,
        })
    {
        return Err(OmniError::invalid("custom destination blocked"));
    }
    if url.query().is_some()
        || url.fragment().is_some()
        || !cfg
            .custom_endpoints
            .iter()
            .any(|s| Url::parse(s).is_ok_and(|u| u == url))
    {
        return Err(OmniError::invalid(
            "custom endpoint must be an approved URL without query or fragment",
        ));
    }
    Ok(url)
}

pub(super) fn normalize(
    cfg: &OmniConfig,
    config: &Map<String, Value>,
    creds: &Map<String, Value>,
) -> crate::Result<Value> {
    only_keys(
        config,
        &[
            "endpoint",
            "method",
            "authentication",
            "payload",
            "response",
        ],
        "custom config",
    )?;
    let mut out = Value::Object(config.clone());
    let url = endpoint(cfg, out["endpoint"].as_str().unwrap_or_default())?;
    out["endpoint"] = Value::String(url.to_string());
    if out["method"] != "POST" {
        return Err(OmniError::invalid("custom method must be POST"));
    }
    let auth = out["authentication"]
        .as_object()
        .ok_or_else(|| OmniError::invalid("authentication required"))?;
    match out["authentication"]["type"].as_str() {
        Some("none") if creds.is_empty() => only_keys(auth, &["type"], "authentication")?,
        Some("bearer") => {
            only_keys(auth, &["type", "credential"], "authentication")?;
            let name = out["authentication"]["credential"]
                .as_str()
                .unwrap_or_default();
            let token = creds.get(name).and_then(Value::as_str).unwrap_or_default();
            if name.is_empty()
                || name.len() > 64
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                || creds.len() != 1
                || token.is_empty()
                || token.len() > 16384
                || !token.bytes().all(|c| c.is_ascii_graphic())
                || out.to_string().contains(token)
            {
                return Err(OmniError::invalid(
                    "supply one named bearer credential separately from config",
                ));
            }
        }
        _ => return Err(OmniError::invalid("expected bearer or none authentication")),
    }
    mapping::validate(&out["payload"], &out["response"])?;
    Ok(out)
}

pub(super) struct Connector {
    url: Url,
    token: Option<String>,
    config: Value,
    timeout: Duration,
}

fn connect_error() -> ChannelError {
    ChannelError {
        transport: Some(Transport::Connect),
        ..ChannelError::new("custom destination unavailable")
    }
}
fn unknown() -> ChannelError {
    ChannelError {
        outcome_unknown: true,
        ..ChannelError::new("custom endpoint did not confirm delivery")
    }
}

impl Connector {
    pub(super) fn new(cfg: &OmniConfig, config: Value, credentials: &Value) -> crate::Result<Self> {
        let url = endpoint(cfg, config["endpoint"].as_str().unwrap_or_default())?;
        let token = config["authentication"]["credential"]
            .as_str()
            .and_then(|k| credentials[k].as_str())
            .map(str::to_owned);
        Ok(Self {
            url,
            token,
            config,
            timeout: cfg.request_timeout,
        })
    }

    // Resolve once per call and pin all vetted addresses to this client. Never follow
    // redirects, use ambient proxies or send a credential to a replacement host.
    async fn client(&self) -> Result<Client, ChannelError> {
        let mut builder = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(self.timeout);
        if let Some(Host::Domain(domain)) = self.url.host() {
            let port = self.url.port_or_known_default().ok_or_else(connect_error)?;
            let addrs: Vec<_> =
                tokio::time::timeout(self.timeout, tokio::net::lookup_host((domain, port)))
                    .await
                    .map_err(|_| connect_error())?
                    .map_err(|_| connect_error())?
                    .collect();
            if addrs.is_empty() {
                return Err(connect_error());
            }
            if addrs
                .iter()
                .any(|a| is_private(a.ip()) || a.ip().is_multicast())
            {
                return Err(ChannelError::new("custom destination blocked"));
            }
            builder = builder.resolve_to_addrs(domain, &addrs);
        }
        builder.build().map_err(|_| connect_error())
    }

    async fn send(&self, post: Option<&PublishRequest>) -> Result<Response, ChannelError> {
        let client = self.client().await?;
        let mut req = if let Some(post) = post {
            let mut payload = self.config["payload"].clone();
            mapping::render(&mut payload, Some(post))
                .map_err(|_| ChannelError::new("invalid mapping"))?;
            let bytes = serde_json::to_vec(&payload)
                .map_err(|_| ChannelError::new("invalid JSON payload"))?;
            if bytes.len() > 1024 * 1024 {
                return Err(ChannelError::new("custom payload exceeds 1 MiB"));
            }
            client
                .post(self.url.clone())
                .header("Idempotency-Key", &post.idempotency_key)
                .header("Content-Type", "application/json")
                .body(bytes)
        } else {
            client.request(Method::HEAD, self.url.clone())
        };
        if let Some(token) = &self.token {
            req = req.bearer_auth(token)
        }
        let response = req.send().await.map_err(|e| {
            if e.is_connect() || post.is_none() {
                connect_error()
            } else {
                unknown()
            }
        })?;
        let status = response.status().as_u16();
        if !response.status().is_success() {
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|h| h.to_str().ok()?.parse::<u64>().ok())
                .map(Duration::from_secs);
            return Err(ChannelError {
                status: Some(status),
                retry_after,
                credentials_invalid: matches!(status, 401 | 403),
                outcome_unknown: post.is_some() && (status >= 500 || status == 408),
                ..ChannelError::new("custom endpoint rejected request")
            });
        }
        Ok(response)
    }
}

#[async_trait]
impl Channel for Connector {
    fn kind(&self) -> Kind {
        Kind::CustomHttp
    }
    fn capabilities(&self) -> Capabilities {
        capabilities()
    }
    async fn validate_credentials(&self) -> Result<AccountInfo, ChannelError> {
        self.send(None).await?;
        Ok(AccountInfo {
            display_name: self.url.origin().ascii_serialization(),
            ..Default::default()
        })
    }
    async fn publish(&self, post: &PublishRequest) -> Result<Published, ChannelError> {
        let mut response = self.send(Some(post)).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| unknown())? {
            if bytes.len() + chunk.len() > 65536 {
                return Err(unknown());
            }
            bytes.extend_from_slice(&chunk);
        }
        let data = serde_json::from_slice(&bytes).map_err(|_| unknown())?;
        mapping::extract(&data, &self.config["response"], self.token.as_deref()).ok_or_else(unknown)
    }
    fn classify_error(&self, e: &ChannelError) -> ErrorClass {
        if e.status == Some(429) {
            ErrorClass::RateLimited {
                retry_after: e.retry_after,
            }
        } else if e.outcome_unknown || e.transport.is_some() {
            ErrorClass::Retryable
        } else {
            ErrorClass::Permanent
        }
    }
}
