# Contentera

Contentera is an open-source headless CMS written in Rust. Content models are defined at
runtime, with typed PostgreSQL tables or Flex attribute storage. REST, GraphQL and SOAP
share one permission enforcement point. The admin interface is a Svelte 5 + SvelteKit single-page app.

**Status: pre-alpha, Phase 1 of the [roadmap](https://github.com/AIBits-team/contentera-plan/blob/main/roadmap.md) in progress.** The core works
end to end and you can run it locally, but the API is not stable, nothing is hardened for
production, and no releases exist yet.

**Licence: Apache-2.0** (see `LICENSE`, set when the repository was created; revisit before the first public release if needed).

## What works today

- **Runtime content models.** Create collections and fields through the API (string, text,
  integer, bigint, boolean, decimal, timestamp, uuid, json); each collection is a PostgreSQL
  table. Schema changes are transactional, are classified as instant, rewrite or destructive,
  can be previewed with `dry_run`, and reach every node of a cluster within milliseconds.
- **Items REST API.** Create, read, update and delete items, in bulk too, with a JSON filter
  language, sorting, field selection, paging and total counts. A live OpenAPI 3.1 document at
  `/openapi.json`.
- **Authentication and permissions.** Email/password login with rotating refresh tokens,
  API tokens, login throttling, roles, and per-collection permissions with field allow-lists,
  row filters, validation and presets. A **Public** role governs anonymous access.
- **Content workflow.** Opt-in draft / published / archived status per collection, drafts hidden from read-only callers,
  a `publish` permission and scheduled publish and unpublish, the same in REST, GraphQL and SOAP
  ([docs/content-workflow.md](https://github.com/AIBits-team/contentera-plan/blob/main/content-workflow.md)).
- **Admin UI.** Content browser and editor, collection builder with plan review, roles and
  permission matrix, users and API tokens, plus a mock mode that needs no server.
- **WebAssembly plugins.** [Build and test a Rust or JavaScript plugin](crates/contentera-cli/README.md) and submit it for administrator approval.
- **Omnichannel publishing.** Publish one approved, scheduled post to Telegram, a Facebook Page and Mastodon
  (`/omni`): encrypted channel credentials, per-channel rate limits and back-off, retries that do not duplicate, results
  recorded. Tested against local servers that follow each platform's API; not yet run against the real platforms
  ([docs/omni.md](https://github.com/AIBits-team/contentera-plan/blob/main/omni.md), [runbook](https://github.com/AIBits-team/contentera-plan/blob/main/omni-runbook.md)). Off until `CONTENTERA_OMNI_SECRET_KEY` is set.
- **JavaScript/TypeScript SDK** with generated types (`sdks/js`, not published yet).
- **Local tooling.** docker compose for PostgreSQL, a no-Docker PostgreSQL script, `just`
  recipes, a server container image, and CI with PostgreSQL 16.

Not built yet: hybrid collections (designed, [ADR-018](https://github.com/AIBits-team/contentera-plan/blob/main/adr/018-flex-unique-promotion-and-relations.md)), relations with integrity (foreign keys), single-attribute promotion, file storage and release packaging. See the
[roadmap](https://github.com/AIBits-team/contentera-plan/blob/main/roadmap.md) for the plan and the current state.

## Quickstart

Install Git and Docker with Compose, then run:

```sh
git clone https://github.com/AIBits-team/contentera.git
cd contentera
docker compose -f infra/docker-compose.yml --profile app up -d --build --wait
```

The first run downloads dependencies and compiles the server. The local stack binds to loopback and keeps PostgreSQL data in a named volume.

1. Open [the admin](http://localhost:8081) and sign in with `admin@example.com` and `change-me-please-123`. These are local development credentials.
2. Under **Data model → New collection**, name the collection `articles`, name the first string field `title`, and select **Draft / publish workflow**. Click **Preview migration**, then **Apply migration**.
3. Open **articles** in the sidebar, create an item titled `Hello Contentera`, and click **Publish** in its editor. Confirm publication.
4. Under **Roles & permissions**, open **Permissions** for **Public**. Enable **read** on **articles** and save. This grants anonymous readers access to published articles.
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
| `just dev-up` / `just dev-down` | Start / stop PostgreSQL with docker compose (`just dev-up-bus` adds NATS and Valkey, unused by the server for now; `just dev-up-app` also runs the server image) |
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
| `crates/` | Rust workspace: `contentera-server` (binary, REST, enforcement) and the libraries `contentera-core`, `contentera-db`, `contentera-schema`, `contentera-query`, `contentera-auth`; `crates/scripts/test-pg.sh` starts a PostgreSQL for the tests |
| `admin/` | Svelte 5 + SvelteKit admin SPA (pnpm), built as a static site |
| `sdks/js/` | `@contentera/client`: TypeScript client and `contentera codegen` type generator |
| `docs/` | Quickstart, configuration, architecture overview, roadmap, API contracts and ADRs |
| `infra/` | docker-compose, server Dockerfile, local PostgreSQL helper script |
| `conformance/` | Cross-protocol conformance suite: every scenario through REST, GraphQL and SOAP, with a generated report ([conformance/README.md](conformance/README.md)) |

The stack: Rust, PostgreSQL 16, Svelte 5 / SvelteKit (admin, pnpm). NATS JetStream and Valkey
are part of the design (ADR-004) and the compose file, but the server does not use them yet.

## Documentation

The documentation links below require access to the private [contentera-plan repository](https://github.com/AIBits-team/contentera-plan). Contributors can check it out locally with `git clone https://github.com/AIBits-team/contentera-plan.git docs`.

- [Quickstart](https://github.com/AIBits-team/contentera-plan/blob/main/quickstart.md)
- [Configuration reference](https://github.com/AIBits-team/contentera-plan/blob/main/configuration.md)
- [Architecture overview](https://github.com/AIBits-team/contentera-plan/blob/main/architecture-overview.md)
- HTTP API: [schema endpoints](https://github.com/AIBits-team/contentera-plan/blob/main/api-phase0.md), [auth, items, administration, OpenAPI](https://github.com/AIBits-team/contentera-plan/blob/main/api-phase1.md)
- [Resilience and the chaos suite](https://github.com/AIBits-team/contentera-plan/blob/main/resilience.md)
- [Roadmap](https://github.com/AIBits-team/contentera-plan/blob/main/roadmap.md)
- [Architecture decision records](https://github.com/AIBits-team/contentera-plan/blob/main/adr/README.md)
- [Admin UI](admin/README.md) and [JavaScript SDK](sdks/js/README.md)

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).
