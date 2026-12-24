//! AI providers: connecting them, their models and prices, and one chat
//! format for all of them.
//!
//! A person who administers Contentera connects a provider with a key. The
//! key is stored sealed together with the address it was given for, and goes
//! nowhere else. The browser and agents never see it: they talk to
//! `/agent/model`, in the Messages format, whoever answers.

pub mod keys;
mod models;
mod net;
mod price;
mod relay;
mod reply;
mod request;
mod sign_in;

use std::{collections::HashMap, sync::Arc};

use reqwest::{Client, RequestBuilder, StatusCode, Url, header::HeaderValue};
use serde_json::{Value, json};

pub use keys::{KeyStore, SealedKeys};
pub use models::{Found, choose};
pub use price::{Price, dollars, micros};
pub use relay::{Meter, relay, this_month};
pub use request::Turn;
pub use sign_in::{Account, Back, returns_to, start};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    Anthropic,
    OpenAi,
    /// OpenAI, paid by the ChatGPT plan of the person who signed in.
    ChatGpt,
    Google,
    OpenRouter,
    Ollama,
    Custom,
}

/// The format that a provider speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// `/messages` of Anthropic.
    Messages,
    /// `/responses` of OpenAI.
    Responses,
    /// `/chat/completions`, which most platforms copy from OpenAI.
    Chat,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Messages => "messages",
            Protocol::Responses => "responses",
            Protocol::Chat => "chat",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Protocol::Messages, Protocol::Responses, Protocol::Chat]
            .into_iter()
            .find(|p| p.as_str() == s)
    }
}

impl Provider {
    pub const ALL: [Provider; 7] = [
        Provider::Anthropic,
        Provider::OpenAi,
        Provider::ChatGpt,
        Provider::Google,
        Provider::OpenRouter,
        Provider::Ollama,
        Provider::Custom,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::OpenAi => "openai",
            Provider::ChatGpt => "chatgpt",
            Provider::Google => "google",
            Provider::OpenRouter => "openrouter",
            Provider::Ollama => "ollama",
            Provider::Custom => "custom",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == s)
    }

    pub fn name(self) -> &'static str {
        match self {
            Provider::Anthropic => "Claude",
            Provider::OpenAi => "OpenAI",
            Provider::ChatGpt => "ChatGPT",
            Provider::Google => "Google Gemini",
            Provider::OpenRouter => "OpenRouter",
            Provider::Ollama => "Ollama",
            Provider::Custom => "Another platform",
        }
    }

    pub fn protocol(self) -> Protocol {
        match self {
            Provider::Anthropic | Provider::Ollama => Protocol::Messages,
            Provider::OpenAi | Provider::ChatGpt => Protocol::Responses,
            Provider::Google | Provider::OpenRouter | Provider::Custom => Protocol::Chat,
        }
    }

    /// Where it is, when everybody finds it at the same place.
    fn address(self) -> Option<&'static str> {
        match self {
            Provider::Anthropic => Some("https://api.anthropic.com/v1"),
            Provider::OpenAi | Provider::ChatGpt => Some("https://api.openai.com/v1"),
            Provider::Google => Some("https://generativelanguage.googleapis.com/v1beta/openai"),
            Provider::OpenRouter => Some("https://openrouter.ai/api/v1"),
            Provider::Ollama | Provider::Custom => None,
        }
    }
}

/// Where Ollama listens: on this machine, or on the one that runs our container.
const OLLAMA: [&str; 2] = [
    "http://127.0.0.1:11434/v1",
    "http://host.docker.internal:11434/v1",
];

/// Whose key it is, by how it starts: the provider, and for a platform its
/// name and address.
pub fn recognize(key: &str) -> Option<(Provider, Option<(&'static str, &'static str)>)> {
    let key = key.trim();
    let starts = |s: &str| key.starts_with(s);
    Some(match () {
        _ if starts("sk-ant-") => (Provider::Anthropic, None),
        _ if starts("sk-or-") => (Provider::OpenRouter, None),
        _ if starts("AIza") => (Provider::Google, None),
        _ if starts("gsk_") => (
            Provider::Custom,
            Some(("Groq", "https://api.groq.com/openai/v1")),
        ),
        _ if starts("xai-") => (Provider::Custom, Some(("xAI", "https://api.x.ai/v1"))),
        _ if starts("sk-proj-") || starts("sk-svcacct-") => (Provider::OpenAi, None),
        _ => return None,
    })
}

/// Why a provider could not be used.
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    KeyRefused,
    /// The person has to sign in again.
    SignedOut,
    /// The plan of the person has nothing left for now.
    PlanUsed,
    Unreachable,
    /// The address may not be used.
    Address(&'static str),
    /// Something answers there, but not like an AI.
    NotAnAi,
    /// Too many requests, or overloaded.
    Busy,
    /// In the provider's own words.
    Said(String),
}

impl Trouble {
    /// What is remembered about a connection. The rest passes.
    pub fn lasting(&self) -> Option<&'static str> {
        match self {
            Trouble::KeyRefused | Trouble::SignedOut => Some("key_refused"),
            Trouble::Unreachable => Some("unreachable"),
            Trouble::Address(_) | Trouble::NotAnAi => Some("not_found"),
            Trouble::Busy | Trouble::PlanUsed | Trouble::Said(_) => None,
        }
    }
}

/// Tokens of one request.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Used {
    /// Input that was not in the provider's cache.
    pub fresh: i64,
    pub cached: i64,
    /// Input that was put into the cache.
    pub cache_write: i64,
    pub output: i64,
}

impl Used {
    /// The whole input.
    pub fn input(&self) -> i64 {
        self.fresh + self.cached + self.cache_write
    }
}

/// A provider with its key, ready to be called.
pub struct Target {
    pub provider: Provider,
    pub protocol: Protocol,
    pub address: Url,
    pub key: Option<String>,
}

/// How the server deals with AI providers (`CONTENTERA_AI_*`).
#[derive(Clone, Default)]
pub struct AiOptions {
    /// Where keys are kept. `None`: only services without a key can be
    /// connected.
    pub keys: Option<Arc<dyn KeyStore>>,
    /// Other addresses for providers, for tests.
    pub addresses: HashMap<Provider, String>,
    /// Another address for the sign-in of OpenAI, for tests.
    pub accounts: Option<String>,
}

impl std::fmt::Debug for AiOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiOptions")
            .field("keys", &self.keys.is_some())
            .finish()
    }
}

impl AiOptions {
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> contentera_core::Result<Self> {
        let keys: Option<Arc<dyn KeyStore>> =
            match get("CONTENTERA_AI_SECRET_KEY").filter(|s| !s.trim().is_empty()) {
                Some(key) => Some(Arc::new(SealedKeys::new(&key).map_err(|e| {
                    contentera_core::Error::Config(format!("CONTENTERA_AI_SECRET_KEY {e}"))
                })?)),
                None => None,
            };
        Ok(AiOptions {
            keys,
            ..Default::default()
        })
    }
}

/// Calls providers.
pub struct Ai {
    pub options: AiOptions,
    /// For providers at a known address.
    known: Client,
}

impl Ai {
    pub fn new(options: AiOptions) -> Self {
        Ai {
            options,
            known: net::known(),
        }
    }

    /// The addresses to try for a new connection, in this order.
    pub fn addresses(&self, provider: Provider, typed: Option<&str>) -> Result<Vec<Url>, Trouble> {
        let set = self.options.addresses.get(&provider).map(String::as_str);
        if let Some(fixed) = provider.address() {
            return Ok(vec![net::parse(set.unwrap_or(fixed))?]);
        }
        let Some(typed) = typed.filter(|t| !t.trim().is_empty()).or(set) else {
            return match provider {
                Provider::Ollama => OLLAMA.iter().map(|a| net::parse(a)).collect(),
                _ => Err(Trouble::Address("type the address of the platform")),
            };
        };
        let typed = net::parse(typed)?;
        let mut versioned = typed.clone();
        versioned.set_path(&format!("{}/v1", typed.path().trim_end_matches('/')));
        Ok(vec![typed, versioned])
    }

    async fn client(&self, to: &Target) -> Result<Client, Trouble> {
        if to.provider.address().is_some() {
            Ok(self.known.clone())
        } else {
            net::checked(&to.address).await
        }
    }

    async fn request(
        &self,
        to: &Target,
        path: &str,
        body: Option<&Value>,
    ) -> Result<RequestBuilder, Trouble> {
        let url = format!("{}/{path}", to.address.as_str().trim_end_matches('/'));
        let client = self.client(to).await?;
        let mut request = match body {
            Some(body) => client.post(url).json(body),
            None => client.get(url),
        };
        if to.protocol == Protocol::Messages {
            request = request.header("anthropic-version", "2023-06-01");
        }
        if let Some(key) = &to.key {
            let secret = |text: String| {
                let mut v = HeaderValue::try_from(text).map_err(|_| Trouble::KeyRefused)?;
                v.set_sensitive(true);
                Ok(v)
            };
            // A platform that follows Claude's format can want either.
            if to.protocol == Protocol::Messages {
                request = request.header("x-api-key", secret(key.clone())?);
            }
            if to.provider != Provider::Anthropic {
                request = request.header("authorization", secret(format!("Bearer {key}"))?);
            }
        }
        Ok(request)
    }

    /// Send, and turn a refusal into its reason.
    async fn send(request: RequestBuilder) -> Result<reqwest::Response, Trouble> {
        let response = request.send().await.map_err(|e| {
            tracing::info!(error = %e.without_url(), "an AI provider could not be reached");
            Trouble::Unreachable
        })?;
        if response.status().is_success() {
            return Ok(response);
        }
        let status = response.status();
        let body = short(response).await;
        let said = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
        // Google wraps the error in a list.
        let error = if said.is_array() {
            &said[0]["error"]
        } else {
            &said["error"]
        };
        let message = error["message"].as_str().or(error.as_str());
        let message = message.or(said["detail"].as_str()).unwrap_or("");
        Err(refusal(status, error["code"].as_str(), message))
    }

    async fn json(request: RequestBuilder) -> Result<Value, Trouble> {
        const LARGEST: usize = 32 * 1024 * 1024;
        let mut response = Self::send(request.timeout(std::time::Duration::from_secs(20))).await?;
        let mut body = Vec::new();
        while let Some(part) = response.chunk().await.map_err(|_| Trouble::Unreachable)? {
            body.extend_from_slice(&part);
            if body.len() > LARGEST {
                return Err(Trouble::NotAnAi);
            }
        }
        serde_json::from_slice(&body).map_err(|_| Trouble::NotAnAi)
    }

    /// Start an answer. `max_output` is what the model can write.
    pub async fn ask(
        &self,
        to: &Target,
        turn: &Turn,
        model: &str,
        max_output: Option<i64>,
    ) -> Result<reqwest::Response, Trouble> {
        const LONGEST_REPLY: i64 = 32_000;
        const LONGEST_LOCAL_REPLY: i64 = 4096;
        let mut body = turn.body(to.protocol, model);
        body["stream"] = json!(true);
        let path = match to.protocol {
            Protocol::Messages => {
                let longest = if to.provider == Provider::Ollama {
                    LONGEST_LOCAL_REPLY
                } else {
                    LONGEST_REPLY
                };
                body["max_tokens"] = json!(max_output.unwrap_or(longest).clamp(1, longest));
                if to.provider == Provider::Anthropic {
                    // The next step of the same conversation starts with all of this.
                    body["cache_control"] = json!({ "type": "ephemeral" });
                }
                "messages"
            }
            Protocol::Chat => {
                body["stream_options"] = json!({ "include_usage": true });
                "chat/completions"
            }
            Protocol::Responses => {
                body["store"] = json!(false);
                body["include"] = json!(["reasoning.encrypted_content"]);
                "responses"
            }
        };
        Self::send(self.request(to, path, Some(&body)).await?).await
    }

    /// Whether the provider can count the input of a request.
    pub fn counts(provider: Provider) -> bool {
        matches!(provider, Provider::Anthropic | Provider::OpenAi)
    }

    pub async fn count(&self, to: &Target, turn: &Turn, model: &str) -> Result<i64, Trouble> {
        let path = match to.protocol {
            Protocol::Messages => "messages/count_tokens",
            _ => "responses/input_tokens",
        };
        let body = turn.body(to.protocol, model);
        let answer = Self::json(self.request(to, path, Some(&body)).await?).await?;
        answer["input_tokens"].as_i64().ok_or(Trouble::NotAnAi)
    }
}

/// What OpenAI says when a ChatGPT plan has nothing left.
const PLAN_USED: &str = "subscription_sharing_usage_limit_exceeded";
pub const PLAN_USED_TEXT: &str =
    "your ChatGPT plan has reached its limit; see Usage in the ChatGPT settings";

/// The start of a body.
async fn short(mut response: reqwest::Response) -> Vec<u8> {
    let mut body = Vec::new();
    while let Ok(Some(part)) = response.chunk().await {
        body.extend_from_slice(&part);
        if body.len() > 16 * 1024 {
            break;
        }
    }
    body
}

fn refusal(status: StatusCode, code: Option<&str>, message: &str) -> Trouble {
    let bad_key = message.contains("API key not valid") || message.contains("API Key not found");
    match status.as_u16() {
        429 if code == Some(PLAN_USED) => Trouble::PlanUsed,
        401 => Trouble::KeyRefused,
        400 if bad_key => Trouble::KeyRefused,
        404 if message.is_empty() => Trouble::NotAnAi,
        300..=399 | 405 => Trouble::NotAnAi,
        // Out of credit is not the same as too fast.
        429 if code == Some("insufficient_quota") => Trouble::Said(brief(message)),
        429 | 503 | 529 => Trouble::Busy,
        _ if message.is_empty() => Trouble::Said(format!("error {}", status.as_u16())),
        _ => Trouble::Said(brief(message)),
    }
}

fn brief(message: &str) -> String {
    let mut text: String = message.chars().take(300).collect();
    if text.len() < message.len() {
        text.push('…');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_recognized() {
        let who = |k| recognize(k).map(|(p, _)| p);
        assert_eq!(who(" sk-ant-api03-x"), Some(Provider::Anthropic));
        assert_eq!(who("sk-or-v1-x"), Some(Provider::OpenRouter));
        assert_eq!(who("sk-proj-x"), Some(Provider::OpenAi));
        assert_eq!(who("AIzaSyX"), Some(Provider::Google));
        // OpenAI once used it alone, and so do others.
        assert_eq!(who("sk-1234"), None);
        assert_eq!(recognize("gsk_x").unwrap().1.unwrap().0, "Groq");
    }

    #[test]
    fn refusals() {
        let of =
            |status, code, message| refusal(StatusCode::from_u16(status).unwrap(), code, message);
        assert_eq!(of(401, None, "nope"), Trouble::KeyRefused);
        assert_eq!(
            of(400, None, "API key not valid. Please pass a valid API key."),
            Trouble::KeyRefused
        );
        assert_eq!(of(429, None, "slow down"), Trouble::Busy);
        assert_eq!(
            of(429, Some("insufficient_quota"), "no credit"),
            Trouble::Said("no credit".into())
        );
        assert_eq!(of(302, None, ""), Trouble::NotAnAi);
    }
}
