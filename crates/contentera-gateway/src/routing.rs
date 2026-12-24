//! Which pool serves a path.

use crate::config::RouteConfig;

/// The route table: path prefixes (whole segments) to pools in order of
/// preference, the longest prefix first, and the pools of everything else.
#[derive(Debug, Clone)]
pub struct RouteTable {
    routes: Vec<RouteConfig>,
    default_pools: Vec<String>,
}

/// Whether `path` is `prefix` or below it (`/mcp` matches `/mcp`, `/mcp/`,
/// `/mcp/t/x` and `/mcp?x`, not `/mcpx`).
pub fn prefix_matches(prefix: &str, path: &str) -> bool {
    let prefix = prefix.trim_end_matches('/');
    if prefix.is_empty() {
        return true;
    }
    match path.strip_prefix(prefix) {
        Some(rest) => rest.is_empty() || rest.starts_with('/') || rest.starts_with('?'),
        None => false,
    }
}

impl RouteTable {
    pub fn new(routes: &[RouteConfig], default_pools: &[String]) -> RouteTable {
        let mut routes = routes.to_vec();
        // the most specific prefix wins whatever the configuration order
        routes.sort_by_key(|r| std::cmp::Reverse(r.prefix.trim_end_matches('/').len()));
        RouteTable {
            routes,
            default_pools: default_pools.to_vec(),
        }
    }

    /// The pools that may serve `path`, in order of preference.
    pub fn pools_for(&self, path: &str) -> &[String] {
        self.routes
            .iter()
            .find(|r| prefix_matches(&r.prefix, path))
            .map(|r| r.pools.as_slice())
            .unwrap_or(&self.default_pools)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GatewayConfig, default_routes};

    #[test]
    fn prefixes_match_whole_segments() {
        assert!(prefix_matches("/mcp", "/mcp"));
        assert!(prefix_matches("/mcp", "/mcp/"));
        assert!(prefix_matches("/mcp", "/mcp/t/content"));
        assert!(prefix_matches("/mcp/", "/mcp/d/x"));
        assert!(prefix_matches("/mcp", "/mcp?session=1"));
        assert!(!prefix_matches("/mcp", "/mcpx"));
        assert!(!prefix_matches("/mcp", "/items/mcp"));
        assert!(prefix_matches("/", "/anything"));
    }

    #[test]
    fn the_default_table_follows_the_roles() {
        let d = GatewayConfig::default();
        let t = RouteTable::new(&default_routes(), &d.default_pools);
        let pools = |p: &str| t.pools_for(p).join(",");
        assert_eq!(pools("/mcp"), "mcp,agent");
        assert_eq!(pools("/mcp/t/content"), "mcp,agent");
        assert_eq!(pools("/agents/me"), "agent,api");
        assert_eq!(pools("/agents/me/usage"), "agent,api");
        assert_eq!(pools("/omni/status"), "omni");
        // administration of agents, an owner's agents and the panel's model
        // endpoint are `api` routes, not the agent role's
        assert_eq!(pools("/agents"), "api");
        assert_eq!(pools("/agents/mine"), "api");
        assert_eq!(pools("/agents/7f0c/tokens"), "api");
        assert_eq!(pools("/agent/model"), "api");
        assert_eq!(pools("/agent/service/threads/7f0c/messages"), "api");
        assert_eq!(pools("/ai/models"), "api");
        assert_eq!(pools("/items/post"), "api");
        assert_eq!(pools("/graphql"), "api");
        assert_eq!(pools("/change-sets/events"), "api");
        assert_eq!(pools("/omnibus"), "api");
    }

    #[test]
    fn the_longest_prefix_wins_whatever_the_order() {
        let r = |p: &str, pool: &str| RouteConfig {
            prefix: p.into(),
            pools: vec![pool.into()],
        };
        let t = RouteTable::new(
            &[r("/a", "short"), r("/a/b", "long")],
            &["dflt".to_string()],
        );
        assert_eq!(t.pools_for("/a/b/c"), ["long".to_string()]);
        assert_eq!(t.pools_for("/a/c"), ["short".to_string()]);
        assert_eq!(t.pools_for("/z"), ["dflt".to_string()]);
    }
}
