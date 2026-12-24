/** Content pages through the real website service and the Astro engine, with a stand-in CMS. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import sharp from 'sharp';
import { compile, parseSite, plan, prepare, starter, toEntry, upgrade } from '../build-render/compiler.js';
import { publicFiles } from './hosting.mjs';

const shot = async (color) =>
  'data:image/png;base64,' +
  (await sharp({ create: { width: 1600, height: 900, channels: 3, background: color, noise: { type: 'gaussian', mean: 120, sigma: 30 } } }).png().toBuffer()).toString('base64');
const plain = (kind, heading, more) => ({ kind, heading, text: '', color: '#ffffff', image: '', ...more });
function website() {
  const site = upgrade(starter(), 'Kyoto');
  const page = (id, name, path, blocks, more) => ({
    id, name, path, x: 0, y: 0, links: [], blocks, grids: blocks.map(() => ({ spans: [12], counts: [1], gap: 16 })), ...more
  });
  site.pages.push(
    page('list', 'Stories', '/stories', [plain('Entry list', 'Stories', { settings: { of: 'story', limit: 6 } })]),
    page('story', 'Story', '/stories/slug', [
      plain('Hero', 'Title', { fields: { heading: { field: 'title' }, text: { field: 'summary' }, image: { field: 'body' } } }),
      plain('Text', 'x', { fields: { heading: { field: '' }, text: { field: 'body' } } })
    ], {
      entries: { source: 'stories', slug: 'slug', title: 'title', summary: 'summary', cover: 'body', topic: 'topic', order: 'newest', list: 'list', per: 12, topics: true, feed: true }
    })
  );
  site.pages[0].links = [{ label: 'Stories', to: 'list' }, { label: 'One', to: 'story' }];
  return { ...site, engine: 'astro', seo: { url: 'https://example.org', name: 'Kyoto', lang: 'en' } };
}

test('every entry gets its page, with lists, categories, a feed and files for its pictures', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-entries-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const cover = await shot('#775533');
  const rows = Array.from({ length: 130 }, (_, i) => ({
    id: 'id-' + i,
    slug: 'walk-' + i,
    title: 'Walk <' + i + '>',
    summary: 'Day ' + i,
    topic: i % 2 ? 'Temples' : 'Food',
    body: '<!--contentera:studio-v1-->' + (i < 3 ? '<figure data-cover="true"><img src="' + cover + '" alt="Gate"></figure>' : '') +
      '<p>Text ' + i + '</p><script>alert(1)</script>' + (i === 1 ? '<img src="' + cover + '" alt="Inside">' : ''),
    created_at: new Date(Date.UTC(2026, 0, 1) - i * 864e5).toISOString(),
    updated_at: '2026-01-01T00:00:00Z'
  }));
  const item = { name: 'Kyoto', status: 'published', document: website(), updated_at: '1' };
  const asked = [];
  let status = 200;
  const cms = createServer((req, res) => {
    const url = new URL(req.url, 'http://cms');
    if (url.pathname === '/items/stories') {
      asked.push([url.searchParams.get('limit'), url.searchParams.get('offset'), req.headers.authorization]);
      const from = Number(url.searchParams.get('offset'));
      const fields = url.searchParams.get('fields').split(',');
      res.statusCode = status;
      const some = rows.slice(from, from + Number(url.searchParams.get('limit')));
      return res.end(JSON.stringify({ data: some.map((r) => Object.fromEntries(fields.map((f) => [f, r[f]]))) }));
    }
    if (url.pathname === '/items/articles') return res.end('{"data":[]}');
    if (req.url.endsWith('/publish')) return res.writeHead(204).end();
    res.end(JSON.stringify({ data: req.url === '/users/me' ? { id: 'owner', admin: true } : item }));
  }).listen(0, '127.0.0.1');
  await once(cms, 'listening');
  process.env.ENGINE_PORT = process.env.LIVE_PORT = process.env.CONTROL_PORT = '0';
  const { engine } = await import('./astro/server.mjs');
  if (!engine.listening) await once(engine, 'listening');
  process.env.ASTRO_URL = 'http://127.0.0.1:' + engine.address().port;
  process.env.CMS_URL = 'http://127.0.0.1:' + cms.address().port;
  process.env.RELEASE_DIR = dir;
  const { live, control } = await import('./server.mjs');
  t.after(() => {
    for (const s of [cms, engine, live, control]) {
      s.close();
      s.closeAllConnections();
    }
  });
  const send = async (action, body = {}, expected = 200) => {
    const r = await fetch('http://127.0.0.1:' + control.address().port + '/' + action, {
      method: 'POST',
      headers: { Origin: 'http://localhost:8081', Authorization: 'Bearer a', 'Content-Type': 'application/json' },
      body: JSON.stringify({ id: 'kyoto', ...body })
    });
    const data = await r.json();
    assert.equal(r.status, expected, JSON.stringify(data).slice(0, 300));
    return data;
  };
  const document = parseSite(item.document);

  // Looking at a design reads a small sample, as a visitor.
  const { html } = await send('preview', { document, path: '/stories/slug' });
  assert.match(html, /<h1[^>]*>(<!--.*?-->)?Walk &lt;0>/);
  assert.deepEqual(asked, [['24', '0', undefined]]);
  assert.match((await send('check', { document })).files['/stories/slug'], /Text 0/);

  const review = await send('review');
  // 5 pages of the starter, 130 entries, 11 list pages and 6 pages for each of 2 categories.
  assert.equal(review.total.pages, 5 + 130 + 11 + 12);
  assert.deepEqual(Object.keys(review.files).sort(), document.pages.map((p) => p.path).sort());
  const after = await send('deploy-live', { active: review.active, digest: review.digest });
  assert.equal(after.live.pages, 158);
  assert.ok(after.live.paths.includes('/stories/walk-129'));
  // Only the page with the newest articles refreshes itself, not the entries.
  assert.equal(after.live.refresh, true);

  const url = 'http://127.0.0.1:' + live.address().port;
  const read = async (path) => {
    const r = await fetch(url + path);
    assert.equal(r.status, 200, path);
    return r.text();
  };
  const first = await read('/stories/walk-1');
  assert.match(first, /<title>Walk &lt;1&gt; · Kyoto<\/title>/);
  assert.match(first, /<meta name="description" content="Day 1">/);
  assert.match(first, /<link rel="canonical" href="https:\/\/example\.org\/stories\/walk-1">/);
  assert.match(first, /og:image" content="https:\/\/example\.org\/img-[a-f0-9]{16}\.jpg"/);
  assert.match(first, /rel="alternate" type="application\/rss\+xml"[^>]* href="\/stories\/rss\.xml"/);
  assert.match(first, /<p>Text 1<\/p><img src="\/img-[a-f0-9]{16}\.webp"/);
  assert.doesNotMatch(first, /alert\(1\)|data:image\/png| style="/);
  for (const [, name] of first.matchAll(/(?:src|href)="(\/(?:img|site)-[^"]+)"/g)) assert.equal((await fetch(url + name)).status, 200, name);
  // An entry without a cover leaves no empty place.
  assert.doesNotMatch((await read('/stories/walk-9')).split('<main')[1], /<img|<svg/);
  const list = await read('/stories');
  assert.match(list, /href="\/stories\/walk-11"/);
  assert.doesNotMatch(list, /href="\/stories\/walk-12"/);
  assert.match(list, /href="\/stories\/page\/11"/);
  assert.match(list, /href="\/stories\/topic\/temples"/);
  assert.match(await read('/stories/page/11'), /href="\/stories\/walk-129"/);
  assert.match(await read('/stories/topic/temples/page/6'), /aria-current="page"/);
  assert.match(await read('/'), /href="\/stories"/);
  const feed = await fetch(url + '/stories/rss.xml');
  assert.match(feed.headers.get('content-type'), /application\/rss\+xml/);
  assert.equal((await feed.text()).split('<item>').length, 51);
  const map = await read('/sitemap.xml');
  assert.equal(map.split('<loc>').length - 1, 158);
  assert.equal((await fetch(url + '/stories/slug')).status, 404);

  // The design in a test frame leads to the newest entry.
  const { key } = await send('test', { document });
  const frame = await fetch(url + '/_test/' + key + '/stories/slug', { headers: { 'sec-fetch-dest': 'iframe' } });
  assert.match(await frame.text(), /Text 0/);

  rows[5].slug = 'Walk 4';
  assert.match((await send('review', {}, 422)).error, /Two pages have the address \/stories\/walk-4/);
  await send('preview', { document, path: '/stories/slug' });
  status = 403;
  assert.match((await send('review', {}, 422)).error, /Visitors cannot read stories/);
});
test('code on a content page reaches every entry, from one place', async () => {
  const raw = website();
  const story = raw.pages.at(-1);
  story.blocks[1].code = { js: 'say(1)', on: 'view', needs: 'necessary', css: 'color: red' };
  story.blocks[1].events = [{ on: 'view', name: 'read' }];
  story.blocks.push(plain('Code', 'Prices', { code: { html: '<p>9</p>', needs: 'necessary' } }));
  story.grids.push(story.grids[0]);
  const document = parseSite({ ...raw, connections: { ga: 'G-ABC1234567' } });
  assert.equal(document.version, 22);
  const design = document.pages.at(-1);
  const rows = ['one', 'two'].map((slug) => ({ id: slug, slug, title: slug, summary: '', body: '<p>Text</p>', created_at: '2026-01-01T00:00:00Z', updated_at: '2026-01-01T00:00:00Z' }));
  const tree = plan(document, { story: rows.map((r) => toEntry(r, design)) });
  const { files: boxes, faults } = await prepare(tree);
  assert.deepEqual(faults, []);
  assert.equal(Object.keys(boxes).filter((n) => n.endsWith('.html')).length, 1);
  const { files, sheets } = compile(tree, { images: {}, stories: [], tables: {}, forms: {}, shared: {} }, 'r.mjs', {}, 'site.js', 'consent.js');
  for (const path of ['/stories/one', '/stories/two']) {
    assert.match(files[path], /elementCode\?\?=\[\]\)\.push\(\["story-1","view"/);
    assert.match(files[path], /data-events=/);
    assert.match(files[path], /src="\/box-[a-f0-9]{16}\.html"/);
    assert.match(sheets[/site-[a-f0-9]{16}\.css/.exec(files[path])[0]], /color:\s*red/);
  }
});

test('feeds travel to other servers, and other extra files do not', () => {
  const release = { files: { '/': '<main' }, asset: 'studio-' + 'a'.repeat(64) + '.mjs', runtime: '', digest: 'x', assets: {} };
  assert.equal(publicFiles({ ...release, extras: { 'stories/rss.xml': '<rss/>' } }).get('stories/rss.xml'), '<rss/>');
  for (const name of ['../rss.xml', '/rss.xml', 'a/evil.js']) assert.throws(() => publicFiles({ ...release, extras: { [name]: '' } }));
});
