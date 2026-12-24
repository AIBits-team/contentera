# syntax=docker/dockerfile:1.7
#
# Build from the repository root. The runtime serves the API and the static admin.
# 1.95 is the workspace `rust-version` (and the highest MSRV among the dependencies).
# rust-toolchain.toml is deliberately not copied: it says "stable" and would make rustup
# download another toolchain inside the build.
ARG RUST_VERSION=1.95
ARG DEBIAN_RELEASE=bookworm
# The newest PostgreSQL whose databases can be backed up; older ones work too.
ARG PG_CLIENT_VERSION=18

# ---------------------------------------------------------------------------
# 1. Build
# ---------------------------------------------------------------------------
FROM node:22-bookworm-slim AS admin
WORKDIR /admin
COPY admin/package.json admin/pnpm-lock.yaml ./
RUN corepack enable && pnpm install --frozen-lockfile --ignore-scripts
COPY admin/ ./
RUN VITE_CONTENTERA_URL=/api pnpm build

FROM admin AS render-build
ENV ASTRO_TELEMETRY_DISABLED=1
RUN node render/builder.mjs

RUN mkdir /sharp && cp package.json pnpm-lock.yaml /sharp/ && cd /sharp && pnpm install --prod --frozen-lockfile --ignore-scripts
FROM node:22-bookworm-slim AS delivery
WORKDIR /app
RUN mkdir /releases /themes && chown node:node /releases /themes
# Wrangler uploads websites to Cloudflare. Its 115 MB local runtime is only for development, so it is emptied.
RUN npm install -g wrangler@4.54.0 --omit=dev --no-audit --no-fund \
    && for f in /usr/local/lib/node_modules/wrangler/node_modules/@cloudflare/workerd-*/bin/workerd; do : > "$f"; done \
    && rm -rf /root/.npm
COPY --from=render-build /sharp/node_modules ./node_modules
COPY --from=render-build /admin/build-render ./build-render
COPY admin/render ./render
COPY admin/package.json ./
USER node
CMD ["node","render/server.mjs"]

# The Astro engine is finished when it is built, so its image needs only Node.
FROM node:22-bookworm-slim AS astro
WORKDIR /app
COPY --from=render-build /admin/build-render/astro ./build-render/astro
COPY admin/render/astro/server.mjs ./render/astro/
COPY admin/package.json ./
USER node
CMD ["node","render/astro/server.mjs"]

# The closed builder for website themes. It compiles themes, so it needs Astro itself, but nothing else of ours.
FROM node:22-bookworm-slim AS themes
WORKDIR /app
COPY admin/render/themes/package.json admin/render/themes/pnpm-lock.yaml ./
RUN corepack enable && pnpm install --prod --frozen-lockfile --ignore-scripts && rm -rf /root/.cache /root/.local/share/pnpm
COPY admin/render/themes ./render/themes
# The socket file is here. A new volume takes the owner from this directory.
RUN mkdir /themes && chown node:node /themes
USER node
CMD ["node","render/themes/server.mjs"]

# The earlier name of this image, for installations that use infra/hosting.yml.
FROM delivery AS cloudflare

FROM rust:${RUST_VERSION}-slim-${DEBIAN_RELEASE} AS builder
# The gateway's libz-ng-sys build needs CMake and a C++ toolchain.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake g++ make \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
# Workspace members must exist for cargo to load the workspace, even though only contentera-server and
# contentera-gateway are built. crates/ includes crates/contentera-gateway.
COPY conformance/ conformance/
COPY evals/Cargo.toml evals/Cargo.toml
COPY evals/src/ evals/src/
ARG CONTENTERA_RELEASE_VERSION
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked -p contentera-server -p contentera-gateway \
    && cp target/release/contentera-server /contentera-server \
    && cp target/release/contentera-gateway /contentera-gateway

# ---------------------------------------------------------------------------
# 2. Runtime
# ---------------------------------------------------------------------------
# pg_dump and pg_restore for the backups. They may not be older than the database they read, and
# Debian's own are (15), so they come from PostgreSQL's image for the same Debian release.
FROM postgres:${PG_CLIENT_VERSION}-${DEBIAN_RELEASE} AS pg-client
RUN mkdir /client && cd /client \
    && cp -L "/usr/lib/postgresql/${PG_MAJOR}/bin/pg_dump" "/usr/lib/postgresql/${PG_MAJOR}/bin/pg_restore" . \
    && cp -L /usr/lib/*-linux-gnu/libpq.so.5 .

FROM debian:${DEBIAN_RELEASE}-slim AS runtime
# Those after `tini` are what the PostgreSQL programs need.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl tini \
        libgssapi-krb5-2 libldap-2.5-0 liblz4-1 libssl3 libzstd1 zlib1g \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 contentera \
    && useradd --system --uid 10001 --gid contentera --home-dir /nonexistent \
        --no-create-home --shell /usr/sbin/nologin contentera \
    && install -d -o contentera -g contentera -m 0700 /var/lib/contentera/backups

COPY --from=pg-client /client/libpq.so.5 /usr/local/lib/
COPY --from=pg-client /client/pg_dump /client/pg_restore /usr/local/bin/
RUN ldconfig && pg_dump --version && pg_restore --version

COPY --from=builder /contentera-server /usr/local/bin/contentera-server
# The gateway in front of split roles (ADR-029); run it with
# `--entrypoint /usr/local/bin/contentera-gateway` (or the `gateway` target below).
COPY --from=builder /contentera-gateway /usr/local/bin/contentera-gateway

# Inside a container the server must listen on all interfaces (its default is 127.0.0.1:8080).
COPY --from=admin /admin/build/ /opt/contentera/admin/
ENV CONTENTERA_BIND=0.0.0.0:8080 CONTENTERA_ADMIN_BIND=0.0.0.0:8081 CONTENTERA_ADMIN_DIR=/opt/contentera/admin
EXPOSE 8080 8081

# Numeric ids so orchestrators can verify "runs as non-root" (matches the useradd above).
USER 10001:10001
# /health is open (no authentication) and does not touch the database; /ready also checks it.
HEALTHCHECK --interval=10s --timeout=3s --start-period=15s --retries=5 \
    CMD ["sh", "-c", "curl -fsS http://127.0.0.1:${CONTENTERA_BIND##*:}/health"]
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/contentera-server"]

# ---------------------------------------------------------------------------
# 3. Gateway (optional target: docker build --target gateway)
# ---------------------------------------------------------------------------
FROM runtime AS gateway
ENV CONTENTERA_GATEWAY_LISTEN=0.0.0.0:8080
HEALTHCHECK --interval=10s --timeout=3s --start-period=5s --retries=5 \
    CMD ["curl", "-fsS", "http://127.0.0.1:8080/health"]
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/contentera-gateway"]

# The server image stays the default target.
FROM runtime
