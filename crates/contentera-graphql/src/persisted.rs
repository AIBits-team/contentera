//! Persisted queries (ADR-030): a stored document is checked once, when it
//! is stored, and run later by its name or the sha256 of its text.

/// Longest stored document, in bytes.
pub const MAX_QUERY_BYTES: usize = 64 * 1024;

/// Check that `query` is one GraphQL document this adapter can run later:
/// it parses, has at least one operation and is not too large. Limits and
/// permissions are checked on every run, for the caller who runs it.
pub fn check(query: &str) -> Result<(), String> {
    if query.trim().is_empty() {
        return Err("the query is empty".into());
    }
    if query.len() > MAX_QUERY_BYTES {
        return Err(format!(
            "the query is {} bytes, at most {MAX_QUERY_BYTES}",
            query.len()
        ));
    }
    let doc = async_graphql::parser::parse_query(query)
        .map_err(|e| format!("the query does not parse: {e}"))?;
    if doc.operations.iter().next().is_none() {
        return Err("the document has no operation".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_are_checked() {
        assert!(check("{ post { id } }").is_ok());
        assert!(check("query Posts($n: Int) { post(limit: $n) { id title } }").is_ok());
        assert!(check("").is_err());
        assert!(check("{ post { id }").is_err());
        assert!(check("fragment F on post { id }").is_err());
        assert!(check(&format!("{{ {} }}", "a ".repeat(MAX_QUERY_BYTES))).is_err());
    }
}
