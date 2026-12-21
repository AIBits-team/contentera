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
test('interactive pages only hydrate their own media and stories', () => {
  const site = starter();
  site.pages[4].blocks[0].kind = 'Modal';
  site.pages[0].blocks[0].image = 'cover';
  const files = compile(
    plan(site),
    {
      images: { cover: { src: 'only-on-home', alt: 'test' } },
      stories: [{ title: 'only-in-feed', summary: 'test' }]
    },
    'runtime.mjs'
  );
  assert.match(files['/thanks'], /contentera-data/);
  assert.doesNotMatch(files['/thanks'], /only-on-home|only-in-feed/);
  assert.match(files['/'], /only-on-home/);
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
  const plain = await fetch(url, { headers: { 'accept-encoding': 'gzip;q=0, *;q=1' } });
  assert.equal(plain.headers.get('content-encoding'), null);
  const zipped = await fetch(url, { headers: { 'accept-encoding': 'gzip' } });
  assert.equal(zipped.headers.get('content-encoding'), 'gzip');
  assert.equal(await zipped.text(), await plain.text());
  assert.ok(Number(zipped.headers.get('content-length')) < Number(plain.headers.get('content-length')));
  const tag = plain.headers.get('etag');
  assert.equal((await fetch(url, { headers: { 'if-none-match': tag } })).status, 304);
  const draft = starter();
  draft.pages[0].blocks[0].heading = 'Private only';
  assert.equal((await send('preview', {}, '')).status, 401);
  assert.equal((await send('review', {}, 'viewer')).status, 403);
  assert.equal((await send('review')).status, 409);
  draft.pages[4].blocks[0].image = 'not-available-on-other-route';
  const preview = await send('preview', { document: draft, path: '/' }, 'viewer');
  assert.match(preview.headers.get('cache-control'), /no-store/);
  assert.match((await preview.json()).html, /Private only/);
  assert.equal((await fetch(url + '/preview')).status, 404);
  assert.doesNotMatch(await (await fetch(url)).text(), /Private only/);
  item.status = 'published';
  const review = await request('review');
  assert.equal(
    (await send('export', { active: review.active, digest: review.digest }, 'viewer')).status,
    403
  );
  const zip = await send('export', { active: review.active, digest: review.digest });
  assert.equal(zip.headers.get('content-type'), 'application/zip');
  const entries = unzipSync(new Uint8Array(await zip.arrayBuffer()));
  assert.equal(Buffer.from(entries['index.html']).toString(), review.files['/']);
  assert.equal((await fetch(url)).headers.get('x-contentera-release'), 'sample');
  const staged = await request('stage', { active: review.active, digest: review.digest });
  assert.equal(staged.active, 'sample');
  const reboot = new LocalTarget(dir);
  await reboot.init();
  assert.equal(reboot.current, null);
  const saved = await send('export', { release: staged.history[0].id });
  assert.equal(saved.status, 200);
  await request('review');
  const first = await request('deploy', { active: review.active, digest: review.digest, document: draft });
  assert.equal(await (await fetch(url)).text(), review.files['/']);
  assert.equal((await send('deploy', { active: 'sample', digest: review.digest })).status, 409);
  site.pages[0].blocks[0].heading = 'Next revision';
  assert.equal((await send('deploy', { active: first.active, digest: review.digest })).status, 409);
  const second = await request('review');
  const activated = await request('deploy', { active: second.active, digest: second.digest });
  assert.match(await (await fetch(url, { headers: { 'if-none-match': tag } })).text(), /Next revision/);
  await request('rollback', { release: first.active, active: activated.active });
  const target = new LocalTarget(dir);
  await target.init();
  assert.equal(target.current.files['/'], review.files['/']);
  assert.equal(await (await fetch(url + '/guides')).text(), review.files['/guides']);
});

import { unzipSync } from 'fflate';
import { readFile } from 'node:fs/promises';
import { configured, bundle, push, verify } from './hosting.mjs';
test('portable archives preserve routes, include only required assets and validate domains', () => {
  const asset = 'studio-' + 'a'.repeat(64) + '.mjs';
  const release = {
    asset,
    files: { '/': 'Home', '/guide/trails': 'Trail' },
    digest: 'fixture',
    runtime: 'runtime'
  };
  const archive = unzipSync(bundle(release));
  assert.equal(Buffer.from(archive['guide/trails/index.html']).toString(), 'Trail');
  assert.equal(archive[asset], undefined);
  release.files['/'] = '/' + asset;
  for (const provider of ['docker', 'workers', 'pages']) {
    const files = unzipSync(bundle(release, { provider, domain: 'example.org', project: 'demo' }));
    assert.ok(files['public/' + asset]);
    if (provider === 'workers')
      assert.ok(JSON.parse(Buffer.from(files['wrangler.json'])).routes[0].custom_domain);
    if (provider === 'docker') assert.match(Buffer.from(files.Caddyfile).toString(), /example.org/);
  }
  assert.throws(() => bundle(release, { provider: 'docker', domain: 'bad\nexample.org' }));
  assert.throws(() => bundle({ ...release, files: { '/../escape': 'x' } }));
});
test('operator targets stage files, isolate credentials and verify a release over HTTPS', async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'cre-hosting-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const release = {
    asset: 'studio-' + 'b'.repeat(64) + '.mjs',
    files: { '/': 'Verified' },
    runtime: '',
    digest: 'abc'
  };
  const config = {
    name: 'example',
    site: 'site',
    project: 'demo',
    account: 'a'.repeat(32),
    domain: 'example.org'
  };
  for (const provider of ['workers', 'pages', 'custom', 'vps']) {
    const [target] = configured([{ ...config, provider, endpoint: 'https://example.org/upload' }]);
    let called = false;
    await push(target, release, {
      root,
      secret: async () => 'fixture',
      command: async (cmd, args, options) => {
        assert.equal(cmd, 'wrangler');
        assert.equal(options.env.CLOUDFLARE_API_TOKEN, 'fixture');
        assert.equal(args[0], provider === 'workers' ? 'deploy' : 'pages');
        assert.equal(await readFile(join(options.cwd, 'public/index.html'), 'utf8'), 'Verified');
        called = true;
      },
      request: async (url, opts) => {
        assert.equal(opts.redirect, 'error');
        assert.equal(url, target.endpoint);
        assert.ok(unzipSync(opts.body)['index.html']);
        called = true;
        return { ok: true };
      }
    });
    if (provider === 'vps')
      assert.equal(await readFile(join(root, 'example/current/index.html'), 'utf8'), 'Verified');
    else assert.ok(called);
    await verify(target, 'abc', async () => new Response('abc'));
    await assert.rejects(verify(target, 'abc', async () => new Response('stale')));
  }
});
