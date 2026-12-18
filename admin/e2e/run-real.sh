#!/usr/bin/env bash
# Boot a throw-away PostgreSQL 16 and contentera-server, then run the real-server browser e2e (e2e/real.mjs).
#
#   pnpm smoke:real:boot            (from admin/)
#
# Everything is configurable through the environment; the defaults pick ports and paths that do not collide
# with `crates/scripts/test-pg.sh` defaults (5433):
#   REAL_PG_PORT (5441)  REAL_PG_DIR (/tmp/contentera-pg-realE2E)  REAL_PG_SOCK (/tmp/pgsock-realE2E)
#   REAL_SERVER_PORT (8095)  REAL_ADMIN_PORT (5180)  REAL_ACCESS_TTL_SECS (6)
#   CONTENTERA_SERVER_BIN  path of a built contentera-server (default: cargo build into CARGO_TARGET_DIR)
# Every server also gets its own flex database (<db>_flex) for flex and hybrid collections (ADR-008, ADR-023).
#   REAL_OMNI=1  include the local Telegram, Facebook and Mastodon platform tests
#   REAL_KEEP=1  leave postgres running afterwards
# Postgres and the server are stopped on exit (also on failure) and the database is dropped.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
admin="$(cd "$here/.." && pwd)"
repo="$(cd "$admin/.." && pwd)"

export PGPORT="${REAL_PG_PORT:-5441}"
export PGDATA_DIR="${REAL_PG_DIR:-/tmp/contentera-pg-realE2E}"
export PGSOCKDIR="${REAL_PG_SOCK:-/tmp/pgsock-realE2E}"
server_port="${REAL_SERVER_PORT:-8095}"
admin_port="${REAL_ADMIN_PORT:-5180}"
ttl="${REAL_ACCESS_TTL_SECS:-6}"
db="contentera_real_$$"
admin_email="admin@example.com"
admin_password="real e2e admin password"
pgbin="${PGBIN:-/usr/lib/postgresql/16/bin}"

mkdir -p "$PGSOCKDIR"
chmod 777 "$PGSOCKDIR"
# test-pg.sh runs postgres as the `postgres` user when we are root; it needs to reach the socket directory.
"$repo/crates/scripts/test-pg.sh" start >/dev/null

as_pg() { if [ "$(id -u)" -eq 0 ]; then su postgres -s /bin/bash -c "$*"; else bash -c "$*"; fi; }
as_pg "$pgbin/createdb -h '$PGSOCKDIR' -p $PGPORT -U postgres '$db'"
# The flex database of the first server; the server applies its migrations at startup.
as_pg "$pgbin/createdb -h '$PGSOCKDIR' -p $PGPORT -U postgres '${db}_flex'"

server_pid=""
cleanup() {
  if [ -n "${mock_pid:-}" ]; then
    kill "$mock_pid" 2>/dev/null || true
    rm -f "$mock_log"
  fi
  [ -n "$server_pid" ] && kill "$server_pid" 2>/dev/null || true
  as_pg "$pgbin/dropdb --force --if-exists -h '$PGSOCKDIR' -p $PGPORT -U postgres '$db'" 2>/dev/null || true
  as_pg "$pgbin/dropdb --force --if-exists -h '$PGSOCKDIR' -p $PGPORT -U postgres '${db}_gate3'" 2>/dev/null || true
  as_pg "$pgbin/dropdb --force --if-exists -h '$PGSOCKDIR' -p $PGPORT -U postgres '${db}_flex'" 2>/dev/null || true
  as_pg "$pgbin/dropdb --force --if-exists -h '$PGSOCKDIR' -p $PGPORT -U postgres '${db}_gate3_flex'" 2>/dev/null || true
  if [ "${REAL_KEEP:-0}" != "1" ]; then "$repo/crates/scripts/test-pg.sh" stop >/dev/null 2>&1 || true; fi
}
trap cleanup EXIT

bin="${CONTENTERA_SERVER_BIN:-}"
if [ -z "$bin" ]; then
  (cd "$repo" && cargo build --locked -p contentera-server --bin contentera-server)
  bin="${CARGO_TARGET_DIR:-$repo/target}/debug/contentera-server"
fi

url="http://127.0.0.1:$server_port"
gate3_port="${REAL_GATE3_PORT:-5181}"
log="${REAL_SERVER_LOG:-/tmp/contentera-real-e2e-server.log}"

# start_server <database> [access token ttl in seconds]: boots contentera-server on a database and waits until it is healthy.
start_server() {
  [ -n "$server_pid" ] && kill "$server_pid" 2>/dev/null && wait "$server_pid" 2>/dev/null || true
  DATABASE_URL="postgres://postgres@127.0.0.1:$PGPORT/$1" \
  CONTENTERA_FLEX_DATABASE_URL="postgres://postgres@127.0.0.1:$PGPORT/${1}_flex" \
  CONTENTERA_BIND="127.0.0.1:$server_port" \
  CONTENTERA_ADMIN_EMAIL="$admin_email" \
  CONTENTERA_ADMIN_PASSWORD="$admin_password" \
  CONTENTERA_JWT_SECRET="real-e2e-secret-real-e2e-secret-0123456789" \
  CONTENTERA_CORS_ORIGINS="http://127.0.0.1:$admin_port,http://127.0.0.1:$gate3_port" \
  CONTENTERA_ACCESS_TOKEN_TTL_SECS="${2:-$ttl}" \
  CONTENTERA_LOGIN_MAX_FAILURES=3 \
  CONTENTERA_LOGIN_BASE_DELAY_SECS=3 \
    "$bin" >"$log" 2>&1 &
  server_pid=$!
  for _ in $(seq 1 100); do
    curl -sf "$url/health" >/dev/null 2>&1 && break
    kill -0 "$server_pid" 2>/dev/null || { echo "server died:"; tail -20 "$log"; exit 1; }
    sleep 0.2
  done
  curl -sf "$url/health" >/dev/null || { echo "server did not come up:"; tail -20 "$log"; exit 1; }
}

if [ "${REAL_OMNI:-0}" = 1 ]; then
  (cd "$repo" && cargo build --locked -p contentera-omni --features test-support --example mock_platforms)
  mock_log="$(mktemp)"
  "${CARGO_TARGET_DIR:-$repo/target}/debug/examples/mock_platforms" >"$mock_log" 2>&1 &
  mock_pid=$!
  for _ in $(seq 1 100); do
    grep -q '^Mastodon ' "$mock_log" && break
    sleep .1
  done
  CONTENTERA_OMNI_TELEGRAM_API_BASE="$(awk '/^Telegram / {print $3}' "$mock_log")"
  CONTENTERA_OMNI_FACEBOOK_GRAPH_BASE="$(awk '/^Facebook / {print $3}' "$mock_log")"
  REAL_OMNI_MASTODON="$(awk '/^Mastodon / {print $3}' "$mock_log")"
  for base in "$CONTENTERA_OMNI_TELEGRAM_API_BASE" "$CONTENTERA_OMNI_FACEBOOK_GRAPH_BASE" "$REAL_OMNI_MASTODON"; do
    [[ "$base" =~ ^http://127\.0\.0\.1:[0-9]+$ ]] || { echo "Expected local platform mock"; exit 1; }
  done
  CONTENTERA_OMNI_SECRET_KEY="$(openssl rand -base64 32)"
  export CONTENTERA_OMNI_SECRET_KEY CONTENTERA_OMNI_TELEGRAM_API_BASE CONTENTERA_OMNI_FACEBOOK_GRAPH_BASE
  export REAL_OMNI_MASTODON CONTENTERA_OMNI_ALLOW_INSECURE_URLS=true CONTENTERA_OMNI_POLL_SECS=1
fi
start_server "$db"

cd "$admin"
CONTENTERA_URL="$url" \
CONTENTERA_ADMIN_EMAIL="$admin_email" \
CONTENTERA_ADMIN_PASSWORD="$admin_password" \
REAL_ADMIN_PORT="$admin_port" \
REAL_ACCESS_TTL_SECS="$ttl" \
REAL_LOGIN_MAX_FAILURES=3 \
  pnpm smoke:real

# Roadmap exit gate 3 (docs/roadmap.md): the agent panel, the review screen and a non-administrator approver, on a
# fresh database (e2e/gate3.mjs sets up its own collection, roles, people and agent through the REST API).
as_pg "$pgbin/createdb -h '$PGSOCKDIR' -p $PGPORT -U postgres '${db}_gate3'"
as_pg "$pgbin/createdb -h '$PGSOCKDIR' -p $PGPORT -U postgres '${db}_gate3_flex'"
start_server "${db}_gate3" 900
cd "$admin"
CONTENTERA_URL="$url" \
CONTENTERA_ADMIN_EMAIL="$admin_email" \
CONTENTERA_ADMIN_PASSWORD="$admin_password" \
REAL_ADMIN_PORT="$gate3_port" \
  pnpm smoke:gate3:real
