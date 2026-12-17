//! Local scheduling, one non-idempotent write per delivery. Provider contracts:
//! https://learn.microsoft.com/linkedin/marketing/community-management/shares/posts-api
//! https://docs.x.com/x-api/posts/create-post
//! https://docs.zaloplatforms.com/docs/OA/tin-nhan/tin-tu-van/
//! https://developers.google.com/youtube/v3/docs/videos/insert
//! https://developers.tiktok.com/doc/content-posting-api-reference-direct-post
use super::{only_keys, text_field, with_flags};
use crate::{
    channel::*,
    config::OmniConfig,
    error::OmniError,
    http::{Http, Raw},
    urlcheck::parse_public_url,
};
use async_trait::async_trait;
use serde_json::{Map, Value, json};

pub(super) fn normalize(
    kind: Kind,
    config: &Map<String, Value>,
    creds: &Map<String, Value>,
) -> crate::Result<Value> {
    only_keys(creds, &["access_token"], "credentials")?;
    let token = creds
        .get("access_token")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if token.is_empty() || token.len() > 16384 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(OmniError::invalid("invalid credentials.access_token"));
    }
    let key = match kind {
        Kind::LinkedIn => "author",
        Kind::Zalo => "user_id",
        Kind::YouTube | Kind::TikTok => "privacy",
        Kind::X => {
            only_keys(config, &["retry_unknown_outcome"], "config")?;
            return with_flags(json!({}), config);
        }
        _ => unreachable!(),
    };
    only_keys(config, &[key, "retry_unknown_outcome"], "config")?;
    let value = text_field(config, key, key)?;
    let valid = match kind {
        Kind::LinkedIn => value.strip_prefix("urn:li:person:").is_some_and(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }),
        Kind::Zalo => value.bytes().all(|b| b.is_ascii_digit()),
        Kind::YouTube => matches!(value, "private" | "unlisted" | "public"),
        Kind::TikTok => matches!(
            value,
            "SELF_ONLY" | "PUBLIC_TO_EVERYONE" | "MUTUAL_FOLLOW_FRIENDS" | "FOLLOWER_OF_CREATOR"
        ),
        _ => false,
    };
    if !valid {
        return Err(OmniError::invalid(format!("invalid {kind} config.{key}")));
    }
    with_flags(json!({key:value}), config)
}

pub(super) fn capabilities(kind: Kind) -> Capabilities {
    let limit = match kind {
        Kind::LinkedIn => 3000,
        Kind::Zalo => 2000,
        Kind::X => 280,
        Kind::YouTube => 5000,
        Kind::TikTok => 2200,
        _ => unreachable!(),
    };
    Capabilities {
        max_text: limit,
        max_caption: limit,
        max_media: usize::from(matches!(kind, Kind::YouTube | Kind::TikTok)),
        idempotency_window: None,
        can_lookup: false,
        can_delete: false,
        length: match kind {
            Kind::X => |s| {
                s.chars()
                    .map(|c| {
                        if matches!(c as u32,0..=4351|8192..=8205|8208..=8223|8242..=8247) {
                            1
                        } else {
                            2
                        }
                    })
                    .sum()
            },
            Kind::YouTube => str::len,
            _ => |s| s.encode_utf16().count(),
        },
        default_rate_per_minute: 6,
        default_burst: 1,
    }
}

pub(crate) fn validate_media(kind: Kind, media: &[Media], cfg: &OmniConfig) -> Result<(), String> {
    if !matches!(kind, Kind::TikTok | Kind::YouTube) {
        return Ok(());
    }
    let [file] = media else {
        return Err(format!("{kind} requires one video"));
    };
    let url = parse_public_url(&file.url, cfg.allow_insecure_urls)?;
    let trusted = parse_public_url(
        cfg.video_origin
            .as_deref()
            .ok_or("CONTENTERA_OMNI_VIDEO_ORIGIN is required for video")?,
        cfg.allow_insecure_urls,
    )?;
    if trusted.origin() != url.origin()
        || trusted.path() != "/"
        || trusted.query().is_some()
        || trusted.fragment().is_some()
    {
        return Err("video URL must match the configured video origin".into());
    }
    Ok(())
}

pub(super) struct Publisher {
    kind: Kind,
    http: Http,
    cfg: OmniConfig,
    config: Value,
    token: String,
    base: String,
}
// Escape LinkedIn little-text markup so a plain post cannot become a mention.
fn commentary(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if r"|{}@[]()<>#\*_~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn ambiguous() -> ChannelError {
    ChannelError {
        outcome_unknown: true,
        ..ChannelError::new("publication could not be confirmed")
    }
}
fn malformed() -> ChannelError {
    ChannelError::new("invalid platform response")
}

impl Publisher {
    pub(super) fn new(
        kind: Kind,
        http: Http,
        cfg: &OmniConfig,
        config: &Value,
        token: String,
    ) -> Self {
        let base = match kind {
            Kind::LinkedIn => "https://api.linkedin.com",
            Kind::Zalo => "https://openapi.zalo.me",
            Kind::X => "https://api.x.com",
            Kind::YouTube => "https://youtube.googleapis.com",
            Kind::TikTok => "https://open.tiktokapis.com",
            _ => unreachable!(),
        };
        #[cfg(feature = "test-support")]
        let base = cfg.publishing_mock_base.as_deref().unwrap_or(base);
        Self {
            kind,
            http,
            cfg: cfg.clone(),
            config: config.clone(),
            token,
            base: base.into(),
        }
    }

    fn post(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.post(&format!("{}{path}", self.base))
    }

    // Zalo and TikTok also report failures inside successful HTTP responses.
    async fn call(
        &self,
        rb: reqwest::RequestBuilder,
        write: bool,
    ) -> Result<(Raw, Value), ChannelError> {
        let rb = if self.kind == Kind::Zalo {
            rb.header("access_token", &self.token)
        } else {
            rb.bearer_auth(&self.token)
        };
        let raw = self.http.send(rb, &[&self.token]).await.map_err(|mut e| {
            e.outcome_unknown &= write;
            e
        })?;
        let data = raw.json().unwrap_or_default();
        let zalo = data["error"].as_i64();
        let tik = data["error"]["code"].as_str();
        let rejected = match self.kind {
            Kind::Zalo => zalo.is_some_and(|c| c != 0),
            Kind::TikTok => tik.is_some_and(|c| c != "ok"),
            _ => false,
        };
        if !raw.is_success() || rejected {
            let rate = raw.status == 429
                || (self.kind == Kind::Zalo && zalo == Some(-32))
                || tik == Some("rate_limit_exceeded");
            let auth = raw.status == 401
                || (self.kind == Kind::Zalo && matches!(zalo, Some(-216 | -124)))
                || matches!(tik, Some("access_token_invalid" | "scope_not_authorized"));
            return Err(ChannelError {
                status: Some(if rate { 429 } else { raw.status }),
                credentials_invalid: auth,
                retry_after: raw.retry_after(),
                outcome_unknown: write && (raw.status >= 500 || raw.status == 408),
                ..ChannelError::new("platform rejected the request")
            });
        }
        if (self.kind == Kind::Zalo && zalo.is_none())
            || (self.kind == Kind::TikTok && tik.is_none())
        {
            return Err(if write { ambiguous() } else { malformed() });
        }
        Ok((raw, data))
    }

    async fn creator(&self) -> Result<Value, ChannelError> {
        let (_, body) = self
            .call(
                self.post("/v2/post/publish/creator_info/query/")
                    .json(&json!({})),
                false,
            )
            .await?;
        let data = &body["data"];
        if !data["privacy_level_options"]
            .as_array()
            .is_some_and(|a| a.contains(&self.config["privacy"]))
        {
            return Err(ChannelError::new(
                "creator does not allow the selected privacy level",
            ));
        }
        Ok(data.clone())
    }

    async fn tiktok(&self, text: &str, url: &str) -> Result<String, ChannelError> {
        self.creator().await?;
        let init = json!({
            "post_info":{"title":text,"privacy_level":self.config["privacy"],"disable_comment":true,"disable_duet":true,"disable_stitch":true},
            "source_info":{"source":"PULL_FROM_URL","video_url":url}
        });
        let (_, body) = self
            .call(self.post("/v2/post/publish/video/init/").json(&init), true)
            .await?;
        let id = body["data"]["publish_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(ambiguous)?;
        // Once accepted, a failed poll must never trigger another blind init.
        for _ in 0..20 {
            tokio::time::sleep(self.cfg.media_poll_interval).await;
            let (_, poll) = self
                .call(
                    self.post("/v2/post/publish/status/fetch/")
                        .json(&json!({"publish_id":id})),
                    false,
                )
                .await
                .map_err(|_| ambiguous())?;
            match poll["data"]["status"].as_str() {
                Some("PUBLISH_COMPLETE") => return Ok(id.into()),
                Some("FAILED") => return Err(ChannelError::new("TikTok processing failed")),
                Some("PROCESSING_DOWNLOAD" | "PROCESSING_UPLOAD") => continue,
                _ => return Err(ambiguous()),
            }
        }
        Err(ambiguous())
    }

    async fn youtube(&self, title: &str, text: &str, url: &str) -> Result<String, ChannelError> {
        // No bearer token on the media origin. Redirects are disabled by Http.
        let failed = || ChannelError {
            transport: Some(Transport::NoAnswer),
            ..ChannelError::new("video download failed")
        };
        let mut video = self.http.get(url).send().await.map_err(|_| failed())?;
        if video.status() != reqwest::StatusCode::OK {
            return Err(ChannelError {
                status: Some(video.status().as_u16()),
                ..ChannelError::new("video source unavailable")
            });
        }
        let mime = video
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .filter(|m| m.starts_with("video/"))
            .ok_or_else(|| ChannelError::new("expected a video content type"))?;
        let boundary = uuid::Uuid::new_v4().simple();
        let meta = json!({"snippet":{"title":title,"description":text},"status":{"privacyStatus":self.config["privacy"]}});
        let mut body = format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: {mime}\r\n\r\n").into_bytes();
        let start = body.len();
        while let Some(chunk) = video.chunk().await.map_err(|_| failed())? {
            if body.len() - start + chunk.len() > self.cfg.max_media_bytes {
                return Err(ChannelError::new("video exceeds media limit"));
            }
            body.extend_from_slice(&chunk);
        }
        if body.len() == start {
            return Err(failed());
        }
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let (_, data) = self
            .call(
                self.post("/upload/youtube/v3/videos?uploadType=multipart&part=snippet,status")
                    .header(
                        "content-type",
                        format!("multipart/related; boundary={boundary}"),
                    )
                    .body(body),
                true,
            )
            .await?;
        data["id"].as_str().map(String::from).ok_or_else(ambiguous)
    }
}

#[async_trait]
impl Channel for Publisher {
    fn kind(&self) -> Kind {
        self.kind
    }
    fn capabilities(&self) -> Capabilities {
        capabilities(self.kind)
    }
    async fn validate_credentials(&self) -> Result<AccountInfo, ChannelError> {
        let (path, field) = match self.kind {
            Kind::LinkedIn => ("/v2/userinfo", "/sub"),
            Kind::X => ("/2/users/me", "/data/username"),
            Kind::Zalo => ("/v2.0/oa/getoa", "/data/name"),
            Kind::YouTube => (
                "/youtube/v3/channels?part=snippet&mine=true",
                "/items/0/snippet/title",
            ),
            Kind::TikTok => ("", "/creator_username"),
            _ => unreachable!(),
        };
        let data = if self.kind == Kind::TikTok {
            self.creator().await?
        } else {
            self.call(self.http.get(&format!("{}{path}", self.base)), false)
                .await?
                .1
        };
        let name = data
            .pointer(field)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(malformed)?;
        if self.kind == Kind::LinkedIn && self.config["author"] != format!("urn:li:person:{name}") {
            return Err(ChannelError::new(
                "LinkedIn author does not match token owner",
            ));
        }
        Ok(AccountInfo {
            display_name: name.into(),
            ..Default::default()
        })
    }

    async fn publish(&self, r: &PublishRequest) -> Result<Published, ChannelError> {
        validate_media(self.kind, &r.media, &self.cfg).map_err(ChannelError::new)?;
        let text = match &r.link {
            Some(l) if r.text.is_empty() => l.clone(),
            Some(l) => format!("{}\n\n{l}", r.text),
            None => r.text.clone(),
        };
        let caps = self.capabilities();
        if r.media.len() > caps.max_media
            || (caps.length)(&text) > caps.max_caption
            || (text.trim().is_empty() && r.media.is_empty())
        {
            return Err(ChannelError::new("invalid post for channel"));
        }
        let external_id = match self.kind {
            Kind::LinkedIn => {
                let body = json!({
                    "author": self.config["author"], "commentary": commentary(&text), "visibility":"PUBLIC",
                    "distribution":{"feedDistribution":"MAIN_FEED","targetEntities":[],"thirdPartyDistributionChannels":[]},
                    "lifecycleState":"PUBLISHED", "isReshareDisabledByAuthor":false
                });
                let request = self
                    .post("/rest/posts")
                    .header("LinkedIn-Version", "202606")
                    .header("X-Restli-Protocol-Version", "2.0.0")
                    .json(&body);
                let (raw, _) = self.call(request, true).await?;
                raw.headers
                    .get("x-restli-id")
                    .and_then(|h| h.to_str().ok())
                    .ok_or_else(ambiguous)?
                    .to_string()
            }
            Kind::X | Kind::Zalo => {
                let (path, body, key) = if self.kind == Kind::X {
                    ("/2/tweets", json!({"text":text}), "id")
                } else {
                    (
                        "/v3.0/oa/message/cs",
                        json!({"recipient":{"user_id":self.config["user_id"]},"message":{"text":text}}),
                        "message_id",
                    )
                };
                let (_, data) = self.call(self.post(path).json(&body), true).await?;
                data["data"][key].as_str().ok_or_else(ambiguous)?.into()
            }
            Kind::YouTube => {
                let title = r
                    .text
                    .trim()
                    .lines()
                    .next()
                    .ok_or_else(|| ChannelError::new("missing video title"))?;
                self.youtube(
                    &title.chars().take(100).collect::<String>(),
                    &text,
                    &r.media[0].url,
                )
                .await?
            }
            Kind::TikTok => self.tiktok(&text, &r.media[0].url).await?,
            _ => unreachable!(),
        };
        if external_id.trim().is_empty() {
            return Err(ambiguous());
        }
        Ok(Published {
            external_id,
            url: None,
        })
    }

    fn classify_error(&self, e: &ChannelError) -> ErrorClass {
        match e.status {
            Some(429) => ErrorClass::RateLimited {
                retry_after: e.retry_after,
            },
            Some(408 | 500..=599) => ErrorClass::Retryable,
            _ if e.transport.is_some() || e.outcome_unknown => ErrorClass::Retryable,
            _ => ErrorClass::Permanent,
        }
    }
}
