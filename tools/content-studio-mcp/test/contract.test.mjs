import test from 'node:test';
import assert from 'node:assert/strict';
import { permitted, origin } from '../browser.mjs';
import { Sessions } from '../session.mjs';
import { connect } from './client.mjs';

test('restrict browser calls', () => {
  assert.ok(permitted(origin + '/website', 'GET'));
  assert.ok(permitted(origin + '/api/agent/model', 'POST'));
  for (const path of ['/api/items/studio_sites', '/api/publish', '/api/secrets', '/_app/foo']) {
    for (const method of ['POST', 'PATCH', 'DELETE', 'PUT'])
      assert.equal(permitted(origin + path, method), false);
  }
  for (const url of ['https://example.org/website', 'http://localhost:8082/website', origin + '/api/secrets'])
    assert.equal(permitted(url, 'GET'), false);
});
test('stdio discovery and validation', async (t) => {
  const client = await connect();
  t.after(() => client.close());
  const { tools } = await client.listTools();
  assert.equal(tools.length, 13);
  for (const tool of tools) assert.match(tool.name, /^studio_/);
  for (const [name, args] of [
    ['studio_deployment_status', { path: '//example.org' }],
    ['studio_deployment_status', { path: '/../admin' }],
    ['studio_start', { brief: ' ', operationId: 'bad' }],
    ['studio_control', { action: 'publish' }],
    ['studio_live_propose', {room:'4a8a2ca1-1c5e-4c53-a94f-95705e265aa1',revision:0,widget:'hero',operation:'publish'}],
    ['studio_status', { runId: '4a8a2ca1-1c5e-4c53-a94f-95705e265aa1' }]
  ]) {
    const response = await client.callTool({ name, arguments: args });
    assert.equal(response.isError, true);
  }
});
test('retries, stale writes and run isolation', async (t) => {
  const sessions = new Sessions();
  t.after(() => clearInterval(sessions.timer));
  const args = { operationId: 'start', brief: 'test' };
  sessions.run = {
    id: 'one',
    startId: 'start',
    startArgs: JSON.stringify(args),
    initial: { revision: 0 },
    operations: new Map(),
    revision: 1
  };
  assert.deepEqual(await sessions.call('studio_start', args), { revision: 0 });
  await assert.rejects(sessions.call('studio_start', { ...args, brief: 'changed' }), /conflict/);
  await assert.rejects(
    sessions.call('studio_edit', { runId: 'one', operationId: 'edit', expectedRevision: 0 }),
    /Stale/
  );
  await assert.rejects(sessions.call('studio_finish', { runId: 'other' }), /Unknown/);
});
