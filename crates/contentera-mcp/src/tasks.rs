//! Jobs as MCP tasks (the `io.modelcontextprotocol/tasks` extension,
//! SEP-2663; ADR-031): a job's [`JobState`] in the extension's shapes.

use contentera_capability::{JobState, JobStatus};
use rmcp::model::{
    CallToolResult, CreateTaskResult, DetailedTask, JsonObject, Task, TaskPayload, TaskStatus,
};
use serde_json::{Value, json};

fn task(job: &JobState) -> Task {
    let status = match job.status {
        JobStatus::Working => TaskStatus::Working,
        JobStatus::Completed => TaskStatus::Completed,
        JobStatus::Failed => TaskStatus::Failed,
        JobStatus::Cancelled => TaskStatus::Cancelled,
    };
    let mut t = Task::new(
        job.id.to_string(),
        status,
        job.created_at.clone(),
        job.updated_at.clone(),
    )
    .with_poll_interval_ms(job.poll_interval_ms);
    if let Some(ttl) = job.ttl_ms {
        t = t.with_ttl_ms(ttl);
    }
    let message = job
        .status_message
        .clone()
        .unwrap_or_else(|| match job.status {
            JobStatus::Working => format!("{}: running.", job.title),
            JobStatus::Completed => format!("{}: done.", job.title),
            JobStatus::Failed => format!("{}: failed.", job.title),
            JobStatus::Cancelled => format!("{}: cancelled.", job.title),
        });
    t.with_status_message(message)
}

fn object(v: Value) -> JsonObject {
    match v {
        Value::Object(m) => m,
        other => {
            let mut m = JsonObject::new();
            m.insert("value".into(), other);
            m
        }
    }
}

/// The handle `tools/call` answers with.
pub fn created(job: &JobState) -> CreateTaskResult {
    CreateTaskResult::new(task(job))
}

/// What `tasks/get` answers: a completed job carries the tool result the
/// call would have given (an error result when the job's capability failed,
/// as the spec asks: `failed` is for protocol errors only).
pub fn detailed(job: &JobState) -> DetailedTask {
    let payload = match job.status {
        JobStatus::Working => TaskPayload::Working,
        JobStatus::Cancelled => TaskPayload::Cancelled,
        JobStatus::Completed => {
            let result = match (&job.result, &job.error) {
                (_, Some(e)) => CallToolResult::structured_error(e.to_json()),
                (Some(v), None) => CallToolResult::structured(v.clone()),
                (None, None) => CallToolResult::structured(json!({})),
            };
            TaskPayload::Completed {
                result: object(serde_json::to_value(result).unwrap_or(Value::Null)),
            }
        }
        JobStatus::Failed => TaskPayload::Failed {
            error: object(json!({
                "code": -32603,
                "message": job.failure.clone().unwrap_or_else(|| "the job failed".into()),
            })),
        },
    };
    DetailedTask::new(task(job), payload)
}
