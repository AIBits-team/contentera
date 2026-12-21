import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import { plan, compile, starter } from '../build-render/compiler.js';
import { LocalTarget } from './target.mjs';
test('server output shares layout, escapes copy and skips static runtime', () => {
  const site = starter();
  site.pages[0].blocks[0].heading = '<b>travel</b>';
  const files = compile(plan(site), { images: {}, stories: [] }, 'runtime.mjs');
  assert.match(files['/'], /&lt;b>/);
  assert.match(files['/'], /href="\/guides"/);
  assert.doesNotMatch(files['/'], /<script|Loading stories/);
  site.pages[0].blocks[0].kind = 'Contact';
  assert.throws(() => plan(site), /dynamic hosting/);
});
test('private render, publication checks, activation, stale builds, recovery and rollback', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-tests-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const site = starter(),
    item = { status: 'draft', document: site, updated_at: '1' };
  const api = createServer((req, res) => {
    if (req.url.startsWith('/items/articles?')) {
      assert.equal(req.headers.authorization, undefined);
      return res.end('{"data":[]}');
    }
    const admin = req.headers.authorization === 'Bearer admin';
    if (!admin && req.headers.authorization !== 'Bearer viewer') {
      res.writeHead(401);
      return res.end();
    }
    if (req.url.endsWith('/publish')) {
      res.writeHead(204);
      return res.end();
    }
    res.end(
      JSON.stringify({ data: req.url === '/users/me' ? { id: 'owner', app_access: true, admin } : item })
    );
  }).listen(0, '127.0.0.1');
  await once(api, 'listening');
  process.env.CMS_URL = 'http://127.0.0.1:' + api.address().port;
  process.env.RELEASE_DIR = dir;
  process.env.LIVE_PORT = process.env.CONTROL_PORT = '0';
  const { live, control } = await import('./server.mjs');
  t.after(() => {
    for (const s of [api, live, control]) {
      s.close();
      s.closeAllConnections();
    }
  });
  const url = 'http://127.0.0.1:' + live.address().port;
  const send = (action, body = {}, token = 'admin') =>
    fetch('http://127.0.0.1:' + control.address().port + '/' + action, {
      method: 'POST',
      headers: {
        Origin: 'http://localhost:8081',
        Authorization: token ? 'Bearer ' + token : '',
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ id: 'example', ...body })
    });
  const request = async (...args) => {
    const r = await send(...args);
    const data = await r.json();
    assert.equal(r.status, 200, JSON.stringify(data).slice(0, 160));
    return data;
  };
  const draft = starter();
  draft.pages[0].blocks[0].heading = 'Private only';
  assert.equal((await send('preview', {}, '')).status, 401);
  assert.equal((await send('review', {}, 'viewer')).status, 403);
  assert.equal((await send('review')).status, 409);
  const preview = await send('preview', { document: draft, path: '/' }, 'viewer');
  assert.match(preview.headers.get('cache-control'), /no-store/);
  assert.match((await preview.json()).html, /Private only/);
  assert.equal((await fetch(url + '/preview')).status, 404);
  assert.doesNotMatch(await (await fetch(url)).text(), /Private only/);
  item.status = 'published';
  const review = await request('review');
  const first = await request('deploy', { active: review.active, digest: review.digest, document: draft });
  assert.equal(await (await fetch(url)).text(), review.files['/']);
  assert.equal((await send('deploy', { active: 'sample', digest: review.digest })).status, 409);
  site.pages[0].blocks[0].heading = 'Next revision';
  assert.equal((await send('deploy', { active: first.active, digest: review.digest })).status, 409);
  const second = await request('review');
  const activated = await request('deploy', { active: second.active, digest: second.digest });
  assert.match(await (await fetch(url)).text(), /Next revision/);
  await request('rollback', { release: first.active, active: activated.active });
  const target = new LocalTarget(dir);
  await target.init();
  assert.equal(target.current.files['/'], review.files['/']);
  assert.equal(await (await fetch(url + '/guides')).text(), review.files['/guides']);
});
