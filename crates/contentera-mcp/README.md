# contentera-mcp

The MCP (Model Context Protocol) adapter of Contentera ([ADR-011](https://github.com/AIBits-team/contentera-plan/blob/main/adr/011-mcp-server.md), user guide in
[docs/mcp.md](https://github.com/AIBits-team/contentera-plan/blob/main/mcp.md)). `contentera-server` mounts it at `/mcp`.

- Built on the official Rust SDK [`rmcp`](https://crates.io/crates/rmcp) 3.x: Streamable HTTP, **stateless**
  (`NeverSessionManager`, JSON responses), protocol revision `2026-07-28` plus `initialize`-based older revisions.
- **Read-only** tools: `describe_schema`, `describe_collection`, `search_items`, `get_item`, `count_items`; resources
  `contentera://collections/{name}`. Structured JSON results with size limits.
- **Discovery** (ADR-020): `find_capabilities`, `describe_capability` and `invoke` reach every capability of the caller's
  catalogue. Toolsets (`ContenteraMcp::with_toolset`, mounted by the server at `/mcp/t/<name>`) also list chosen
  capabilities as direct tools. Micro servers (`ContenteraMcp::with_domain`, mounted at `/mcp/d/<domain>`, for
  example `/mcp/d/schema` or `/mcp/d/items`) list one provider's capabilities as direct tools and nothing else.
- **No authorisation here.** The host authenticates the request, puts the caller's `contentera_auth::Accountability` into the
  request extensions, and implements [`Backend`](src/backend.rs) on top of its enforcement point. Every read and every
  "what may this caller see" question goes through it.

## Layout

| File | What |
| ---- | ---- |
| `src/server.rs` | `ContenteraMcp` (the rmcp `ServerHandler`), tool dispatch to the capability registry, `streamable_http_service`. |
| `src/tools.rs` | The shortcut tools (`describe_schema`, ...), each rendered from the capability it wraps, and the discovery tools. |
| `src/backend.rs` | `Backend` (= `contentera_capability::Host`, the seam to the enforcement point), `ReadParams`, `ToolError`. |
| `src/options.rs` | `McpOptions` from `CONTENTERA_MCP_*`. |

Capabilities, providers, argument checks and result size limits live in `contentera-capability`.

## Use

```rust,ignore
let backend: Arc<dyn contentera_mcp::Backend> = Arc::new(MyBackend::new(/* enforcement point */));
let service = contentera_mcp::streamable_http_service(backend, contentera_mcp::McpOptions::from_env()?);
let app = axum::Router::new()
    .route_service("/mcp", service)
    .layer(/* authenticate, insert Accountability into extensions */);
```

## Adding a tool

Add a capability to a provider in `contentera-capability` instead; agents find and call it through the registry. The
shortcut tool list is frozen (`tests/tools_list.json`); the default list is the shortcuts plus the three discovery tools. Never call the database or decide permissions in this crate.

## Tests

Unit tests: `cargo test -p contentera-mcp`. The HTTP tests against PostgreSQL (tool listing, every tool, permission parity
with REST, authentication, annotations) are in `crates/contentera-server/tests/mcp.rs`.
