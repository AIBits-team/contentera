//! What a model costs. The list comes from LiteLLM (see `prices.LICENSE`) and
//! is refreshed with `crates/scripts/ai-prices.py`.

use std::{collections::HashMap, sync::LazyLock};

use serde::{Deserialize, Serialize};

use super::Used;

/// US dollars for one million tokens, as decimal text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub input: String,
    #[serde(default)]
    pub cached_input: Option<String>,
    /// Writing the input to the provider's cache.
    #[serde(default)]
    pub cache_write: Option<String>,
    pub output: String,
    /// The price of the whole request when its input is larger.
    #[serde(default)]
    pub above: Option<Box<Above>>,
    /// `provider`, `price_list` or `manual`.
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub as_of: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Above {
    pub input_tokens: i64,
    pub input: String,
    #[serde(default)]
    pub cached_input: Option<String>,
    #[serde(default)]
    pub cache_write: Option<String>,
    pub output: String,
}

/// Millionths of a dollar. `None`: not an amount we accept.
pub fn micros(amount: &str) -> Option<i64> {
    let (whole, part) = amount.trim().split_once('.').unwrap_or((amount.trim(), ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || whole.len() > 6 || part.len() > 6 || !digits(whole) || !digits(part) {
        return None;
    }
    format!("{whole}{part:0<6}").parse().ok()
}

/// Billionths of a dollar as decimal text, with at least two decimals.
pub fn dollars(nanos: i64) -> String {
    let text = format!("{}.{:09}", nanos / 1_000_000_000, nanos % 1_000_000_000);
    let keep = text.trim_end_matches('0').len();
    let cents = text.find('.').map_or(0, |dot| dot + 3);
    text[..keep.max(cents)].to_string()
}

impl Price {
    /// Billionths of a dollar.
    pub fn cost(&self, used: &Used) -> i64 {
        let (input, cached, write, output) = match &self.above {
            Some(a) if used.input() > a.input_tokens => {
                (&a.input, &a.cached_input, &a.cache_write, &a.output)
            }
            _ => (
                &self.input,
                &self.cached_input,
                &self.cache_write,
                &self.output,
            ),
        };
        let part = |tokens: i64, price: &str| {
            i128::from(tokens.max(0)) * i128::from(micros(price).unwrap_or(0))
        };
        let millionths_of_micros = part(used.fresh, input)
            + part(used.cached, cached.as_ref().unwrap_or(input))
            + part(used.cache_write, write.as_ref().unwrap_or(input))
            + part(used.output, output);
        i64::try_from((millionths_of_micros + 500) / 1000).unwrap_or(i64::MAX)
    }
}

/// What the list knows about a model.
#[derive(Debug, Deserialize)]
pub struct Listed {
    #[serde(flatten)]
    price: Price,
    pub context_tokens: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub tools: bool,
}

impl Listed {
    pub fn price(&self) -> Price {
        Price {
            source: "price_list".into(),
            as_of: LIST.as_of.clone(),
            ..self.price.clone()
        }
    }
}

#[derive(Deserialize)]
struct List {
    as_of: String,
    models: HashMap<String, HashMap<String, Listed>>,
}

static LIST: LazyLock<List> = LazyLock::new(|| {
    serde_json::from_str(include_str!("prices.json")).expect("prices.json is made by a script")
});

/// `seller` is a provider, or a platform that the list knows.
pub fn listed(seller: &str, model: &str) -> Option<&'static Listed> {
    let models = LIST.models.get(seller)?;
    models
        .get(model)
        .or_else(|| models.get(undated(model)))
        .or_else(|| models.get(model.strip_suffix("-latest")?))
}

/// `gpt-6-luna` of `gpt-6-luna-2026-11-02`.
pub fn undated(model: &str) -> &str {
    let mut end = model.len();
    let bytes = model.as_bytes();
    while end > 0 && (bytes[end - 1].is_ascii_digit() || bytes[end - 1] == b'-') {
        end -= 1;
    }
    let date = &model[end..];
    let digits = date.bytes().filter(u8::is_ascii_digit).count();
    // The version of the model can stand before the date: `-5-5-20260401`.
    match date
        .char_indices()
        .rev()
        .filter(|(_, c)| c.is_ascii_digit())
        .nth(7)
    {
        Some((start, _)) if digits >= 8 && date[..start].ends_with('-') => {
            &model[..end + start - 1]
        }
        _ => model,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_list_is_usable() {
        for (seller, models) in &LIST.models {
            for (model, m) in models {
                let mut amounts = vec![&m.price.input, &m.price.output];
                amounts.extend(m.price.cached_input.iter().chain(&m.price.cache_write));
                if let Some(a) = &m.price.above {
                    amounts.extend([&a.input, &a.output]);
                    amounts.extend(a.cached_input.iter().chain(&a.cache_write));
                }
                for a in amounts {
                    assert!(micros(a).is_some(), "{seller} {model}: {a}");
                }
            }
        }
    }

    #[test]
    fn a_request_costs_what_the_provider_bills() {
        let used = Used {
            fresh: 1120,
            cached: 4000,
            cache_write: 0,
            output: 640,
        };
        let opus = listed("anthropic", "claude-opus-5-6").unwrap().price();
        assert_eq!(dollars(opus.cost(&used)), "0.01808");

        // One token over the step, and the whole request has the higher price.
        let haiku = listed("anthropic", "claude-haiku-5-5").unwrap().price();
        let long = |fresh| Used {
            fresh,
            ..Used::default()
        };
        assert_eq!(dollars(haiku.cost(&long(100_000))), "0.01");
        assert_eq!(dollars(haiku.cost(&long(100_001))), "0.0500005");
    }

    #[test]
    fn amounts() {
        assert_eq!(micros("4.00"), Some(4_000_000));
        assert_eq!(micros("0.075"), Some(75_000));
        assert_eq!(micros("12"), Some(12_000_000));
        for bad in ["", "-1", "1e3", ".5", "1.0000001", "1,5", "1234567"] {
            assert_eq!(micros(bad), None, "{bad}");
        }
        assert_eq!(dollars(12_400_000_000), "12.40");
        assert_eq!(dollars(0), "0.00");
    }

    #[test]
    fn dates_in_names() {
        assert_eq!(undated("gpt-6-luna-2026-11-02"), "gpt-6-luna");
        assert_eq!(undated("claude-haiku-4-5-20251001"), "claude-haiku-4-5");
        assert_eq!(undated("claude-opus-5-6"), "claude-opus-5-6");
        assert_eq!(undated("gpt-4o"), "gpt-4o");
    }
}
