//! Which models a provider has, and which ones to start with.

use serde_json::Value;

use super::{Ai, Price, Protocol, Provider, Target, Trouble, price::listed};

/// A model that the provider offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub model: String,
    pub name: String,
    pub tools: bool,
    pub context_tokens: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub price: Option<Price>,
    /// Seconds since 1970, or 0.
    created: i64,
}

/// Parts of names of models that do not chat.
const NO_CHAT: [&str; 24] = [
    "embed",
    "tts",
    "whisper",
    "dall-e",
    "image",
    "audio",
    "realtime",
    "moderation",
    "transcribe",
    "sora",
    "babbage",
    "davinci",
    "turbo-instruct",
    "imagen",
    "veo",
    "lyria",
    "aqa",
    "-live",
    "speech",
    "guard",
    "rerank",
    "ocr",
    "robotics",
    "computer-use",
];

/// Under which name the price list knows the seller.
fn seller(to: &Target) -> Option<&'static str> {
    match to.provider {
        Provider::Anthropic => Some("anthropic"),
        Provider::OpenAi | Provider::ChatGpt => Some("openai"),
        Provider::Google => Some("google"),
        Provider::OpenRouter | Provider::Ollama => None,
        Provider::Custom => match to.address.host_str()? {
            "api.groq.com" => Some("groq"),
            "api.x.ai" => Some("xai"),
            "api.mistral.ai" => Some("mistral"),
            "api.deepseek.com" => Some("deepseek"),
            _ => None,
        },
    }
}

/// `GPT-6.2 Sol` of `gpt-6.2-sol`.
fn readable(model: &str) -> String {
    let short = model.rsplit('/').next().unwrap_or(model);
    if let Some(rest) = short.strip_prefix("gpt-") {
        let mut words = rest.split('-');
        let version = words.next().unwrap_or("");
        return std::iter::once(format!("GPT-{version}"))
            .chain(words.map(capital))
            .collect::<Vec<_>>()
            .join(" ");
    }
    if short.starts_with("gemini-") {
        return short.split('-').map(capital).collect::<Vec<_>>().join(" ");
    }
    short.to_string()
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// OpenRouter reports dollars for one token.
fn reported(pricing: &Value) -> Option<Price> {
    let million = |key: &str| {
        let one: f64 = pricing[key].as_str()?.parse().ok()?;
        (0.0..0.9).contains(&one).then(|| {
            let text = format!("{:.6}", one * 1e6);
            let text = text.trim_end_matches('0');
            let dot = text.find('.').unwrap_or(text.len());
            format!("{text:0<width$}", width = dot + 3)
        })
    };
    Some(Price {
        input: million("prompt")?,
        cached_input: million("input_cache_read"),
        cache_write: million("input_cache_write"),
        output: million("completion")?,
        above: None,
        source: "provider".into(),
        as_of: chrono::Utc::now().date_naive().to_string(),
    })
}

fn time(v: &Value) -> i64 {
    v.as_i64().unwrap_or_else(|| {
        let at = v
            .as_str()
            .and_then(|s| s.parse::<chrono::DateTime<chrono::Utc>>().ok());
        at.map_or(0, |at| at.timestamp())
    })
}

fn found(to: &Target, entry: &Value) -> Option<Found> {
    // For ChatGPT it is called a slug, and not every model is for apps.
    if entry["visibility"].as_str().is_some_and(|v| v != "list") {
        return None;
    }
    let id = entry["id"].as_str().or(entry["slug"].as_str())?;
    let model = id.strip_prefix("models/").unwrap_or(id).to_string();
    let known = seller(to).and_then(|s| listed(s, &model));
    let lower = model.to_lowercase();
    // The list has only models that chat.
    if known.is_none() && NO_CHAT.iter().any(|part| lower.contains(part)) {
        return None;
    }
    let number = |fields: &[&str]| {
        let mut values = fields.iter().filter_map(|f| entry[*f].as_i64());
        values.find(|n| *n > 0)
    };
    let price = match to.provider {
        Provider::OpenRouter => reported(&entry["pricing"]),
        // The plan pays.
        Provider::ChatGpt => None,
        _ => known.map(|k| k.price()),
    };
    let tools = match entry["supported_parameters"].as_array() {
        Some(can) => can.iter().any(|p| p == "tools"),
        None => known.is_none_or(|k| k.tools),
    };
    Some(Found {
        name: entry["display_name"]
            .as_str()
            .or(entry["name"].as_str())
            .filter(|n| !n.is_empty() && *n != id)
            .map_or_else(|| readable(&model), str::to_string),
        tools,
        context_tokens: number(&[
            "max_input_tokens",
            "context_length",
            "context_window",
            "max_model_len",
        ])
        .or_else(|| known?.context_tokens),
        max_output_tokens: number(&["max_tokens", "max_output_tokens"])
            .or_else(|| entry["top_provider"]["max_completion_tokens"].as_i64())
            .or_else(|| known?.max_output_tokens),
        price,
        created: time(&entry["created_at"]).max(time(&entry["created"])),
        model,
    })
}

impl Ai {
    /// The models that can chat and use tools come first; the newest too.
    /// Fails when the provider does not accept the key.
    pub async fn models(&self, to: &Target) -> Result<Vec<Found>, Trouble> {
        let mut all = match to.provider {
            Provider::Ollama => self.installed(to).await?,
            _ => self.offered(to).await?,
        };
        all.sort_by(|a, b| {
            (b.tools, b.created)
                .cmp(&(a.tools, a.created))
                .then_with(|| a.model.cmp(&b.model))
        });
        all.dedup_by(|a, b| a.model == b.model);
        Ok(all)
    }

    async fn offered(&self, to: &Target) -> Result<Vec<Found>, Trouble> {
        if to.provider == Provider::OpenRouter {
            // Its list is public and says nothing about the key.
            Self::json(self.request(to, "key", None).await?).await?;
        }
        let mut all = Vec::new();
        let mut path = match to.provider {
            Provider::Anthropic => "models?limit=1000".to_string(),
            _ => "models".to_string(),
        };
        for _ in 0..10 {
            let page = Self::json(self.request(to, &path, None).await?).await?;
            let entries = page["data"].as_array().or(page["models"].as_array());
            let entries = entries.ok_or(Trouble::NotAnAi)?;
            all.extend(entries.iter().filter_map(|e| found(to, e)));
            match (page["has_more"].as_bool(), page["last_id"].as_str()) {
                (Some(true), Some(last)) if to.provider == Provider::Anthropic => {
                    path = format!("models?limit=1000&after_id={last}");
                }
                _ => break,
            }
        }
        Ok(all)
    }

    /// What Ollama has on the machine. Its cloud models are left out: they
    /// would send the content away.
    async fn installed(&self, to: &Target) -> Result<Vec<Found>, Trouble> {
        let mut root = to.address.clone();
        root.set_path("/");
        let to = &Target {
            address: root,
            key: to.key.clone(),
            ..*to
        };
        let tags = Self::json(self.request(to, "api/tags", None).await?).await?;
        let mut all = Vec::new();
        for entry in tags["models"].as_array().ok_or(Trouble::NotAnAi)? {
            let Some(model) = entry["name"].as_str() else {
                continue;
            };
            let ask = serde_json::json!({ "model": model });
            let show = Self::json(self.request(to, "api/show", Some(&ask)).await?).await?;
            let can = |what: &str| {
                let list = show["capabilities"].as_array();
                list.is_some_and(|c| c.iter().any(|v| v == what))
            };
            let away =
                |v: &Value| v.get("remote_host").is_some() || v.get("remote_model").is_some();
            if away(&show) || away(entry) || model.contains("cloud") || !can("completion") {
                continue;
            }
            let info = show["model_info"].as_object();
            all.push(Found {
                model: model.to_string(),
                name: model.trim_end_matches(":latest").to_string(),
                tools: can("tools"),
                context_tokens: info.and_then(|i| {
                    let mut lengths = i.iter().filter(|(k, _)| k.ends_with(".context_length"));
                    lengths.next()?.1.as_i64()
                }),
                max_output_tokens: None,
                price: None,
                created: time(&entry["modified_at"]),
            });
        }
        Ok(all)
    }

    /// Ask a platform which format it speaks. The answer comes with its
    /// address and models.
    pub async fn find_out(
        &self,
        provider: Provider,
        typed: Option<&str>,
        key: Option<&str>,
    ) -> Result<(Target, Vec<Found>), Trouble> {
        let mut first = None;
        for address in self.addresses(provider, typed)? {
            let mut to = Target {
                provider,
                protocol: provider.protocol(),
                address,
                key: key.map(str::to_string),
            };
            match self.models(&to).await {
                Ok(models) => {
                    if provider == Provider::Custom && self.speaks_messages(&to).await {
                        to.protocol = Protocol::Messages;
                    }
                    return Ok((to, models));
                }
                Err(Trouble::KeyRefused) => return Err(Trouble::KeyRefused),
                Err(e) => first = first.or(Some(e)),
            }
        }
        Err(first.unwrap_or(Trouble::Unreachable))
    }

    /// Whether its list of models has the shape of Claude's.
    async fn speaks_messages(&self, to: &Target) -> bool {
        let Ok(request) = self.request(to, "models", None).await else {
            return false;
        };
        let list = Self::json(request).await.unwrap_or(Value::Null);
        list["data"][0]["type"] == "model" && list["data"][0].get("object").is_none()
    }
}

/// The version in a name: `[5, 6]` of `claude-opus-5-6`. Long numbers are dates.
fn version(model: &str) -> Vec<u32> {
    super::price::undated(model)
        .split(|c: char| !c.is_ascii_digit())
        .filter(|n| (1..=2).contains(&n.len()))
        .filter_map(|n| n.parse().ok())
        .collect()
}

/// The models to start with. The first one answers when nobody chose.
pub fn choose(provider: Provider, all: &[Found]) -> Vec<String> {
    /// `(start, end)` of the names of a family.
    type Families = &'static [(&'static str, &'static str)];
    let families: Families = match provider {
        Provider::Anthropic => &[
            ("claude-opus-", ""),
            ("claude-sonnet-", ""),
            ("claude-haiku-", ""),
        ],
        Provider::OpenAi | Provider::ChatGpt => {
            &[("gpt-", "-sol"), ("gpt-", "-astra"), ("gpt-", "-luna")]
        }
        Provider::Google => &[
            ("gemini-", "-flash"),
            ("gemini-", "-pro"),
            ("gemini-", "-flash-lite"),
        ],
        Provider::OpenRouter => &[
            ("anthropic/claude-sonnet-", ""),
            ("openai/gpt-", "-sol"),
            ("google/gemini-", "-flash"),
        ],
        Provider::Ollama | Provider::Custom => &[],
    };
    let usable = || all.iter().filter(|m| m.tools);
    let mut chosen: Vec<String> = Vec::new();
    for (start, end) in families {
        let family = usable().filter(|m| {
            let name = m.model.trim_end_matches("-preview");
            name.starts_with(start) && name.ends_with(end) && !name.contains(':')
        });
        if let Some(newest) = family.max_by_key(|m| (version(&m.model), m.created)) {
            chosen.push(newest.model.clone());
        }
    }
    if chosen.is_empty() {
        chosen = usable().take(3).map(|m| m.model.clone()).collect();
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(names: &[&str]) -> Vec<Found> {
        let of = |n: &&str| Found {
            model: n.to_string(),
            name: n.to_string(),
            tools: true,
            context_tokens: None,
            max_output_tokens: None,
            price: None,
            created: 0,
        };
        names.iter().map(of).collect()
    }

    #[test]
    fn the_newest_of_each_family_is_chosen() {
        let claude = all(&[
            "claude-opus-4-20250514",
            "claude-opus-5-6",
            "claude-opus-5-5",
            "claude-haiku-4-5-20251001",
            "claude-sonnet-5",
        ]);
        assert_eq!(
            choose(Provider::Anthropic, &claude),
            [
                "claude-opus-5-6",
                "claude-sonnet-5",
                "claude-haiku-4-5-20251001"
            ]
        );
        let gpt = all(&["gpt-6.2-sol", "gpt-6.1-sol", "gpt-6.2-sol-cyber", "gpt-4o"]);
        assert_eq!(choose(Provider::OpenAi, &gpt), ["gpt-6.2-sol"]);
        assert_eq!(choose(Provider::OpenAi, &all(&["gpt-4o"])), ["gpt-4o"]);
    }

    #[test]
    fn names_for_people() {
        assert_eq!(readable("gpt-6.2-sol"), "GPT-6.2 Sol");
        assert_eq!(readable("gemini-3.8-flash"), "Gemini 3.8 Flash");
        assert_eq!(readable("openai/gpt-oss-120b"), "GPT-oss 120b");
        assert_eq!(readable("qwen3"), "qwen3");
    }

    #[test]
    fn prices_from_openrouter() {
        let p = reported(&serde_json::json!({ "prompt": "0.000004", "completion": "0.00002", "input_cache_read": "0.0000002" })).unwrap();
        assert_eq!((p.input.as_str(), p.output.as_str()), ("4.00", "20.00"));
        assert_eq!(p.cached_input.as_deref(), Some("0.20"));
        // `-1` stands for a price that depends on the request.
        assert_eq!(
            reported(&serde_json::json!({ "prompt": "-1", "completion": "-1" })),
            None
        );
    }
}
