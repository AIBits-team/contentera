// Run against the local Compose overlay. Only read dashboard and query APIs.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { setTimeout as sleep } from 'node:timers/promises';

const password = process.env.GRAFANA_ADMIN_PASSWORD;
assert(password, 'Set GRAFANA_ADMIN_PASSWORD');
const base = 'http://127.0.0.1:' + (process.env.GRAFANA_PORT || 3000);
const expected = JSON.parse(await readFile(new URL('./contentera.json', import.meta.url), 'utf8'));

async function get(path) {
  const response = await fetch(base + '/api/' + path, {
    signal: AbortSignal.timeout(5000),
    redirect: 'error',
    headers: { Authorization: 'Basic ' + Buffer.from('admin:' + password).toString('base64') }
  });
  assert(response.ok, path + ' returned ' + response.status);
  return response.json();
}

async function verify() {
  const { dashboard } = await get('dashboards/uid/' + expected.uid);
  assert.equal(dashboard.panels.length, expected.panels.length);
  let count = 0;
  for (const source of expected.panels) {
    const panel = dashboard.panels.find(p => p.id === source.id);
    assert.equal(panel.title, source.title);
    assert.equal(panel.datasource.uid, source.datasource.uid);
    assert.deepEqual(panel.targets.map(t => t.expr), source.targets.map(t => t.expr));
    for (const { expr } of panel.targets) {
      const prefix = 'datasources/proxy/uid/' + panel.datasource.uid;
      const reply = await get(prefix + '/api/v1/query?' + new URLSearchParams({ query: expr }));
      assert.equal(reply.status, 'success', expr);
      assert.equal(reply.data.result.length, 1, expr + ' expected one series');
      const value = Number(reply.data.result[0].value[1]);
      assert(Number.isFinite(value), expr);
      if (expr.startsWith('up{')) assert.equal(value, 1, 'Scrape failed');
      count++;
    }
  }
  console.log('Verified', dashboard.panels.length, 'panels and', count, 'live queries');
}

// Allow provisioning and two scrape cycles for rates.
const deadline = Date.now() + 60000;
for (;;) {
  try {
    await verify();
    break;
  } catch (err) {
    if (Date.now() >= deadline) throw err;
    await sleep(2500);
  }
}
