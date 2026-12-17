# Flex gRPC

The [v1 contract](proto/flex.proto) exposes the public Flex storage API over a local
socket or loopback TCP. The Rust client is `contentera_flex_grpc::v1::flex_client::FlexClient`.
Cargo generates the client and server with protox and Tonic. No system protoc is needed.

## Trust boundary

Use this service only from trusted backend processes. The bearer token grants full
registry access, including collection deletion. The calling enforcement layer supplies
the permission scope, user and role for each operation. A caller can explicitly send
`{}` for unrestricted access. Keep this credential away from browsers and end users.
Both transports are plaintext. Do not forward the port or expose it through a proxy.

Use a separate Flex database. Startup runs Flex migrations by default. Pointing it
at the main CMS database would mix unrelated migration histories. Registry updates
use PostgreSQL notifications and a TTL cache. Pools with one connection use TTL alone.

## Run locally

From the workspace root, set the URL of an existing Flex database and start the binary.

```sh
export CONTENTERA_FLEX_DATABASE_URL='postgres://localhost/contentera_flex'
export CONTENTERA_FLEX_GRPC_TOKEN="$(openssl rand -hex 32)"
export CONTENTERA_FLEX_GRPC_LISTEN=127.0.0.1:50051
cargo run --locked -p contentera-flex-grpc
```

TCP defaults to `127.0.0.1:50051`. For Unix sockets, use a private directory
and set `CONTENTERA_FLEX_GRPC_LISTEN=unix:/path/to/private/flex.sock`.
The server creates a mode 0600 socket, refuses existing paths and removes its socket
on normal shutdown. The token must contain at least 32 visible ASCII characters.

Run the following in a shell with the same token. Supply the proto explicitly
because the server does not enable reflection.

```sh
grpcurl -plaintext -expand-headers \
  -H 'authorization: Bearer ${CONTENTERA_FLEX_GRPC_TOKEN}' \
  -import-path crates/contentera-flex-grpc/proto -proto flex.proto \
  -d '{}' 127.0.0.1:50051 contentera.flex.v1.Flex/ListCollections
```

For Unix sockets add `-unix` and replace the address with the socket path.

## Calls

- `ListCollections`, `GetCollection`, `CreateCollection`, `UpdateCollection` and
  `DropCollection` manage Flex collections. Omitted creation flags use engine defaults.
- `DefineAttribute`, `AlterAttribute`, `RetireAttribute` and `AttributeHistory` manage
  versioned attributes. Value types use Contentera field names such as `string` and
  `uuid`. Omit a patch field to keep it. Use `clearDefault: {}` to remove a default.
- `Execute` takes the [operation and scope](../contentera-query/src/ir.rs) as JSON
  strings to preserve integer precision and dynamic field types. Supply optional
  UUIDs in `userId` and `roleId` for dynamic variables. The server supplies the time.
  Each result row is a JSON string in `rowsJson`. Reads can request `totalCount`.

For example, pass this body to `contentera.flex.v1.Flex/Execute` for an existing
collection with a title attribute.

```json
{
  "operationJson": "{\"op\":\"read\",\"collection\":\"notes\",\"fields\":[\"title\"],\"total_count\":true}",
  "scopeJson": "{\"readable_fields\":[\"title\"]}"
}
```

Missing credentials return `Unauthenticated`. Invalid inputs return `InvalidArgument`.
Engine errors carry stable codes in the gRPC status message. Unknown collections and
fields return `NotFound`, forbidden fields return `PermissionDenied`, conflicts return
`AlreadyExists` and database errors return `Unavailable`. A failed connection may
leave a write outcome unknown. Avoid automatically replaying writes.

## Verify

Set `TEST_DATABASE_URL` to a PostgreSQL 16 test server with database creation rights.
Run `cargo test --locked -p contentera-flex-grpc` for TCP and, on Unix, socket coverage.
For the CLI smoke test, set `CONTENTERA_FLEX_DATABASE_URL` to an empty disposable
database, run `cargo build --locked -p contentera-flex-grpc`, then run
`bash crates/contentera-flex-grpc/smoke.sh`. The script needs grpcurl and OpenSSL.
