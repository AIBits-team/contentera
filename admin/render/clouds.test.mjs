import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, rm, stat, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Clouds } from './clouds.mjs';
import { Hosting } from './hosting.mjs';

const account = '0123456789abcdef0123456789abcdef';
const key = 'a-key-of-the-owner';
const step1 = { provider: 'pages', key };
const first = { ...step1, account, owner: 'My account', project: 'walks', create: true };

/** A small Cloudflare: one account, its projects and their addresses. */
function cloudflare() {
  const state = { key, projects: {}, domains: {}, next: 'pending', calls: [] };
  const answer = (status, result, errors = []) =>
    Response.json({ success: status < 400, errors, result, result_info: { total_pages: 1 } }, { status });
  const request = async (url, { method, headers, body }) => {
    const path = url.replace('https://api.cloudflare.com/client/v4', '').split('?')[0];
    state.calls.push(method + ' ' + path);
    if (headers.authorization !== 'Bearer ' + state.key)
      return answer(403, null, [{ code: 9109, message: 'Invalid access token' }]);
    if (path === '/accounts') return answer(200, [{ id: account, name: 'My account' }]);
    const [, name, , domain] = path.match(/^\/accounts\/\w+\/pages\/projects(?:\/([^/]+)(\/domains)?(?:\/(.+))?)?$/);
    const { name: wanted } = body ? JSON.parse(body) : {};
    if (!name && method === 'GET') return answer(200, Object.values(state.projects));
    if (!name) {
      const made = { name: wanted, subdomain: wanted + '-4x2.pages.dev', production_branch: 'main' };
      return answer(200, (state.projects[wanted] = made));
    }
    if (!state.projects[name]) return answer(404, null, [{ message: 'Project not found' }]);
    if (!path.includes('/domains') && method === 'DELETE') {
      if (Object.keys(state.domains).length) return answer(400, null, [{ message: 'Project has custom domains' }]);
      delete state.projects[name];
      return answer(200, null);
    }
    if (!path.includes('/domains')) return answer(200, state.projects[name]);
    if (method === 'POST') state.domains[wanted] = 'initializing';
    if (method === 'PATCH') state.domains[domain] = state.next;
    if (method === 'DELETE') delete state.domains[domain];
    const status = state.domains[domain ?? wanted];
    return status || method === 'DELETE' ? answer(200, { status }) : answer(404, null);
  };
  return { state, request };
}
async function setup(t) {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-clouds-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const { state, request } = cloudflare();
  const clouds = new Clouds(dir, { request });
  await clouds.init();
  return { dir, state, request, clouds };
}

test('a key opens its accounts, and a new project gets the address that Cloudflare gives', async (t) => {
  const { dir, state, clouds } = await setup(t);
  state.projects.shop = { name: 'shop', subdomain: 'shop.pages.dev', production_branch: 'release/live' };
  state.projects.code = { name: 'code', subdomain: 'code.pages.dev', source: { type: 'github' } };
  assert.deepEqual(await clouds.accounts(step1), [
    { id: account, name: 'My account', projects: [{ name: 'shop', domain: 'shop.pages.dev' }] }
  ]);
  const name = await clouds.add('one', first);
  assert.equal((await stat(join(dir, 'clouds.json'))).mode & 0o777, 0o600);
  const hosting = new Hosting(dir, [], clouds);
  const [shown] = await hosting.list('one');
  assert.deepEqual(
    [shown.name, shown.domain, shown.owner, shown.refused, shown.address],
    [name, 'walks-4x2.pages.dev', 'My account', false, undefined]
  );
  assert.ok(!JSON.stringify(shown).includes(key));
  assert.deepEqual(await hosting.list('two'), []);
  // A project that exists keeps its branch, because only that branch is public.
  await clouds.add('two', { ...first, project: 'shop', create: false });
  assert.equal(clouds.targets[1].branch, 'release/live');
  const again = new Clouds(dir);
  await again.init();
  assert.deepEqual(again.entries, JSON.parse(JSON.stringify(clouds.entries)));
  await again.remove('one', name);
  assert.equal(again.entries.length, 1);
});

test('wrong input is refused before anything is created', async (t) => {
  const { state, clouds } = await setup(t);
  const fixed = [{ provider: 'pages', account, project: 'taken' }];
  state.projects.mine = { name: 'mine', subdomain: 'mine.pages.dev' };
  for (const [input, reason] of [
    [undefined, /Unknown hosting/],
    [{ ...first, provider: 'constructor' }, /Unknown hosting/],
    [{ ...first, key: 'two words here' }, /whole key/],
    [{ ...first, key: 'another-key-here' }, /does not accept/],
    [{ ...first, account: '../users' }, /Choose an account/],
    [{ ...first, project: '../walks' }, /small letters/],
    [{ ...first, project: 'taken' }, /Another website/],
    [{ ...first, project: 'mine' }, /already have a project/],
    [{ ...first, project: 'lost', create: false }, /no longer exists/]
  ])
    await assert.rejects(clouds.add('one', input, fixed), reason);
  assert.ok(!state.calls.some((c) => c.startsWith('POST')));
  await clouds.add('one', first);
  await assert.rejects(clouds.add('two', { ...first, create: false }), /Another website/);
  assert.equal(clouds.entries.length, 1);
});

test('a refused key is remembered until a new one opens the same project', async (t) => {
  const { state, clouds } = await setup(t);
  const name = await clouds.add('one', first);
  const refused = () => clouds.describe(clouds.entries[0]).refused;
  state.key = 'the-second-key';
  await assert.rejects(clouds.check('one', name), /does not accept/);
  assert.equal(refused(), true);
  await assert.rejects(clouds.replaceKey('one', name, 'some-wrong-key'), /does not accept/);
  await assert.rejects(clouds.replaceKey('two', name, state.key), /no longer connected/);
  assert.equal(refused(), true);
  await clouds.replaceKey('one', name, ' ' + state.key + '\n');
  assert.equal(refused(), false);
  await clouds.check('one', name);
});

test('the own address waits for DNS, then works, and can be taken away', async (t) => {
  const { state, clouds } = await setup(t);
  const name = await clouds.add('one', first);
  const { revision } = clouds.targets[0];
  const shown = () => clouds.describe(clouds.entries[0]).address;
  for (const [domain, reason] of [
    ['https://www.example.org', /hostname/],
    ['www.example.org/../x', /hostname/],
    ['used.example.org', /already in use/],
    ['walks-4x2.pages.dev', /already in use/]
  ])
    await assert.rejects(clouds.setAddress('one', name, domain, ['used.example.org']), reason);
  await clouds.setAddress('one', name, 'www.example.org');
  assert.deepEqual(shown(), {
    domain: 'www.example.org',
    live: false,
    records: [{ type: 'CNAME', name: 'www.example.org', value: 'walks-4x2.pages.dev' }]
  });
  state.domains['www.example.org'] = 'pending';
  await clouds.check('one', name);
  assert.equal(shown().live, false);
  state.next = 'active';
  await clouds.check('one', name);
  assert.equal(shown().live, true);
  // The deployment history belongs to the target, so an address must not change it.
  assert.equal(clouds.targets[0].revision, revision);
  await clouds.setAddress('one', name);
  assert.equal(shown(), undefined);
  assert.deepEqual(state.domains, {});
});

test('a failed upload says when the key is the reason', async (t) => {
  const { dir, state, clouds } = await setup(t);
  const name = await clouds.add('one', first);
  const hosting = new Hosting(dir, [], clouds);
  const [{ revision }] = await hosting.list('one');
  // Outside code never goes to the address where people sign in.
  hosting.shared = (_, target) => !!target.domain;
  const unsafe = hosting.deliver('one', { site: 'one', id: 'r1', files: {} }, { name, revision, previous: null }, 'me');
  await assert.rejects(unsafe, /also where you sign in to Contentera/);
  hosting.shared = () => false;
  state.key = 'the-second-key';
  // A release without pages fails before Wrangler would start.
  const send = hosting.deliver('one', { site: 'one', id: 'r1', files: {} }, { name, revision, previous: null }, 'me');
  await assert.rejects(send, /Invalid hosting settings|does not accept/);
});

test('a deleted website leaves Cloudflare only where that was asked', async (t) => {
  const { dir, state, clouds } = await setup(t);
  const one = await clouds.add('one', first);
  const two = await clouds.add('one', { ...first, project: 'copy' });
  await clouds.add('other', { ...first, project: 'shop' });
  await clouds.setAddress('one', one, 'www.example.org');
  await writeFile(join(dir, one + '.log'), '');
  const hosting = new Hosting(dir, [], clouds);
  // A place that the administrator was not asked about stops everything.
  for (const options of [undefined, { offline: [one] }, { offline: [one, two], keep: [two] }, { offline: 'x' }])
    await assert.rejects(hosting.forget('one', options), /changed|Invalid/);
  hosting.locks.add(two);
  await assert.rejects(hosting.forget('one', { offline: [one], keep: [two] }), /being published/);
  hosting.locks.delete(two);
  assert.equal(clouds.entries.length, 3);
  // A refused key keeps the connection, so that a new key can finish the work.
  state.key = 'the-second-key';
  await assert.rejects(hosting.forget('one', { offline: [one], keep: [two] }), /does not accept/);
  assert.equal(clouds.entry(one).refused, true);
  assert.equal(hosting.locks.size, 0);
  state.key = key;
  await hosting.forget('one', { offline: [one], keep: [two] });
  assert.deepEqual(Object.keys(state.projects), ['copy', 'shop']);
  assert.deepEqual(state.domains, {});
  assert.deepEqual(clouds.targets.map((v) => v.site), ['other']);
  await assert.rejects(stat(join(dir, one + '.log')));
  // Somebody deleted the project at Cloudflare before.
  delete state.projects.shop;
  await hosting.forget('other', { offline: [clouds.targets[0].name] });
  assert.equal(clouds.entries.length, 0);
});
