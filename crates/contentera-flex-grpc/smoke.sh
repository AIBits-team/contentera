#!/usr/bin/env bash
# Run from the workspace root against an empty, disposable Flex database.
set -euo pipefail
: "${CONTENTERA_FLEX_DATABASE_URL:?set a disposable Flex database URL}"
work=$(mktemp -d /tmp/contentera-grpc.XXXXXXXX)
export CONTENTERA_FLEX_GRPC_LISTEN="unix:$work/flex.sock"
CONTENTERA_FLEX_GRPC_TOKEN=$(openssl rand -hex 32)
export CONTENTERA_FLEX_GRPC_TOKEN
target/debug/contentera-flex-grpc &
pid=$!
cleanup() {
    kill "$pid" 2>/dev/null || true
    wait "$pid" || true
    rmdir "$work"
}
trap cleanup EXIT
for _ in {1..100}; do
    kill -0 "$pid"
    if [[ -S "$work/flex.sock" ]]; then break; fi
    sleep 0.1
done
call_flex() {
    grpcurl -plaintext -unix -max-time 10 -expand-headers \
        -H 'authorization: Bearer ${CONTENTERA_FLEX_GRPC_TOKEN}' \
        -import-path crates/contentera-flex-grpc/proto -proto flex.proto \
        -d "$2" "$work/flex.sock" "contentera.flex.v1.Flex/$1"
}
call_flex CreateCollection '{"name":"smoke"}'
call_flex Execute '{"operationJson":"{\"op\":\"create\",\"collection\":\"smoke\",\"items\":[{\"title\":\"grpc-ok\"}]}","scopeJson":"{}"}'
call_flex Execute '{"operationJson":"{\"op\":\"read\",\"collection\":\"smoke\"}","scopeJson":"{}"}' | grep -F 'grpc-ok'
call_flex DropCollection '{"name":"smoke"}'
