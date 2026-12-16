//! The registry: collects providers, derives and caches each caller's
//! catalogue, searches it, and runs capabilities the same way every time.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use contentera_auth::Accountability;
use contentera_schema::SchemaSnapshot;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    CallerView, CapabilityName, CapabilityProvider, CapabilitySpec, Effect, Host, InvokeCx,
    Outcome, ToolError,
    shape::{self, Limits},
    validate,
};

/// Most cached catalogues before the cache is emptied.
const MAX_CACHED: usize = 512;

/// One caller's view of every capability.
pub struct Catalogue {
    /// The schema version it was derived from.
    pub version: i64,
    pub snapshot: Arc<SchemaSnapshot>,
    specs: Vec<(usize, CapabilitySpec)>,
    by_name: HashMap<String, usize>,
}

impl Catalogue {
    pub fn specs(&self) -> impl Iterator<Item = &CapabilitySpec> {
        self.specs.iter().map(|(_, s)| s)
    }

    pub fn get(&self, name: &str) -> Option<&CapabilitySpec> {
        self.by_name.get(name).map(|&i| &self.specs[i].1)
    }

    pub fn len(&self) -> usize {
        self.specs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.specs.is_empty()
    }

    fn provider_of(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).map(|&i| self.specs[i].0)
    }
}

/// Filters of [`CapabilityRegistry::find`].
#[derive(Debug, Clone, Default)]
pub struct Filters {
    pub domain: Option<String>,
    pub effect: Option<Effect>,
    pub collection: Option<String>,
    /// Most hits (default 20).
    pub limit: Option<usize>,
}

/// One search hit.
#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub name: String,
    pub title: String,
    pub summary: String,
    pub effect: Effect,
    /// A call proposes a change set, which may wait for a person.
    pub may_need_approval: bool,
}

/// Everything that decides what one caller sees.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    schema: i64,
    policy: u64,
    anonymous: bool,
    admin: bool,
    role: Option<Uuid>,
    cap_role: Option<Uuid>,
    agent: bool,
}

impl CacheKey {
    fn of(who: &Accountability, schema: i64, policy: u64) -> Self {
        CacheKey {
            schema,
            policy,
            anonymous: who.is_anonymous(),
            admin: who.is_effective_admin(),
            role: who.role_id,
            cap_role: who.agent_cap.as_ref().and_then(|c| c.cap_role_id),
            agent: who.is_agent(),
        }
    }
}

pub struct CapabilityRegistry {
    host: Arc<dyn Host>,
    providers: Vec<Arc<dyn CapabilityProvider>>,
    limits: Limits,
    cache: Mutex<HashMap<CacheKey, Arc<Catalogue>>>,
}

impl CapabilityRegistry {
    pub fn new(host: Arc<dyn Host>, limits: Limits) -> Self {
        CapabilityRegistry {
            host,
            providers: Vec::new(),
            limits,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// The registry with the core providers.
    pub fn with_core(host: Arc<dyn Host>, limits: Limits) -> Self {
        Self::new(host, limits)
            .with_provider(Arc::new(crate::providers::SchemaProvider))
            .with_provider(Arc::new(crate::providers::ItemsProvider))
            .with_provider(Arc::new(crate::providers::ChangeSetsProvider))
    }

    pub fn with_provider(mut self, p: Arc<dyn CapabilityProvider>) -> Self {
        self.providers.push(p);
        self
    }

    pub fn host(&self) -> &Arc<dyn Host> {
        &self.host
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// The caller's catalogue (cached per schema version, policy version and
    /// role).
    pub fn catalogue(&self, who: &Accountability) -> Arc<Catalogue> {
        let snap = self.host.snapshot();
        let key = CacheKey::of(who, snap.version, self.host.policy_version());
        if let Some(c) = self.cache.lock().expect("catalogue cache").get(&key) {
            return c.clone();
        }
        let view = CallerView { who };
        let mut specs = Vec::new();
        let mut by_name = HashMap::new();
        for (pi, p) in self.providers.iter().enumerate() {
            for spec in p.capabilities(&snap) {
                debug_assert_eq!(spec.name.domain(), p.domain(), "{}", spec.name);
                let Some(spec) = p.tailor(&spec, &view) else {
                    continue;
                };
                if by_name.contains_key(spec.name.as_str()) {
                    tracing::warn!(capability = %spec.name, "duplicate capability ignored");
                    continue;
                }
                by_name.insert(spec.name.as_str().to_string(), specs.len());
                specs.push((pi, spec));
            }
        }
        let cat = Arc::new(Catalogue {
            version: snap.version,
            snapshot: snap,
            specs,
            by_name,
        });
        let mut cache = self.cache.lock().expect("catalogue cache");
        cache.retain(|k, _| k.schema == key.schema && k.policy == key.policy);
        if cache.len() >= MAX_CACHED {
            cache.clear();
        }
        cache.insert(key, cat.clone());
        cat
    }

    /// Keyword search over the caller's catalogue: name, title, tags and
    /// description, best first. An empty query lists everything (by name).
    pub fn find(&self, who: &Accountability, query: &str, f: &Filters) -> Vec<Hit> {
        let cat = self.catalogue(who);
        let words = tokens(query);
        let mut scored: Vec<(u32, &CapabilitySpec)> = cat
            .specs()
            .filter(|s| f.domain.as_deref().is_none_or(|d| s.name.domain() == d))
            .filter(|s| f.effect.is_none_or(|e| s.effect == e))
            .filter(|s| {
                f.collection
                    .as_deref()
                    .is_none_or(|c| s.collection.as_deref() == Some(c))
            })
            .filter_map(|s| {
                let score = score(s, &words);
                (words.is_empty() || score > 0).then_some((score, s))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        scored
            .into_iter()
            .take(f.limit.unwrap_or(20))
            .map(|(_, s)| Hit {
                name: s.name.to_string(),
                title: s.title.clone(),
                summary: s.summary().to_string(),
                effect: s.effect,
                may_need_approval: s.effect == Effect::Propose,
            })
            .collect()
    }

    /// Run a capability by name, for `who`: look it up in the caller's
    /// catalogue (unknown and hidden give the same `not_found`), check the
    /// arguments against its input schema, count the call (`before_tool`),
    /// run the provider, hand a proposal to the change set service, and
    /// shape the result with the size limits.
    pub async fn invoke(
        &self,
        who: &Accountability,
        name: &str,
        args: Value,
    ) -> Result<Value, ToolError> {
        let cat = self.catalogue(who);
        let unknown = || ToolError::not_found(format!("unknown capability '{name}'"));
        let (spec, provider) = match (cat.get(name), cat.provider_of(name)) {
            (Some(s), Some(p)) => (s, &self.providers[p]),
            _ => return Err(unknown()),
        };
        let args = if args.is_null() { json!({}) } else { args };
        validate::check(&spec.input_schema, &args).map_err(|e| {
            ToolError::invalid_arguments(format!("invalid arguments for {name}: {e}"))
        })?;
        self.host.before_tool(who, name).await?;
        let cx = InvokeCx {
            who,
            snapshot: cat.snapshot.clone(),
            reads: self.host.as_ref(),
            limits: self.limits,
        };
        let cap = CapabilityName::parse(name)?;
        match provider.invoke(&cx, &cap, args).await? {
            Outcome::Data(v) => Ok(shape::limit(v, self.limits)),
            Outcome::Propose { title, reason, ops } => {
                if spec.effect != Effect::Propose {
                    return Err(ToolError::internal(format!(
                        "{name} is declared read-only but proposed changes"
                    )));
                }
                let v = self.host.propose(who, title, reason, ops).await?;
                Ok(shape::limit(v, self.limits))
            }
        }
    }
}

fn tokens(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn score(s: &CapabilitySpec, words: &[String]) -> u32 {
    let name = tokens(s.name.as_str());
    let title = tokens(&s.title);
    let desc = s.description.to_lowercase();
    words
        .iter()
        .map(|w| {
            let mut n = 0;
            if name.contains(w) {
                n += 5;
            }
            if title.contains(w) {
                n += 3;
            }
            if s.tags.iter().any(|t| t == w) {
                n += 2;
            }
            if desc.contains(w.as_str()) {
                n += 1;
            }
            n
        })
        .sum()
}
