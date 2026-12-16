#!/usr/bin/env bash
# Run against a fresh PostgreSQL 16 instance. Only the JSON report goes to stdout.
set -euo pipefail
cd "$(dirname "$0")/.."
mode=${1:-smoke}
case "$mode" in
  smoke|full) ;;
  *) echo 'Usage: bash bench/run.sh [smoke|full]' >&2; exit 2 ;;
esac

cargo build --locked --release -p contentera-server >&2
export CONTENTERA_ADMIN_EMAIL=benchmark@example.com
CONTENTERA_ADMIN_PASSWORD=$(openssl rand -hex 24)
export CONTENTERA_ADMIN_PASSWORD
CONTENTERA_JWT_SECRET=$(openssl rand -hex 32)
export CONTENTERA_JWT_SECRET
export CONTENTERA_BIND="127.0.0.1:${BENCH_PORT:-18880}"
export RUST_LOG=warn
# BENCH_DATABASE_URL points at an existing, empty PostgreSQL 16 database instead of
# starting a container (for hosts without Docker).
db=
if [[ -z "${BENCH_DATABASE_URL:-}" ]]; then
  db=$(docker run -d --rm -p 127.0.0.1::5432 -e POSTGRES_PASSWORD="$CONTENTERA_ADMIN_PASSWORD" postgres:16)
fi
cleanup() {
  if [[ -n "${server_pid:-}" ]]; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" || true
  fi
  if [[ -n "$db" ]]; then docker stop "$db" >/dev/null; fi
}
trap cleanup EXIT
if [[ -n "$db" ]]; then
  port=$(docker port "$db" 5432/tcp)
  export DATABASE_URL="postgres://postgres:$CONTENTERA_ADMIN_PASSWORD@$port/postgres"
  for attempt in {1..60}; do
    if docker exec "$db" pg_isready -h 127.0.0.1 -U postgres -q; then break; fi
    if [[ "$attempt" == 60 ]]; then echo 'PostgreSQL startup timed out' >&2; exit 1; fi
    sleep 1
  done
else
  export DATABASE_URL="$BENCH_DATABASE_URL"
fi
"${CARGO_TARGET_DIR:-target}/release/contentera-server" >&2 &
server_pid=$!
for attempt in {1..60}; do
  kill -0 "$server_pid"
  if curl -fs "http://$CONTENTERA_BIND/ready" >/dev/null; then break; fi
  if [[ "$attempt" == 60 ]]; then echo 'Server startup timed out' >&2; exit 1; fi
  sleep 1
done
BENCH_COMMIT=$(git rev-parse HEAD)
export BENCH_COMMIT
node bench/run.mjs "$mode"
