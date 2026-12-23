# Contentera

Contentera is an open-source headless CMS written in Rust. Content models are defined at
runtime, with typed PostgreSQL tables, Flex attribute storage, or a hybrid of the two. REST,
GraphQL and SOAP share one permission enforcement point. The admin interface is a Svelte 5 +
SvelteKit single-page app.

**Status: pre-alpha.** Work is landing across the [roadmap](https://github.com/AIBits-team/contentera-plan/blob/main/roadmap.md) — core engine,
admin UI and the plugin SDK — and the core works end to end, so you can run it locally. The
API is not stable, nothing is hardened for production, and no releases exist yet.

**Licence: Apache-2.0** (see `LICENSE`, set when the repository was created; revisit before the first public release if needed).

## What works today

- **Runtime content models.** Create collections and fields through the API (string, text,
  integer, bigint, boolean, decimal, timestamp, uuid, json). A collection is typed (a
  PostgreSQL table), flex (attributes in the Flex database) or hybrid (typed columns plus a
  flex part, each field choosing its store). Schema changes are transactional, are classified
  as instant, rewrite or destructive, can be previewed with `dry_run`, and reach every node of
  a cluster within milliseconds. A flex collection can be promoted to typed, and a field of a
  hybrid collection moved into the table, both as previewed rewrites.
- **Relations.** Declared typed relations between typed collections: `many_to_one` (a foreign
  key column with `restrict`, `cascade` or `set_null`) and `many_to_many` (a junction table),
  with inverses. Items carry them in REST (`expand`, nested paths and dotted `fields`), GraphQL
  (relation fields and inputs), SOAP (`IdList`), OpenAPI and MCP, and a filter may cross a
  relation; every related read goes through the caller's own permissions. A flex collection has
  no declared relations and relates by the `<collection>_id` convention
  ([ADR-019](https://github.com/AIBits-team/contentera-plan/blob/main/adr/019-typed-relations.md),
  [ADR-018](https://github.com/AIBits-team/contentera-plan/blob/main/adr/018-flex-unique-promotion-and-relations.md)).
- **Items REST API.** Create, read, update and delete items, in bulk too, with a JSON filter
  language, sorting, field selection, paging and total counts. A live OpenAPI 3.1 document at
  `/openapi.json`.
- **Authentication and permissions.** Email/password login with rotating refresh tokens,
  API tokens, login throttling, roles, and per-collection permissions with field allow-lists,
  row filters, validation and presets. A **Public** role governs anonymous access.
- **Content workflow.** Opt-in draft / published / archived status per collection, drafts hidden from read-only callers,
  a `publish` permission and scheduled publish and unpublish, the same in REST, GraphQL and SOAP
  ([docs/content-workflow.md](https://github.com/AIBits-team/contentera-plan/blob/main/content-workflow.md)).
- **Agents, MCP and change sets.** An MCP server at `/mcp` (Streamable HTTP) that authenticates
  like REST and goes through the same enforcement point; agents with their own tokens, autonomy
  levels and daily budgets; and change sets that are proposed, inspected, approved, rejected or
  undone, an agent's set being applied only when its autonomy level allows it
  ([change-sets.md](https://github.com/AIBits-team/contentera-plan/blob/main/change-sets.md),
  [mcp.md](https://github.com/AIBits-team/contentera-plan/blob/main/mcp.md)).
- **Admin UI.** A Svelte 5 single-page app with two portals. The **User** portal is for everyday
  work: the content browser and editor (relation pickers, inline create of a related item,
  workflow status, pending-version review with a version diff), the agent assistant, omnichannel
  publishing, HTTP integrations and change-set review. The **Developer** portal (administrators)
  holds the data model page and the collection builder (fields, relations, the mode with its flex
  settings and promotion, each behind a previewed plan), roles and the permission matrix, users,
  API tokens, agents, MCP servers, eval runs, a usage overview and a component kit. It also runs
  against an in-memory mock backend that needs no server.
- **WebAssembly plugins.** The `contentera` CLI scaffolds a Rust or JavaScript plugin from a
  template, builds it, tests the component against the host and packs it into an install proposal
  to submit for administrator approval
  ([plugin SDK](https://github.com/AIBits-team/contentera/wiki/Plugin-SDK)).
- **Omnichannel publishing.** Publish one approved, scheduled post to Telegram, a Facebook Page and Mastodon
  (`/omni`): encrypted channel credentials, per-channel rate limits and back-off, retries that do not duplicate, results
  recorded. Tested against local servers that follow each platform's API; not yet run against the real platforms
  ([docs/omni.md](https://github.com/AIBits-team/contentera-plan/blob/main/omni.md), [runbook](https://github.com/AIBits-team/contentera-plan/blob/main/omni-runbook.md)). Off until `CONTENTERA_OMNI_SECRET_KEY` is set.
  To track clicks, set `CONTENTERA_OMNI_TRACKING_BASE` on the approving service to the externally reachable HTTPS API prefix
  (for example, `https://cms.example.org/api`). Use `http://localhost:8081/api` only for tests on the same computer.
  Keep the prefix reachable for the lifetime of published links. Unset it to stop creating new tracked links.
  New approvals get one redirect per delivery for the **Link** field. URLs in message text stay unchanged.
  Adapters must include the link in their outgoing payload. Analytics counts GET requests, including repeats and automated visits.
  HEAD requests are excluded. No visitor identifiers are stored in the counters.
- **JavaScript/TypeScript SDK** with generated types (`sdks/js`, not published yet).
- **Local tooling.** docker compose for PostgreSQL, a no-Docker PostgreSQL script, `just`
  recipes, a server container image, and CI with PostgreSQL 16.

Not built yet: declared relations to a flex collection (both sides must be typed), one-to-one
relations, promotion from typed back to flex, file storage and release packaging. See the
[roadmap](https://github.com/AIBits-team/contentera-plan/blob/main/roadmap.md) for the plan and the current state.

## Quickstart

Install Git and Docker with Compose, then run:

```sh
git clone https://github.com/AIBits-team/contentera.git
cd contentera
docker compose -f infra/docker-compose.yml --profile app up -d --build --wait
```

The first run downloads dependencies and compiles the server. The local stack binds to loopback and keeps PostgreSQL data in named volumes: one for the main database, one for flex collections.

1. Open [the admin](http://localhost:8081) and sign in with `admin@example.com` and `change-me-please-123`. These are local development credentials.
2. Switch to **Developer**. Under **Data model → New collection**, name the collection `articles`, name the first string field `title`, and select **Draft / publish workflow**. Click **Preview migration**, then **Apply migration**.
3. Switch to **User**. Open **articles** in the sidebar, create an item titled `Hello Contentera`, and save it. Click **Publish** in its editor. Confirm publication.
4. Return to **Developer**. Under **Roles & permissions**, open **Permissions** for **Public**. Enable **read** on **articles** and save. This grants anonymous readers access to published articles.
5. Open [the articles API](http://localhost:8080/items/articles) or run `curl http://localhost:8080/items/articles`. The returned item should have title `Hello Contentera` and status `published`.

Stop the stack with `docker compose -f infra/docker-compose.yml --profile app down`. Repeat the start command to use the same data. To change occupied host ports, set `CONTENTERA_HTTP_PORT` (API), `CONTENTERA_ADMIN_PORT` (admin), or `CONTENTERA_PG_PORT` (PostgreSQL) before starting.

### Development from source

Prerequisites: a Rust toolchain via [rustup](https://rustup.rs) (the repository's
`rust-toolchain.toml` selects stable with rustfmt and clippy), PostgreSQL 16 (Docker with
Compose, or local binaries), [just](https://github.com/casey/just) (optional),
[cargo-nextest](https://nexte.st) to run tests, and Node.js 22 with [pnpm](https://pnpm.io) 10
for the admin and the SDK.

### Common recipes

| Recipe | What it does |
| ------ | ------------ |
| `just dev-up` / `just dev-down` | Start / stop PostgreSQL with docker compose (`just dev-up-bus` adds NATS and Valkey for a server on the host; `just dev-up-app` runs the server image with Valkey and the flex database) |
| `just dev-pg-start` / `just dev-pg-stop` | Start / stop a local non-docker PostgreSQL cluster |
| `just run` | Run the server in development mode against the dev database |
| `just test` | Run Rust tests with cargo-nextest, plus doctests (needs PostgreSQL) |
| `just fmt` / `just lint` | Format; rustfmt check, clippy (`-D warnings`), admin check and lint |
| `just deny` | cargo-deny: advisories, bans, sources, licences |
| `just admin-dev` / `just admin-mock` / `just admin-build` | Admin dev server against the real API / against the mock / static build to `admin/build` |
| `just sdk-build` | Build the JS SDK into `sdks/js/dist` |
| `just docker-build` | Build the server container image |
| `just db-reset` | Drop and recreate the development database (destructive) |

## Repository layout

| Path | Contents |
| ---- | -------- |
| `crates/` | Rust workspace: `contentera-server` (binary, REST, enforcement), the libraries `contentera-core`, `contentera-db`, `contentera-schema`, `contentera-query`, `contentera-connect` (Database Connect), `contentera-auth`, `contentera-graphql`, `contentera-soap`, `contentera-flex`, `contentera-flex-grpc`, `contentera-changeset`, `contentera-capability`, `contentera-mcp`, `contentera-audit`, `contentera-chaos`, `contentera-omni`, `contentera-plugin`, and `contentera-cli` (the plugin tool, [documentation](https://github.com/AIBits-team/contentera/wiki/Plugin-SDK)); `crates/scripts/test-pg.sh` starts a PostgreSQL for the tests |
| `admin/` | Svelte 5 + SvelteKit admin SPA (pnpm), built as a static site ([documentation](https://github.com/AIBits-team/contentera/wiki/Admin-UI)) |
| `sdks/js/` | `@contentera/client`: TypeScript client and `contentera codegen` type generator |
| `docs/` | Quickstart, configuration, architecture overview, roadmap, API contracts and ADRs |
| `infra/` | docker-compose, server Dockerfile, local PostgreSQL helper script |
| `evals/` | Agent eval harness: scenarios, fixtures, checks and the runner contract ([evals/SPEC.md](evals/SPEC.md)) |
| `bench/` | Load and latency harness against a release server and a fresh PostgreSQL ([documentation](https://github.com/AIBits-team/contentera/wiki/Load-harness)) |
| `conformance/` | Cross-protocol conformance suite: every scenario through REST, GraphQL and SOAP, with a generated report ([conformance/README.md](conformance/README.md)) |

The stack: Rust, PostgreSQL 16, Svelte 5 / SvelteKit (admin, pnpm). Valkey is optional
(`CONTENTERA_VALKEY_URL`, set in the Docker stack): agent budgets, the login throttle and revoked
sessions shared by all nodes. NATS JetStream is optional too (`CONTENTERA_NATS_URL`): change events.

## Documentation

[Set up the optional Secret Manager](infra/vault/README.md) for the packaged admin and CLI.

Use `contentera monitoring start` to [monitor a local server with Grafana and Prometheus](infra/monitoring/README.md).

[Build the public documentation](sdks/js/guides/README.md) for the quickstart, SDK examples,
OpenAPI reference, [upgrade guide](sdks/js/guides/upgrade.md) and recent changes.

- [Wiki](https://github.com/AIBits-team/contentera/wiki): the developer documentation for the admin, the crates, the plugin SDK and the load harness, and a public roadmap.

The documentation links below require access to the private [contentera-plan repository](https://github.com/AIBits-team/contentera-plan). Contributors can check it out locally with `git clone https://github.com/AIBits-team/contentera-plan.git docs`.

- [Quickstart](https://github.com/AIBits-team/contentera-plan/blob/main/quickstart.md)
- [Configuration reference](https://github.com/AIBits-team/contentera-plan/blob/main/configuration.md)
- [Architecture overview](https://github.com/AIBits-team/contentera-plan/blob/main/architecture-overview.md)
- HTTP API: [schema endpoints](https://github.com/AIBits-team/contentera-plan/blob/main/api-phase0.md), [auth, items, administration, OpenAPI](https://github.com/AIBits-team/contentera-plan/blob/main/api-phase1.md)
- [Flex collections and hybrid mode](https://github.com/AIBits-team/contentera-plan/blob/main/flex.md)
- [Change sets](https://github.com/AIBits-team/contentera-plan/blob/main/change-sets.md) and [MCP](https://github.com/AIBits-team/contentera-plan/blob/main/mcp.md)
- [Agent eval harness](https://github.com/AIBits-team/contentera-plan/blob/main/evals.md)
- [Resilience and the chaos suite](https://github.com/AIBits-team/contentera-plan/blob/main/resilience.md)
- [Roadmap](https://github.com/AIBits-team/contentera-plan/blob/main/roadmap.md)
- [Architecture decision records](https://github.com/AIBits-team/contentera-plan/blob/main/adr/README.md)
- [Admin UI](https://github.com/AIBits-team/contentera/wiki/Admin-UI), [Admin UI design](https://github.com/AIBits-team/contentera-plan/blob/main/admin-ui.md) and [JavaScript SDK](sdks/js/README.md)

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).
