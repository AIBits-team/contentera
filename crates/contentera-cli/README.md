# Contentera plugin SDK

Install from the Contentera checkout with Rust 1.94 or later. Rust guests need the
WebAssembly target. The JavaScript example needs Node.js 22.18+ and npm.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked --path crates/contentera-cli
cd "$(mktemp -d)"
contentera plugin new my-slug --template slug
cd my-slug
contentera plugin build
contentera plugin pack
```

Use a new destination name consisting of 1–64 lowercase ASCII letters, hyphens
or digits. The CLI creates one directory in the current directory and refuses to
overwrite existing projects. Generated sources include the WIT contract and
dependency lockfile. They have no checkout-relative build dependencies.

| Template | Language | Grant | Example |
|---|---|---|---|
| `slug` (default) | Rust | `item_hook` | Turn a title into a lowercase slug |
| `validator` | Rust | `field_validator` | Reject blank strings |
| `webhook` | JavaScript | `endpoint` | Prepare an article event for a trusted sender |

For the other examples run `contentera plugin new my-validator --template validator`
or `contentera plugin new my-webhook --template webhook` from the parent directory.
Build and pack inside each project. Run `contentera plugin --help` for syntax.

## Develop and test

Edit `src/handler.rs` or `plugin.js` and the input and expected JSON in
`plugin.json`. The manifest selects extension grants and optional caller ID access.
Keep permissions minimal. The test uses a zero UUID as its caller.
Run build again after source changes. Rust builds use wit-bindgen and wit-component.
JavaScript builds run npm ci and componentize-js with WASI features disabled.
Review dependencies and build scripts first. They run locally outside the guest sandbox.

Build produces `dist/plugin.wasm`. Pack tests that binary against the Contentera
host, checks the sample result and writes a single Code change-set proposal to
`dist/install.json`. Neither command contacts a Contentera server.
CI runs [smoke.sh](smoke.sh) with the release CLI on PATH in a temporary directory.

## Submit for review

1. Inspect the source, digest and requested grants. Components up to 512 KiB are
   embedded directly in the proposal. Larger components require [operator provisioning](../contentera-plugin/README.md#operator-provisioned-components).
2. Submit `dist/install.json` to `POST /change-sets` using an administrator session.
   Review and explicitly approve the proposal. Test `POST /plugins/{name}/invoke`
   with the manifest's test kind and input.
3. Retain the change-set ID for a future [removal](../contentera-plugin/README.md).
   The webhook example returns an event body. Sending it requires a separately
   authorized delivery service. It performs no outbound request.
