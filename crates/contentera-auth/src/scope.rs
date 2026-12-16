//! Capability scopes (ADR-020): allow and deny patterns over capability
//! names (`items.article.*`, `schema.*.describe`, `items.*.{search,get}`)
//! stored on an agent. They narrow what the agent may try; they never widen
//! its role.

use serde::{Deserialize, Serialize};

use crate::error::{AuthError, Result};

/// Most patterns in one list.
pub const MAX_SCOPE_PATTERNS: usize = 100;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityScope {
    /// If not empty, only matching capabilities may be used.
    #[serde(default)]
    pub allow: Vec<String>,
    /// Matching capabilities may never be used (wins over `allow`).
    #[serde(default)]
    pub deny: Vec<String>,
}

impl CapabilityScope {
    /// Check the pattern syntax.
    pub fn validate(&self) -> Result<()> {
        if self.allow.len() + self.deny.len() > MAX_SCOPE_PATTERNS {
            return Err(AuthError::invalid(format!(
                "a capability scope has at most {MAX_SCOPE_PATTERNS} patterns"
            )));
        }
        for p in self.allow.iter().chain(&self.deny) {
            if !valid_pattern(p) {
                return Err(AuthError::invalid(format!(
                    "'{p}' is not a capability pattern (dotted parts of a-z, 0-9 and _, '*' or {{a,b}})"
                )));
            }
        }
        Ok(())
    }

    /// May the capability `name` be used?
    pub fn allows(&self, name: &str) -> bool {
        if self.deny.iter().any(|p| matches(p, name)) {
            return false;
        }
        self.allow.is_empty() || self.allow.iter().any(|p| matches(p, name))
    }
}

fn valid_part(p: &str) -> bool {
    !p.is_empty()
        && p.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn valid_pattern(p: &str) -> bool {
    p.len() <= 256
        && p.split('.').all(|seg| {
            seg == "*"
                || valid_part(seg)
                || seg
                    .strip_prefix('{')
                    .and_then(|s| s.strip_suffix('}'))
                    .is_some_and(|alts| alts.split(',').all(valid_part))
        })
}

/// `*` matches one part, or every remaining part when it is the last one;
/// `{a,b}` matches either.
pub fn matches(pattern: &str, name: &str) -> bool {
    let pat: Vec<&str> = pattern.split('.').collect();
    let parts: Vec<&str> = name.split('.').collect();
    for (i, seg) in pat.iter().enumerate() {
        let last = i + 1 == pat.len();
        let Some(part) = parts.get(i) else {
            return false;
        };
        let ok = match *seg {
            "*" => true,
            s => match s.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                Some(alts) => alts.split(',').any(|a| a == *part),
                None => s == *part,
            },
        };
        if !ok {
            return false;
        }
        if last {
            return *seg == "*" || parts.len() == pat.len();
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(matches("items.*", "items.article.create"));
        assert!(matches("items.article.*", "items.article.create"));
        assert!(!matches("items.article.*", "items.post.create"));
        assert!(matches("schema.*.describe", "schema.collection.describe"));
        assert!(!matches(
            "schema.*.describe",
            "schema.collection.field.describe"
        ));
        assert!(matches("items.*.{search,get}", "items.post.get"));
        assert!(!matches("items.*.{search,get}", "items.post.delete"));
        assert!(!matches("items.article", "items.article.get"));
        let s = CapabilityScope {
            allow: vec!["items.article.*".into(), "schema.*.describe".into()],
            deny: vec!["items.*.delete".into()],
        };
        assert!(s.validate().is_ok());
        assert!(s.allows("items.article.update"));
        assert!(!s.allows("items.article.delete"));
        assert!(!s.allows("roles.list"));
        assert!(CapabilityScope::default().allows("roles.list"));
        let bad = CapabilityScope {
            allow: vec!["Items.*".into()],
            deny: vec![],
        };
        assert!(bad.validate().is_err());
    }
}
