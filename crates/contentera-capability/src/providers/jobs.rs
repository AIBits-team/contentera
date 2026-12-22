//! `jobs.*`: following the long jobs a caller started (ADR-031).
//!
//! Clients with the MCP tasks extension poll `tasks/get`; `jobs.get` gives
//! every other client the same view of a job as a plain capability.

use contentera_schema::SchemaSnapshot;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    CapabilityName, CapabilityProvider, CapabilitySpec, Effect, InvokeCx, Outcome, Requirement,
    ToolError, args,
};

pub const GET: &str = "jobs.get";

pub struct JobsProvider;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetArgs {
    id: String,
}

#[async_trait::async_trait]
impl CapabilityProvider for JobsProvider {
    fn domain(&self) -> &'static str {
        "jobs"
    }

    fn capabilities(&self, _snap: &SchemaSnapshot) -> Vec<CapabilitySpec> {
        vec![
            CapabilitySpec::new(
                GET,
                "Get a job",
                "The state of a long job you started (an import, a bulk update), by its task id: status (working, \
                 completed, failed, cancelled), and when it is completed its result, which lists the change sets \
                 it proposed and whether they applied. Poll no faster than pollIntervalMs. Never report a job's \
                 changes as done before its status is completed and its result says applied.",
                Effect::Read,
                json!({
                    "type": "object",
                    "properties": {
                        "id": {"type": "string", "format": "uuid", "description": "The task id (taskId) of the job."}
                    },
                    "required": ["id"],
                    "additionalProperties": false
                }),
            )
            .requires(Requirement::Authenticated)
            .tags(&["jobs", "tasks", "read"]),
        ]
    }

    async fn invoke(
        &self,
        cx: &InvokeCx<'_>,
        name: &CapabilityName,
        a: Value,
    ) -> Result<Outcome, ToolError> {
        match name.as_str() {
            GET => {
                let a: GetArgs = args::parse(GET, a)?;
                let id = args::parse_id(&a.id)?;
                let job = cx.reads.get_job(cx.who, id).await?;
                Ok(Outcome::Data(job.to_json()))
            }
            other => Err(ToolError::not_found(format!(
                "unknown capability '{other}'"
            ))),
        }
    }
}
