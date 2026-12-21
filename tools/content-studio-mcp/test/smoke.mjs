import { connect } from './client.mjs';
import assert from 'node:assert/strict';
const client = await connect();
let runId,
  revision,
  seq = 0;
async function call(tool, params = {}) {
  const args = { ...params };
  if (runId) args.runId = runId;
  if (['plan', 'control', 'edit', 'follow'].includes(tool)) args.expectedRevision = revision;
  if (tool === 'start' || args.expectedRevision !== undefined) args.operationId = 'op-' + ++seq;
  const result = await client.callTool({ name: 'studio_' + tool, arguments: args });
  if (result.isError) throw Error(tool + ' ' + (params.action ?? '') + ' ' + result.content[0].text);
  const s = result.structuredContent;
  revision = s.revision ?? revision;
  if (tool !== 'status') console.log(tool, params.action ?? '', s.phase ?? s.checks ?? s.localAI);
  return s;
}
async function until(phase) {
  const end = Date.now() + 300000;
  let afterEvent = 0;
  while (Date.now() < end) {
    const s = await call('status', { afterEvent, waitMs: 3000 });
    afterEvent = s.lastEvent;
    if (s.phase === phase) return s;
    if (s.phase === 'failed') throw Error('Generation failed after ' + s.modelRequests + ' requests');
  }
  throw Error('Timed out');
}
try {
  const mode = process.argv[2] ?? 'fixture';
  const pre = await call('preflight');
  if (mode === 'live') assert.ok(pre.localAI);
  runId = (
    await call('start', {
      mode,
      brief:
        'Create a boutique walking tour site named Cedar Trails with exactly three pages named Home, Tours and About. Use concise prose about Kyoto hikes. Use two Card widgets on each page.'
    })
  ).runId;
  const plan = await until('awaiting_approval');
  assert.equal(plan.pages.length, 3);
  await call('plan', { changes: [{ page: 1, destination: 2 }], approve: true });
  if (mode === 'retry-fixture') {
    await until('failed');
    await call('control', { action: 'resume' });
  }
  await until('ready');
  await call('control', { action: 'preview', page: 1 });
  const info = await call('inspect', { screenshot: true });
  assert.ok(info.info.grids.length >= 3);
  await call('control', { action: 'openStudio' });
  await call('control', { action: 'editPage', page: 1 });
  const before = await call('inspect');
  await call('edit', { action: 'heading', widget: 2, text: 'Hand edited' });
  assert.ok((await call('check', { contains: 'Hand edited' })).checks.contains);
  await call('edit', { action: 'resize', divider: 1, tracks: 1 });
  assert.notDeepEqual((await call('inspect')).info.grids, before.info.grids);
  await call('edit', { action: 'undo' });
  await call('edit', { action: 'drag', widget: 2, cell: 3 });
  await call('edit', { action: 'undo' });
  await call('control', { action: 'visit' });
  await call('follow', { page: 2, via: 'button' });
  for (const viewport of ['desktop', 'tablet', 'phone'])
    assert.ok((await call('check', { viewport, pageCount: 3 })).passed);
  const report = await call('finish');
  assert.equal(report.blockedWrites, 0);
  console.log('PASS', mode, report.modelRequests);
} finally {
  await client.close();
}
