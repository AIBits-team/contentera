# contentera-capability

The capability framework of Contentera ([ADR-020](https://github.com/AIBits-team/contentera-plan/blob/main/adr/020-capability-framework.md)).
Every element of Contentera declares what an agent can do with it as *capabilities*; one registry turns them into MCP
tools (`contentera-mcp`).

- **Reads** go through the enforcement point (`Reads`, implemented by `contentera-server` on its `Enforcer`).
- **Writes never run directly.** A provider returns change set operations (`Outcome::Propose`); the registry hands them to
  the change set service (`Host::propose`), which plans, decides by autonomy level, applies, and can undo.
- **No permission logic here.** A caller sees and does exactly what REST would let it.

## Layout

| File | What |
| ---- | ---- |
| `src/spec.rs` | `CapabilityName` (`domain.subject.verb`), `CapabilitySpec`, `Effect`, `RiskHint`, `Requirement`. |
| `src/provider.rs` | The `CapabilityProvider` trait, `InvokeCx` (read-only), `Outcome`. |
| `src/registry.rs` | `CapabilityRegistry`: catalogue per caller (cached), keyword search, `invoke`. |
| `src/host.rs` | The `Reads` / `Host` traits: the seam to the server. |
| `src/providers/` | The core providers (`schema.*`, `items.*`, `change_sets.*`). |
| `src/providers/rest.rs` | Reads of roles, users, tokens, agents and activity, answered by their REST route (`Reads::rest_get`). |
| `src/providers/roles.rs` | `roles.permissions.set` (a permission operation in a change set). |
| `src/providers/derive.rs` | JSON Schemas derived from field definitions (`items.<collection>.*`). |
| `src/toolsets.rs` | Built-in toolsets: capability patterns shown as direct MCP tools at `/mcp/t/<name>`. |
| `src/validate.rs` | Argument check against a capability's input schema. |
| `src/args.rs`, `src/describe.rs`, `src/shape.rs` | Argument parsing, data model rendering, result size limits. |

## Catalogue, tailoring, scopes

Each collection of the schema snapshot gets `items.<collection>.search/get/count/create/update/delete`, with argument
schemas built from its fields and typed relations (ADR-019: a many-to-one through its key field `<name>_id`, a
many-to-many as a list of ids; `expand` and dotted `fields` such as `author.name` on search and get, as in REST). Flex
and hybrid collections get the reads only until change sets can write them, and their descriptions say so. The catalogue is
derived per (schema version, policy version, role) and cached; `tailor()` hides what the role cannot do
(`Reads::access`) and drops fields it may not read or write. An agent's capability scope (allow and deny patterns
such as `items.article.*`, stored on the agent) narrows it further; hidden and unknown capabilities look the same.
Every `invoke` records one `capability.invoke` activity (`Host::record_invoke`).

## Adding a capability

Add a `CapabilitySpec` to the provider of the element it belongs to (or a new provider registered in
`CapabilityRegistry::with_core`), with the REST routes it does the same as in `rest(...)`, and handle its name in the
provider's `invoke`. A write returns `Outcome::Propose` with change set operations; never write from a provider.

## Tests

`cargo test -p contentera-capability` (registry against an in-memory host). The L0 catalogue lint (name grammar,
descriptions, JSON Schema 2020-12 validity, deterministic order, the token budget of the default tool surface) is
`crates/contentera-mcp/tests/catalogue_lint.rs`; route coverage is `crates/contentera-server/tests/route_coverage.rs`. The HTTP tests are in
`crates/contentera-server/tests/mcp.rs` and `crates/contentera-server/tests/capabilities.rs`.
