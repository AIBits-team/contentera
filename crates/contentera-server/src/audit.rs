//! What the server adds to the activity log ([`contentera_audit`], ADR-009)
//! besides item writes, which `contentera-connect` records with the save.

use contentera_auth::Accountability;
use contentera_connect::SchemaNote;
use uuid::Uuid;

use crate::error::ApiError;

/// Map a failure of the log: the client sees `internal error`, the server's
/// own log the cause.
pub fn audit_error(e: impl std::fmt::Display) -> ApiError {
    ApiError::internal(format!("activity log: {e}"))
}

/// How a schema change of `who` is recorded.
pub fn schema_note(who: &Accountability, change_set: Option<Uuid>) -> SchemaNote {
    SchemaNote {
        actor: who.into(),
        ip: who.ip.clone(),
        change_set,
        claim: contentera_connect::idempotency::current(),
    }
}
