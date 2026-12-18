//! Contentera component host. No WASI, ambient I/O, database handles or shared guest state.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::LazyLock,
};
use wasmtime::{
    Config, Engine, Store, StoreLimits, StoreLimitsBuilder,
    component::{Component, Linker},
};

wasmtime::component::bindgen!({
    path: "wit",
    world: "plugin",
    imports: { default: trappable },
});

pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_ARTIFACT_BYTES: usize = 16 * 1024 * 1024;
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn artifact_root() -> Option<PathBuf> {
    std::env::var_os("CONTENTERA_PLUGIN_ARTIFACT_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

// Only an operator can provision this directory. A proposal carries a digest,
// never a path. Check the bytes again on every load, including during apply.
fn artifact(dir: Option<&Path>, hash: &str) -> Result<Vec<u8>, Error> {
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(Error::Artifact);
    }
    let path = dir.ok_or(Error::Artifact)?.join(format!("{hash}.wasm"));
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| Error::Artifact)?
        .take(MAX_ARTIFACT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Artifact)?;
    if bytes.len() > MAX_ARTIFACT_BYTES || digest(&bytes) != hash {
        return Err(Error::Artifact);
    }
    Ok(bytes)
}

const MAX_JSON: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    ItemHook,
    FieldValidator,
    Endpoint,
    CapabilityProvider,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub name: String,
    pub component: String,
    pub extensions: Vec<Kind>,
    #[serde(default)]
    pub caller_id: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid plugin name, extension list or base64 component (maximum 512 KiB)")]
    Invalid,
    #[error("plugin artifact unavailable, oversized or digest mismatch")]
    Artifact,
    #[error("incompatible WebAssembly component or unsupported import")]
    Interface,
    #[error("extension not granted")]
    Denied,
    #[error("plugin trapped or exceeded a sandbox limit")]
    Trap,
    #[error("invalid plugin input or result (maximum 64 KiB JSON)")]
    Data,
    #[error("plugin runtime unavailable")]
    Runtime,
}

struct State {
    limits: StoreLimits,
    caller: Option<String>,
}

impl PluginImports for State {
    fn caller_id(&mut self) -> wasmtime::Result<String> {
        self.caller
            .clone()
            .ok_or_else(|| wasmtime::Error::msg("caller_id not granted"))
    }
}

static ENGINE: LazyLock<Result<Engine, Error>> = LazyLock::new(|| {
    let mut cfg = Config::new();
    cfg.consume_fuel(true).wasm_component_model(true);
    Engine::new(&cfg).map_err(|_| Error::Runtime)
});

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

impl Package {
    fn compile(&self, dir: Option<&Path>) -> Result<PluginPre<State>, Error> {
        if !valid_name(&self.name)
            || self.extensions.is_empty()
            || self.extensions.len() > 4
            || self
                .extensions
                .iter()
                .enumerate()
                .any(|(i, k)| self.extensions[..i].contains(k))
            || self.component.len() > MAX_BYTES.div_ceil(3) * 4
        {
            return Err(Error::Invalid);
        }
        let bytes = if let Some(hash) = self.component.strip_prefix("sha256:") {
            artifact(dir, hash)?
        } else {
            let bytes = STANDARD
                .decode(&self.component)
                .map_err(|_| Error::Invalid)?;
            if bytes.len() > MAX_BYTES {
                return Err(Error::Invalid);
            }
            bytes
        };
        let engine = ENGINE.as_ref().map_err(|_| Error::Runtime)?;
        let component = Component::from_binary(engine, &bytes).map_err(|_| Error::Interface)?;
        let mut linker = Linker::<State>::new(engine);
        Plugin::add_to_linker::<_, wasmtime::component::HasSelf<_>>(&mut linker, |s| s)
            .map_err(|_| Error::Runtime)?;
        PluginPre::new(
            linker
                .instantiate_pre(&component)
                .map_err(|_| Error::Interface)?,
        )
        .map_err(|_| Error::Interface)
    }

    /// Type-check imports and exports without running even a start function.
    pub fn validate(&self) -> Result<(), Error> {
        self.compile(artifact_root().as_deref()).map(drop)
    }

    pub fn invoke(&self, kind: Kind, input: &Value, caller: &str) -> Result<Value, Error> {
        self.invoke_in(kind, input, caller, artifact_root().as_deref())
    }

    /// The CLI uses an explicit build directory for offline tests.
    pub fn invoke_in(
        &self,
        kind: Kind,
        input: &Value,
        caller: &str,
        dir: Option<&Path>,
    ) -> Result<Value, Error> {
        if !self.extensions.contains(&kind) {
            return Err(Error::Denied);
        }
        let text = serde_json::to_string(input).map_err(|_| Error::Data)?;
        if text.len() > MAX_JSON {
            return Err(Error::Data);
        }
        let pre = self.compile(dir)?;
        // Large guest runtimes require explicit operator provisioning.
        let external = self.component.starts_with("sha256:");
        let limits = StoreLimitsBuilder::new()
            .memory_size(if external {
                32 * 1024 * 1024
            } else {
                8 * 1024 * 1024
            })
            .memories(1)
            .instances(8)
            .tables(4)
            .table_elements(if external { 16384 } else { 4096 })
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(
            pre.engine(),
            State {
                limits,
                caller: self.caller_id.then(|| caller.to_owned()),
            },
        );
        store.limiter(|s| &mut s.limits);
        store
            .set_fuel(if external { 20_000_000 } else { 2_000_000 })
            .map_err(|_| Error::Runtime)?;
        let instance = pre.instantiate(&mut store).map_err(|_| Error::Trap)?;
        let extension = match kind {
            Kind::ItemHook => Extension::ItemHook,
            Kind::FieldValidator => Extension::FieldValidator,
            Kind::Endpoint => Extension::Endpoint,
            Kind::CapabilityProvider => Extension::CapabilityProvider,
        };
        let output = instance
            .call_invoke(&mut store, extension, &text)
            .map_err(|_| Error::Trap)?;
        if output.len() > MAX_JSON {
            return Err(Error::Data);
        }
        let value: Value = serde_json::from_str(&output).map_err(|_| Error::Data)?;
        if kind == Kind::FieldValidator && !value.is_boolean() {
            return Err(Error::Data);
        }
        Ok(value)
    }
}

/// Keep compilation and guest CPU off request workers. The permit stays with
/// the blocking job even when a request times out.
pub async fn isolated<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let slot = SLOTS.try_acquire().map_err(|_| Error::Runtime)?;
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        job()
    })
    .await
    .map_err(|_| Error::Runtime)?
}
