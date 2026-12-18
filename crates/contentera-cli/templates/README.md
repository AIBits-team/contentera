# Contentera plugin

Install the Contentera CLI. For Rust run `rustup target add wasm32-unknown-unknown`.
JavaScript uses Node 22.18+ and npm. Review sources and dependencies before building.
Build scripts execute locally outside the guest sandbox.

Edit `src/handler.rs` (Rust) or `plugin.js` (JavaScript) and set the sample input and
expected output in `plugin.json`. Keep the manifest grants as narrow as possible.

```sh
contentera plugin build
contentera plugin pack
```

Packing runs the example through the Contentera host. Review `dist/install.json`
before submitting it to POST /change-sets with an administrator session.
For a sha256 reference, provision the matching digest-named file from `dist`
in the operator-managed CONTENTERA_PLUGIN_ARTIFACT_DIR on every server first.
Only approve reviewed code. The webhook sample prepares JSON for a trusted sender.
Guest networking is disabled.
