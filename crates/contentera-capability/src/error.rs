//! The error of a capability call, as the REST adapter would report it.

use serde_json::{Value, json};

/// An error as the REST adapter would report it: HTTP-equivalent status,
/// stable machine-readable `code`, message and optional details. Tool results
/// carry it verbatim so an agent sees the same error a REST client would.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub details: Option<Value>,
}

impl ToolError {
    pub fn new(status: u16, code: impl Into<String>, message: impl Into<String>) -> Self {
        ToolError {
            status,
            code: code.into(),
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    /// The tool arguments do not have the documented shape.
    pub fn invalid_arguments(message: impl Into<String>) -> Self {
        Self::new(400, "invalid_arguments", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(404, "not_found", message)
    }

    pub fn not_supported(message: impl Into<String>) -> Self {
        Self::new(501, "not_supported", message)
    }

    pub fn internal(message: impl AsRef<str>) -> Self {
        tracing::error!(error = message.as_ref(), "capability internal error");
        Self::new(500, "internal_error", "internal error")
    }

    /// The JSON form placed in a tool result (`{"error": {...}}`).
    pub fn to_json(&self) -> Value {
        let mut e = json!({
            "code": self.code,
            "message": self.message,
            "status": self.status,
        });
        if let Some(d) = &self.details {
            e["details"] = d.clone();
        }
        json!({ "error": e })
    }
}

/// Errors met before calling the host (a filter that does not parse): same
/// codes and statuses as the REST adapter gives them.
impl From<contentera_query::QueryError> for ToolError {
    fn from(e: contentera_query::QueryError) -> Self {
        use contentera_query::QueryError as Q;
        let status = match &e {
            Q::UnknownCollection(_) => 404,
            Q::UnknownField { .. } | Q::MissingField(_) => 422,
            Q::InvalidFilter(_)
            | Q::InvalidOperator(_)
            | Q::InvalidValue { .. }
            | Q::TooManyConditions { .. }
            | Q::FilterTooDeep { .. }
            | Q::LimitExceeded(_)
            | Q::InvalidOperation(_)
            | Q::InvalidReference { .. } => 400,
            Q::UnresolvedVariable(_) | Q::FieldNotAllowed { .. } => 403,
            Q::NotSupported(_) => 501,
            Q::Conflict { .. } | Q::RelationRestricted { .. } => 409,
            Q::Unavailable(_) => 503,
            Q::Database(_) | Q::Internal(_) => return ToolError::internal(e.to_string()),
        };
        let mut out = ToolError::new(status, e.code(), e.to_string());
        if let Q::InvalidValue { field, .. } | Q::FieldNotAllowed { field, .. } = &e {
            out = out.with_details(json!({ "field": field }));
        }
        out
    }
}
