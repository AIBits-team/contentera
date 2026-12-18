#!/usr/bin/env bash
# Run outside the workspace to catch missing template files and path dependencies.
set -euo pipefail
cli="$(command -v contentera)"
cd "$(mktemp -d)"
echo "Checking generated projects in $PWD"
for template in slug validator webhook; do
  "$cli" plugin new "$template" --template "$template"
  (
    cd "$template"
    "$cli" plugin build
    "$cli" plugin pack
    node --input-type=module <<'JS'
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
const manifest = JSON.parse(readFileSync('plugin.json'));
const [op] = JSON.parse(readFileSync('dist/install.json')).ops;
assert.equal(op.kind, 'plugin_install');
assert.equal(op.package.name, manifest.name);
assert.deepEqual(op.package.extensions, manifest.extensions);
assert.equal(op.package.caller_id, false);
const bytes = readFileSync('dist/plugin.wasm');
if (manifest.language === 'javascript') {
  const hash = createHash('sha256').update(bytes).digest('hex');
  assert.equal(op.package.component, 'sha256:' + hash);
  assert.deepEqual(readFileSync('dist/' + hash + '.wasm'), bytes);
} else {
  assert.deepEqual(Buffer.from(op.package.component, 'base64'), bytes);
}
JS
  )
done
if "$cli" plugin new slug; then echo 'overwrote an existing project' >&2; exit 1; fi
if "$cli" plugin new ../invalid; then echo 'accepted a path as a name' >&2; exit 1; fi
cd validator
node -e 'const m = require("./plugin.json"); m.test.expected = true; require("node:fs").writeFileSync("plugin.json", JSON.stringify(m))'
if "$cli" plugin pack; then echo 'unexpected sample result passed' >&2; exit 1; fi
test ! -e dist/install.json
