/** Automatic updates through the real website service and the Astro engine, with a stand-in CMS and server. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdtemp, readdir, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import { starter, upgrade } from '../build-render/compiler.js';
import { compare, slotOf, Updates } from './updates.mjs';
import { LocalTarget } from './target.mjs';

const minute = 60000;
const plain = (kind, heading, more) => ({ kind, heading, text: '', color: '#ffffff', image: '', ...more });
function website() {
  const site = upgrade(starter(), 'Kyoto');
  const page = (id, name, path, blocks, more) => ({
    id, name, path, x: 0, y: 0, links: [], blocks, grids: blocks.map(() => ({ spans: [12], counts: [1], gap: 16 })), ...more
  });
  // Without the widget that lists articles, only the stories change.
  site.pages = [page('home', 'Home', '/', [plain('Hero', 'A walk')])];
  site.pages.push(
    page('list', 'Stories', '/stories', [plain('Entry list', 'Stories', { settings: { of: 'story', limit: 6 } })]),
    page('story', 'Story', '/stories/slug', [plain('Hero', 'Title', { fields: { heading: { field: 'title' } } })], {
      entries: { source: 'stories', slug: 'slug', title: 'title', order: 'newest', list: 'list', per: 12 }
    })
  );
  return { ...site, engine: 'astro' };
}

test('a schedule begins at six in the time zone of the administrator', () => {
  const at = (text) => Date.parse(text);
  const now = at('2026-12-24T07:20:00Z');
  assert.equal(slotOf('hour', 'Asia/Ho_Chi_Minh', now), at('2026-12-24T07:00:00Z'));
  assert.equal(slotOf('day', 'Asia/Ho_Chi_Minh', now), at('2026-12-23T23:00:00Z'));
  assert.equal(slotOf('week', 'Asia/Ho_Chi_Minh', now), at('2026-12-20T23:00:00Z'));
  // Time zones with half an hour, and the day the clocks change.
  assert.equal(slotOf('hour', 'Asia/Kolkata', now), at('2026-12-24T06:30:00Z'));
  assert.equal(slotOf('day', 'Europe/Berlin', at('2026-03-29T10:00:00Z')), at('2026-03-29T04:00:00Z'));
});
test('a version tells what is new, changed and gone, and what looks like a mistake', () => {
  const document = website();
  const some = (n, from = 0) => Object.fromEntries(Array.from({ length: n }, (_, i) => ['e' + (i + from), 'a']));
  const live = { document, stamps: { pages: { story: some(8) }, lists: 'x' }, paths: [] };
  const now = (story, lists = 'x') => ({ pages: { story }, lists });
  assert.equal(compare(live, now(some(8)), true).any, false);
  assert.deepEqual(compare(live, now({ ...some(7, 1), e8: 'a', e3: 'b' }), true).news, [{ name: 'Stories', added: 1, edited: 1, gone: 1 }]);
  assert.equal(compare(live, now(some(4)), true).lost, null);
  assert.deepEqual(compare(live, now(some(3)), true).lost, { name: 'Stories', source: 'stories', gone: 5, before: 8 });
  // Changed lists count only where nothing else keeps them up to date.
  assert.equal(compare(live, now(some(8), 'y'), true).any, true);
  assert.equal(compare(live, now(some(8), 'y'), false).any, false);
  // An entry that was left out does not count.
  document.pages[2].entries.without = ['e0'];
  assert.equal(compare(live, now(some(7, 1)), true).any, false);
  // Versions from before automatic updates only have addresses.
  const old = { document, paths: ['/', '/stories', '/stories/page/2', ...Object.keys(some(9)).map((k) => '/stories/' + k)] };
  assert.equal(compare(old, now(some(9)), true).any, true);
  assert.equal(compare(old, now(some(2)), true).lost.before, 9);
});
test('misses are tried again less and less often, and show up after the second one', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-updates-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  let asked = 0;
  let now = 1e12;
  const updates = new Updates(dir, {
    live: async () => ({ id: 'one', document: website(), paths: [] }),
    async read() {
      asked++;
      throw Object.assign(Error('Visitors cannot read stories.'), { status: 422 });
    }
  });
  updates.now = () => now;
  await updates.started('kyoto', 'here', true);
  await updates.tick();
  assert.equal(updates.describe('kyoto').here.trouble, undefined);
  for (let i = 0; i < 600; i++) {
    now += minute / 2;
    await updates.tick();
  }
  assert.equal(updates.describe('kyoto').here.trouble, 'Visitors cannot read stories.');
  assert.ok(asked < 14, String(asked));
  // Another start of the service goes on where this one was.
  const next = new Updates(dir, {});
  await next.init();
  assert.deepEqual(next.entries, JSON.parse(JSON.stringify(updates.entries)));
});
test('old automatic versions are deleted, and the others keep their number', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-prune-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const target = new LocalTarget(dir);
  await target.init();
  const add = async (digest, more) =>
    target.activate({ site: 'kyoto', digest, files: { '/': '<main' } }, target.current?.id ?? 'sample', more);
  const first = await add('0', { by: 'Alan' });
  const sent = await add('1', { auto: [] });
  for (let i = 2; i < 15; i++) await add(String(i), { auto: [] });
  await target.prune('kyoto', [sent]);
  assert.deepEqual(target.releases('kyoto').map((r) => r.number), [15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 2, 1]);
  assert.equal((await readdir(dir)).length, 13);
  await add('new', { by: 'Alan' });
  await target.rollback('kyoto', first, target.current.id, 'Alan');
  assert.deepEqual(target.releases('kyoto').slice(0, 2).map((r) => r.number), [1, 16]);
});

test('a website follows its entries, stops before damage and stays off after a step back', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-follow-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const row = (i) => ({
    id: 'id-' + i, slug: 'walk-' + i, title: 'Walk ' + i, note: '', updated_at: 'a',
    created_at: new Date(Date.UTC(2026, 0, 1) + i * 864e5).toISOString()
  });
  let rows = Array.from({ length: 10 }, (_, i) => row(i));
  const item = { name: 'Kyoto', status: 'published', document: website(), updated_at: '1' };
  let status = 200;
  const cms = createServer((req, res) => {
    const url = new URL(req.url, 'http://cms');
    if (url.pathname === '/items/stories') {
      assert.equal(req.headers.authorization, undefined);
      const from = Number(url.searchParams.get('offset'));
      const fields = url.searchParams.get('fields').split(',');
      res.statusCode = status;
      const some = [...rows].reverse().slice(from, from + Number(url.searchParams.get('limit')));
      return res.end(JSON.stringify({ data: some.map((r) => Object.fromEntries(fields.map((f) => [f, r[f]]))) }));
    }
    if (req.url.endsWith('/publish')) return res.writeHead(204).end();
    res.end(JSON.stringify({ data: req.url === '/users/me' ? { id: 'owner', admin: req.headers.authorization === 'Bearer a', app_access: true, first_name: 'Alan' } : item }));
  }).listen(0, '127.0.0.1');
  await once(cms, 'listening');
  process.env.ENGINE_PORT = process.env.LIVE_PORT = process.env.CONTROL_PORT = '0';
  const { engine } = await import('./astro/server.mjs');
  if (!engine.listening) await once(engine, 'listening');
  process.env.ASTRO_URL = 'http://127.0.0.1:' + engine.address().port;
  process.env.CMS_URL = 'http://127.0.0.1:' + cms.address().port;
  process.env.RELEASE_DIR = dir;
  // A website server of the owner that keeps the last version it was told to show.
  const real = globalThis.fetch;
  let shown = '';
  let down = false;
  const known = new Set();
  globalThis.fetch = async (url, options = {}) => {
    const { hostname, pathname } = new URL(url);
    if (!hostname.endsWith('example.com')) return real(url, options);
    if (hostname === 'www.example.com') return new Response(shown);
    if (down) throw Error('down');
    const digest = pathname.split('/').pop();
    if (options.method === 'PUT') known.add(digest);
    else if (!known.has(digest)) return new Response('', { status: 404 });
    else shown = digest;
    return new Response('{}');
  };
  const { live, control, updates } = await import('./server.mjs');
  t.after(() => {
    globalThis.fetch = real;
    for (const s of [cms, engine, live, control]) {
      s.close();
      s.closeAllConnections();
    }
  });
  const send = async (action, body = {}, expected = 200, who = 'a') => {
    const r = await real('http://127.0.0.1:' + control.address().port + '/' + action, {
      method: 'POST',
      headers: { Origin: 'http://localhost:8081', Authorization: 'Bearer ' + who, 'Content-Type': 'application/json' },
      body: JSON.stringify({ id: 'kyoto', ...body })
    });
    const data = await r.json();
    assert.equal(r.status, expected, JSON.stringify(data).slice(0, 300));
    return data;
  };
  let now = Date.now();
  updates.now = () => now;
  const wait = async (minutes) => {
    now += minutes * minute;
    await updates.tick();
    return send('history');
  };
  const url = 'http://127.0.0.1:' + live.address().port;
  const answer = async (path) => (await real(url + path)).status;

  // The first publish of content pages turns the updates on.
  const review = await send('review');
  let state = await send('deploy-live', { active: review.active, digest: review.digest });
  assert.deepEqual(state.updates.here, { on: true, when: 'soon' });
  assert.equal((await wait(1)).history.length, 1);

  // Changes wait until it is quiet for two minutes. The draft stays where it is.
  item.document.pages[0].blocks[0].heading = 'Not yet';
  rows.push(row(10));
  rows[2] = { ...rows[2], title: 'Longer walk', updated_at: 'b' };
  state = await wait(1);
  assert.equal(state.updates.here.waiting.count, 2);
  rows[3] = { ...rows[3], title: 'Short walk', updated_at: 'b' };
  assert.equal((await wait(1.5)).live.number, 1);
  assert.equal((await wait(1)).live.number, 1);
  state = await wait(1);
  assert.equal(state.live.number, 2);
  assert.deepEqual(state.history[0].auto, [{ name: 'Stories', added: 1, edited: 2, gone: 0 }]);
  assert.equal(state.history[0].by, undefined);
  assert.deepEqual(state.updates.here.last.news, state.history[0].auto);
  assert.equal(state.updates.here.waiting, undefined);
  assert.equal(await answer('/stories/walk-10'), 200);
  assert.match(await (await real(url + '/')).text(), /A walk/);

  // Somebody who never stops typing does not hold the website back.
  for (let i = 0; i < 16; i++) {
    rows[1] = { ...rows[1], title: 'Walk ' + i, updated_at: 'c' + i };
    state = await wait(1);
  }
  assert.equal(state.live.number, 3);

  // A change that no page shows makes no version.
  await wait(3);
  await wait(3);
  const { length } = (await send('history')).history;
  rows[4] = { ...rows[4], note: 'Ask Mai', updated_at: 'd' };
  await wait(1);
  state = await wait(3);
  assert.equal(state.history.length, length);
  assert.equal(state.updates.here.waiting, undefined);

  // Two entries with one address stop the updates. Fixing the entry starts them again.
  rows.push({ ...row(11), slug: 'walk-5' });
  await wait(1);
  state = await wait(3);
  assert.equal(state.updates.here.stopped.kind, 'clash');
  assert.equal(state.updates.here.stopped.path, '/stories/walk-5');
  assert.deepEqual(state.updates.here.stopped.entries.map((e) => e.id).sort(), ['id-11', 'id-5']);
  assert.equal(await answer('/stories/walk-5'), 200);
  await send('update', { options: { place: 'here', leave: ['id-1'] } }, 422);
  state = await send('update', { options: { place: 'here', leave: ['id-11'] } });
  assert.equal(state.updates.here.stopped, undefined);
  rows[6] = { ...rows[6], title: 'Late walk', updated_at: 'e' };
  await wait(1);
  state = await wait(3);
  assert.match(await (await real(url + '/stories/walk-6')).text(), /Late walk/);
  rows.at(-1).slug = 'walk-11';

  // Most entries are gone, which is a mistake most of the time.
  const before = state.live.number;
  const all = rows;
  rows = rows.slice(0, 3);
  await wait(1);
  state = await wait(3);
  assert.deepEqual([state.updates.here.stopped.kind, state.updates.here.stopped.gone, state.live.number], ['gone', 8, before]);
  assert.equal((await send('update', { options: { place: 'here', gone: 5 } })).sent, false);
  rows = all;
  state = await wait(1);
  assert.equal(state.updates.here.stopped, undefined);
  rows = all.slice(0, 3);
  await wait(1);
  await wait(3);
  state = await send('update', { options: { place: 'here', gone: 8 } });
  assert.equal(state.sent, true);
  assert.equal(await answer('/stories/walk-9'), 404);

  // Only an administrator changes this, and only for a place of this website.
  const daily = { place: 'here', on: true, when: 'day', zone: 'Asia/Ho_Chi_Minh' };
  await send('updates', { options: daily }, 403, 'b');
  await send('updates', { options: { ...daily, place: 'elsewhere' } }, 422);
  await send('updates', { options: { ...daily, zone: 'Moon/Base' } }, 422);
  await send('updates', { options: { ...daily, when: 'often' } }, 422);
  now = Date.parse('2027-01-05T23:30:00Z');
  await send('updates', { options: daily });
  rows = [...rows, row(20)];
  const number = (await wait(60)).live.number;
  assert.equal((await wait(60 * 20)).live.number, number);
  assert.equal((await wait(60 * 3)).live.number, number + 1);

  // Going back stays, although the entries are newer.
  state = await send('history');
  state = await send('rollback', { release: state.history.at(-1).id, active: state.active });
  assert.equal(state.updates.here.on, false);
  assert.equal((await wait(60 * 48)).live.number, 1);
  await send('update', { options: { place: 'here' } }, 422);

  // The same on a server of the owner.
  state = await send('server-add', { options: { domain: 'www.example.com', server: 'deploy.example.com' } });
  const place = state.added;
  const again = await send('review');
  state = await send('stage', { active: again.active, digest: again.digest });
  const deliver = (release) => {
    const t = state.targets.find((v) => v.name === place);
    return send('external', { release, options: { name: place, revision: t.revision, previous: t.events[0]?.id ?? null } });
  };
  const mine = state.history[0].id;
  state = await deliver(mine);
  assert.deepEqual([state.updates[place].on, state.updates.here.on], [true, false]);
  const sent = state.targets[0].live.number;
  rows = [...rows, row(21)];
  down = true;
  await wait(1);
  for (let i = 0; i < 6; i++) state = await wait(3);
  assert.match(state.updates[place].trouble, /Could not reach/);
  assert.equal(state.targets[0].live.number, sent);
  const kept = state.history.length;
  down = false;
  state = await wait(70);
  assert.equal(state.targets[0].live.number, sent + 1);
  assert.equal(state.updates[place].trouble, undefined);
  // The version was built once, however often it was sent.
  assert.equal(state.history.length, kept);
  assert.equal(state.live.number, 1);
  state = await deliver(mine);
  assert.equal(state.updates[place].on, false);

  await send('site-remove', { options: { offline: [], keep: [place] } });
  assert.deepEqual(JSON.parse(await readFile(join(dir, 'updates.json'), 'utf8')), []);
});
