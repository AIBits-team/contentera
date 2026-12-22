//! The HTTP client shared by the adapters: no redirects (a redirect would
//! carry credentials to another host), timeouts, and error mapping that
//! distinguishes "nothing was sent" from "no answer came".
//!
//! [`Http::guarded`] also refuses names that resolve to a private address:
//! channel settings and media URLs come from API clients. The addresses that
//! were checked are the ones connected to, so a name cannot change in between.

use std::{collections::HashSet, net::SocketAddr, sync::Arc, time::Duration};

use reqwest::{
    RequestBuilder, Response,
    dns::{Addrs, Name, Resolve, Resolving},
    header::HeaderMap,
};
use serde_json::Value;
use url::Url;

use crate::{
    channel::{ChannelError, Transport},
    config::OmniConfig,
    urlcheck::is_private,
};

/// The answers of the APIs we call are far smaller than this.
const MAX_ANSWER_BYTES: usize = 4 * 1024 * 1024;

/// An answer is cut to this when it is turned into an error message.
const MAX_MESSAGE_CHARS: usize = 300;

#[derive(Clone)]
pub struct Http {
    client: reqwest::Client,
}

/// A complete answer.
#[derive(Debug)]
pub struct Raw {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Raw {
    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// `Retry-After` in seconds (the HTTP-date form is not used by the three
    /// platforms and is ignored).
    pub fn retry_after(&self) -> Option<Duration> {
        self.headers
            .get(reqwest::header::RETRY_AFTER)?
            .to_str()
            .ok()?
            .trim()
            .parse::<u64>()
            .ok()
            .map(Duration::from_secs)
    }

    /// A short piece of the body for error messages.
    pub fn snippet(&self) -> String {
        let text = String::from_utf8_lossy(&self.body);
        truncate(text.trim(), MAX_MESSAGE_CHARS)
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push('…');
        out
    }
}

/// Remove every secret from `s`.
pub fn redact(s: &str, secrets: &[&str]) -> String {
    let mut out = s.to_string();
    for secret in secrets.iter().filter(|s| s.len() >= 4) {
        out = out.replace(secret, "[redacted]");
    }
    out
}

/// Resolves names, but refuses those that lead to a private address. The
/// hosts the operator configured are exempt: they may well be internal.
struct GuardedDns {
    trusted: Arc<HashSet<String>>,
}

impl GuardedDns {
    fn new(cfg: &OmniConfig) -> GuardedDns {
        // With an outgoing proxy, its name is the one that is resolved.
        let proxies = ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"]
            .iter()
            .flat_map(|k| [k.to_string(), k.to_ascii_lowercase()])
            .filter_map(|k| std::env::var(k).ok());
        let trusted = [
            Some(cfg.telegram_api_base.clone()),
            Some(cfg.facebook_graph_base.clone()),
            cfg.video_origin.clone(),
        ]
        .into_iter()
        .flatten()
        .chain(proxies)
        .filter_map(|raw| {
            Url::parse(&raw)
                .ok()
                .filter(Url::has_host)
                .or_else(|| Url::parse(&format!("http://{raw}")).ok())
        })
        .filter_map(|u| u.host_str().map(str::to_ascii_lowercase))
        .collect();
        GuardedDns {
            trusted: Arc::new(trusted),
        }
    }
}

impl Resolve for GuardedDns {
    fn resolve(&self, name: Name) -> Resolving {
        let trusted = self.trusted.clone();
        Box::pin(async move {
            let host = name.as_str();
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, 0)).await?.collect();
            if !trusted.contains(&host.to_ascii_lowercase())
                && addrs.iter().any(|a| is_private(a.ip()))
            {
                return Err(format!("{host} resolves to a local or private address").into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// Read the body, giving up (`None`) as soon as it is longer than `max`.
async fn read_body(mut resp: Response, max: usize) -> reqwest::Result<Option<Vec<u8>>> {
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if body.len() + chunk.len() > max {
            return Ok(None);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Some(body))
}

impl Http {
    pub fn new(timeout: Duration) -> Result<Http, String> {
        Self::build(timeout, None)
    }

    /// The client of the channels: private addresses are refused unless the
    /// configuration allows insecure URLs.
    pub fn guarded(cfg: &OmniConfig) -> Result<Http, String> {
        let dns = (!cfg.allow_insecure_urls).then(|| GuardedDns::new(cfg));
        Self::build(cfg.request_timeout, dns)
    }

    fn build(timeout: Duration, dns: Option<GuardedDns>) -> Result<Http, String> {
        let mut builder = reqwest::Client::builder();
        if let Some(dns) = dns {
            builder = builder.dns_resolver(Arc::new(dns));
        }
        let client = builder
            .timeout(timeout)
            .connect_timeout(timeout.min(Duration::from_secs(10)))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("contentera-omni/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("cannot build the HTTP client: {e}"))?;
        Ok(Http { client })
    }

    pub fn get(&self, url: &str) -> RequestBuilder {
        self.client.get(url)
    }
    pub fn post(&self, url: &str) -> RequestBuilder {
        self.client.post(url)
    }
    pub fn delete(&self, url: &str) -> RequestBuilder {
        self.client.delete(url)
    }

    /// Send and read the whole answer. A platform's answer is small; one that
    /// is not is given up on, and what the request did is unknown. A transport failure becomes a
    /// [`ChannelError`]: `Connect` when nothing can have been sent, `NoAnswer`
    /// (outcome unknown) otherwise. `secrets` are removed from any message.
    pub async fn send(&self, rb: RequestBuilder, secrets: &[&str]) -> Result<Raw, ChannelError> {
        self.exchange(rb, secrets, MAX_ANSWER_BYTES)
            .await?
            .ok_or_else(|| ChannelError {
                outcome_unknown: true,
                ..ChannelError::new("the platform's answer is too large")
            })
    }

    /// `GET` a file of at most `max` bytes.
    pub async fn download(
        &self,
        url: &str,
        secrets: &[&str],
        max: usize,
    ) -> Result<Raw, ChannelError> {
        self.exchange(self.get(url), secrets, max)
            .await?
            .ok_or_else(|| ChannelError {
                // Not a platform answer: a status that classifies as permanent.
                status: Some(413),
                ..ChannelError::new("the media file is too large")
            })
    }

    async fn exchange(
        &self,
        rb: RequestBuilder,
        secrets: &[&str],
        max: usize,
    ) -> Result<Option<Raw>, ChannelError> {
        let transport_error = |e: reqwest::Error| {
            let e = e.without_url();
            let connect = e.is_connect();
            ChannelError {
                status: None,
                code: None,
                message: redact(
                    &if e.is_timeout() {
                        "the platform did not answer in time".to_string()
                    } else if connect {
                        format!("cannot connect to the platform: {e}")
                    } else {
                        format!("the connection failed: {e}")
                    },
                    secrets,
                ),
                retry_after: None,
                transport: Some(if connect {
                    Transport::Connect
                } else {
                    Transport::NoAnswer
                }),
                credentials_invalid: false,
                outcome_unknown: !connect,
            }
        };
        let resp = rb.send().await.map_err(transport_error)?;
        let status = resp.status().as_u16();
        let headers = resp.headers().clone();
        let body = read_body(resp, max).await.map_err(transport_error)?;
        Ok(body.map(|body| Raw {
            status,
            headers,
            body,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_removes_secrets_and_ignores_trivial_ones() {
        assert_eq!(
            redact(
                "bot123:SECRET failed, SECRET",
                &["123:SECRET", "SECRET", "ab"]
            ),
            "bot[redacted] failed, [redacted]"
        );
        assert_eq!(redact("abab", &["ab"]), "abab");
    }

    #[test]
    fn truncate_counts_chars() {
        assert_eq!(truncate("héllo", 10), "héllo");
        assert_eq!(truncate("héllo", 2), "hé…");
    }

    /// A server on 127.0.0.1 that answers with `len` bytes; its port.
    async fn serve(len: usize) -> u16 {
        let app = axum::Router::new().fallback(move || async move { "x".repeat(len) });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await });
        port
    }

    #[tokio::test]
    async fn a_name_that_resolves_to_a_private_address_is_refused() {
        let url = format!("http://localhost:{}/", serve(2).await);
        let mut cfg = OmniConfig::default();
        let http = Http::guarded(&cfg).unwrap();
        let e = http.send(http.get(&url), &[]).await.unwrap_err();
        assert!(matches!(e.transport, Some(Transport::Connect)), "{e:?}");
        // the operator's own hosts may be internal
        cfg.telegram_api_base = url.clone();
        let http = Http::guarded(&cfg).unwrap();
        assert_eq!(http.send(http.get(&url), &[]).await.unwrap().body, b"xx");
    }

    #[tokio::test]
    async fn answers_and_downloads_are_bounded() {
        let http = Http::new(Duration::from_secs(5)).unwrap();
        let url = format!("http://127.0.0.1:{}/", serve(MAX_ANSWER_BYTES + 1).await);
        let e = http.send(http.get(&url), &[]).await.unwrap_err();
        assert!(e.outcome_unknown, "{e:?}");
        let e = http.download(&url, &[], 100).await.unwrap_err();
        assert_eq!((e.status, e.outcome_unknown), (Some(413), false));
        let ok = http.download(&url, &[], MAX_ANSWER_BYTES + 1).await;
        assert_eq!(ok.unwrap().body.len(), MAX_ANSWER_BYTES + 1);
    }
}
