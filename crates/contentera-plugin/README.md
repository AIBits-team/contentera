# Contentera WebAssembly plugin host

Build a binary WebAssembly **component** against [the versioned WIT world](wit/plugin.wit).
The component exports `invoke(kind, input)`. Input and output are UTF-8 JSON strings.
The host passes only the explicit input and the selected extension kind.
An optional `caller-id` import returns the caller's UUID string when granted.
Unknown imports fail linking. A denied call traps.

| Extension in the manifest and HTTP API | Result |
|---|---|
| `item_hook` | JSON supplied to the caller for review |
| `field_validator` | JSON boolean |
| `endpoint` | JSON response value |
| `capability_provider` | JSON returned to the caller |

These are explicit calls by a signed-in administrator. Installation does not attach
automatic write hooks, register MCP tools, create public routes or grant network access.
Keep credentials and private data out of components, manifests and proposals.

## Try the sample

Run from the workspace root. The first command exercises the sandbox. The second
requires a disposable PostgreSQL server with database creation rights in
`TEST_DATABASE_URL`. It compiles [echo.wat](examples/echo.wat), exercises approval
and invocation over REST, then removes the installation.

```sh
cargo test --locked -p contentera-plugin
cargo test --locked -p contentera-server --test change_sets plugin_install_invoke_and_remove_require_approval
```

For manual testing, compile the sample with `wasm-tools parse crates/contentera-plugin/examples/echo.wat -o echo.wasm`.
Use standard Base64 of the binary for `component`. Authenticate with an administrator
session JWT. Submit a single operation to `POST /change-sets`.

```json
{
  "title": "Install echo",
  "ops": [{
    "kind": "plugin_install",
    "package": {
      "name": "echo",
      "extensions": ["endpoint"],
      "caller_id": false,
      "component": "<base64>"
    }
  }]
}
```

Names accept 1–64 lowercase ASCII letters, digits or hyphens. Review the component
source and requested grants. Planning compiles and links the guest without starting
it. Approve with `POST /change-sets/{id}/approve` and an empty JSON object.
Only the committed installation becomes visible. Call `POST /plugins/echo/invoke`
with `{"kind":"endpoint","input":{"hello":123}}` and expect `{"data":{"hello":123}}`.

To remove it, submit and approve a new change set with one operation
`{"kind":"plugin_remove","name":"echo","installation":"<install change-set UUID>"}`.
The ID prevents a stale removal from targeting a replacement. In-flight calls may
finish. A name can be reused after removal. Both operations require explicit
approval and have no automatic undo.

## Resource boundaries

Each invocation gets a fresh store, two million fuel units, one memory of up to
8 MiB, eight core instances and four tables of up to 4,096 entries each. Limits
apply before guest initialization. Inputs and results are limited to 64 KiB each.
The host accepts components up to 512 KiB and runs up to two blocking jobs per
process. A busy host returns 503 on invocation. Guest traps and bad output return
422 without exposing a runtime backtrace.

Fuel meters guest execution. Compilation runs in the server process and has no
separate CPU or memory quota. Limit installations to reviewed artifacts.
Upgrade every node before proposing a code change. Older nodes cannot decode
the new risk and operation kinds.
