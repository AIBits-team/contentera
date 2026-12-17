//! The provider trait: one per element of Contentera, declared next to the
//! code that owns it.

use std::sync::Arc;

use contentera_auth::Accountability;
use contentera_changeset::ChangeOp;
use contentera_schema::SchemaSnapshot;
use serde_json::Value;

use crate::{CapabilityName, CapabilitySpec, Reads, ToolError, shape::Limits};

/// Everything a provider gets for one call. There is no database connection
/// and no way to write: reads go through [`Reads`] (the enforcement point),
/// writes come back as [`Outcome::Propose`].
pub struct InvokeCx<'a> {
    pub who: &'a Accountability,
    /// The snapshot the caller's catalogue was derived from.
    pub snapshot: Arc<SchemaSnapshot>,
    pub reads: &'a dyn Reads,
    pub limits: Limits,
}

/// The caller, for [`CapabilityProvider::tailor`].
pub struct CallerView<'a> {
    pub who: &'a Accountability,
    pub snapshot: &'a SchemaSnapshot,
    /// For [`Reads::access`] (what the role allows per collection).
    pub reads: &'a dyn Reads,
}

/// What a call produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// A read result.
    Data(Value),
    /// Writes, as one change set. The registry (never the provider) hands it
    /// to the change set service, which plans and decides it.
    Propose {
        title: String,
        reason: String,
        ops: Vec<ChangeOp>,
    },
}

#[async_trait::async_trait]
pub trait CapabilityProvider: Send + Sync + 'static {
    /// The first part of every name this provider declares.
    fn domain(&self) -> &'static str;

    /// Static capabilities plus those derived from the snapshot. Pure and
    /// cheap: the registry caches the result per snapshot version.
    fn capabilities(&self, snap: &SchemaSnapshot) -> Vec<CapabilitySpec>;

    /// Narrow a spec for one caller: drop fields it may not read or write,
    /// or hide the capability (`None`). Default: keep as is.
    fn tailor(&self, spec: &CapabilitySpec, _who: &CallerView<'_>) -> Option<CapabilitySpec> {
        Some(spec.clone())
    }

    /// Run one of this provider's capabilities. The arguments were already
    /// checked against the input schema.
    async fn invoke(
        &self,
        cx: &InvokeCx<'_>,
        name: &CapabilityName,
        args: Value,
    ) -> Result<Outcome, ToolError>;
}
