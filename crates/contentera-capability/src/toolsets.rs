//! Toolsets (ADR-020): named lists of capability patterns whose matches are
//! shown as real MCP tools, for clients and models that work better with
//! direct tools than with `find_capabilities` and `invoke`. A toolset is
//! picked by URL (`/mcp/t/<name>`). It never widens anything: the tools are
//! taken from the caller's own catalogue and capability scope.

use contentera_auth::scope;

/// One toolset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Toolset {
    pub name: &'static str,
    pub description: &'static str,
    /// Capability patterns (`items.*.{search,get}`), as in capability scopes.
    pub patterns: &'static [&'static str],
}

impl Toolset {
    /// Does the toolset expose `capability` as a direct tool?
    pub fn includes(&self, capability: &str) -> bool {
        self.patterns.iter().any(|p| scope::matches(p, capability))
    }
}

/// The toolsets Contentera ships.
pub const BUILT_IN: &[Toolset] = &[
    Toolset {
        name: "default",
        description: "The discovery tools and the shortcuts only.",
        patterns: &[],
    },
    Toolset {
        name: "content-editor",
        description: "Read and write the items of every collection you may use.",
        patterns: &[
            "items.*.{search,get,count,create,update}",
            "items.*.{publish,unpublish}",
        ],
    },
    Toolset {
        name: "modeller",
        description: "Model content: describe and change collections and fields.",
        patterns: &["schema.*", "items.*.{search,count}"],
    },
    Toolset {
        name: "admin",
        description: "Change sets, roles, users, tokens, agents, activity, settings and the API layer (administrators).",
        patterns: &[
            "change_sets.*",
            "roles.*",
            "users.*",
            "tokens.*",
            "agents.*",
            "activity.*",
            "settings.*",
            "mesh.*",
        ],
    },
];

/// A built-in toolset by name.
pub fn get(name: &str) -> Option<&'static Toolset> {
    BUILT_IN.iter().find(|t| t.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolsets() {
        let t = get("content-editor").unwrap();
        assert!(t.includes("items.article.create"));
        assert!(!t.includes("items.article.delete"));
        assert!(get("modeller").unwrap().includes("schema.field.add"));
        assert!(!get("default").unwrap().includes("items.search"));
        assert!(get("nope").is_none());
    }
}
