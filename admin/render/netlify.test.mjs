import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Clouds } from './clouds.mjs';
import { publish, records } from './netlify.mjs';

const key = 'a-key-of-the-owner';
const first = { provider: 'netlify', key, owner: 'My team', account: 'my-team', project: 'walks', create: true };
const release = (text) => ({
  files: { '/': text, '/about': 'About' },
  asset: 'studio-' + 'a'.repeat(64) + '.mjs',
  runtime: '',
  digest: createHash('sha256').update(text).digest('hex')
});

/** A small Netlify: one team, its sites and their versions. */
function netlify() {
  const state = { key, sites: {}, deploys: [], stored: new Map(), live: null, dns: false, ssl: null, flaky: 0, calls: [] };
  const request = async (url, { method, headers, body }) => {
    const { pathname, searchParams } = new URL(url);
    const path = pathname.replace('/api/v1', '');
    state.calls.push(method + ' ' + path);
    const answer = (status, data) => Response.json(data, { status });
    if (headers.authorization !== 'Bearer ' + state.key) return answer(401, { message: 'Access Denied' });
    if (path === '/accounts') return answer(200, [{ slug: 'my-team', name: 'My team' }]);
    if (path === '/my-team/sites' && method === 'GET') return answer(200, Object.values(state.sites));
    if (path === '/my-team/sites') {
      const { name } = JSON.parse(body);
      if (name === 'taken') return answer(422, { errors: { subdomain: ['must be unique'] } });
      return answer(201, (state.sites['id-' + name] = { id: 'id-' + name, name }));
    }
    const file = path.match(/^\/deploys\/(\w+)\/files\/(.+)$/);
    const deploy = state.deploys.find((d) => path.includes('/' + d.id));
    if (file) {
      if (state.flaky-- > 0) return answer(500, {});
      const sha = createHash('sha1').update(body).digest('hex');
      assert.equal(deploy.files['/' + file[2]], sha);
      state.stored.set(sha, body);
      deploy.required = deploy.required.filter((s) => s !== sha);
      return answer(200, {});
    }
    if (path.endsWith('/restore')) return (state.live = deploy), answer(201, deploy);
    if (path.startsWith('/deploys/')) {
      deploy.state = deploy.required.length ? 'prepared' : 'ready';
      if (deploy.state === 'ready') state.live = deploy;
      return answer(200, deploy);
    }
    const site = state.sites[path.split('/')[2]];
    if (!site) return answer(404, {});
    if (path.endsWith('/deploys') && method === 'GET') return answer(200, state.deploys);
    if (path.endsWith('/deploys')) {
      const { files } = JSON.parse(body);
      const required = [...new Set(Object.values(files))].filter((s) => !state.stored.has(s));
      const made = { id: 'd' + state.deploys.length, title: searchParams.get('title'), state: 'preparing', files, required };
      state.deploys.push(made);
      return answer(200, { id: made.id, state: 'preparing' });
    }
    if (path.endsWith('/ssl')) {
      if (method === 'POST' && !state.dns) return answer(422, { message: 'DNS verification failed' });
      if (method === 'POST') state.ssl = { state: 'issued', domains: [site.custom_domain] };
      return state.ssl ? answer(200, state.ssl) : answer(404, {});
    }
    if (method === 'DELETE') return delete state.sites[site.id], new Response(null, { status: 204 });
    if (method === 'PATCH') Object.assign(site, JSON.parse(body));
    return answer(200, site);
  };
  return { state, request };
}
async function setup(t) {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-netlify-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const { state, request } = netlify();
  const clouds = new Clouds(dir, { request });
  return { state, request, clouds };
}

test('a Netlify site is created or taken, and a name in use is explained', async (t) => {
  const { state, clouds } = await setup(t);
  state.sites.git = { id: 'git', name: 'code', build_settings: { repo_url: 'https://github.com/a/b' } };
  state.sites.old = { id: 'old', name: 'shop', custom_domain: 'www.shop.example' };
  assert.deepEqual(await clouds.accounts({ provider: 'netlify', key }), [
    { id: 'my-team', name: 'My team', projects: [{ name: 'shop', domain: 'shop.netlify.app' }] }
  ]);
  await assert.rejects(clouds.add('one', { ...first, project: 'taken' }), /already used on Netlify/);
  await assert.rejects(clouds.add('one', { ...first, account: '../sites' }), /Choose an account/);
  await assert.rejects(clouds.add('one', { ...first, project: 'code', create: false }), /no longer exists/);
  await clouds.add('one', first);
  await clouds.add('two', { ...first, project: 'shop', create: false });
  assert.deepEqual(
    clouds.targets.map((v) => [v.domain, v.siteId]),
    [
      ['walks.netlify.app', 'id-walks'],
      ['shop.netlify.app', 'old']
    ]
  );
  assert.equal(clouds.entries[1].address.domain, 'www.shop.example');
  state.key = 'the-second-key';
  await assert.rejects(clouds.check('one', clouds.targets[0].name), /does not accept/);
  assert.equal(clouds.entries[0].refused, true);
});

test('only missing files are sent, and an earlier version is restored', async (t) => {
  const { state, request, clouds } = await setup(t);
  await clouds.add('one', first);
  const [target] = clouds.targets;
  const send = (text) => publish(request, key, target, release(text), 1);
  const uploads = () => state.calls.filter((c) => c.startsWith('PUT')).length;
  state.flaky = 1;
  await send('First');
  const [one] = state.deploys;
  assert.equal(state.live, one);
  assert.ok(one.files['/index.html'] && one.files['/about.html'] && one.files['/_headers']);
  const before = uploads();
  await send('Second');
  // The page and the file that names the version.
  assert.equal(uploads() - before, 2);
  assert.equal(state.live, state.deploys[1]);
  await send('First');
  assert.equal(state.live, one);
  assert.equal(state.deploys.length, 2);
});

test('an address works once Netlify has its certificate', async (t) => {
  const { state, clouds } = await setup(t);
  const name = await clouds.add('one', first);
  const shown = () => clouds.describe(clouds.entries[0]).address;
  await clouds.setAddress('one', name, 'www.example.org');
  assert.equal(shown().live, false);
  assert.equal(state.sites['id-walks'].custom_domain, 'www.example.org');
  state.dns = true;
  await clouds.check('one', name);
  assert.equal(shown().live, true);
  await clouds.setAddress('one', name);
  assert.equal(state.sites['id-walks'].custom_domain, null);
});

test('a site is deleted at Netlify', async (t) => {
  const { state, clouds } = await setup(t);
  const name = await clouds.add('one', first);
  await clouds.takeDown('one', name);
  assert.deepEqual(state.sites, {});
  await clouds.takeDown('one', name);
});

test('the records cover www and the address without it', () => {
  const names = (domain) => records({ domain: 'walks.netlify.app' }, domain).map((r) => r.type + ' ' + r.name);
  assert.deepEqual(names('www.example.org'), ['CNAME www.example.org', 'A example.org']);
  assert.deepEqual(names('example.com.vn'), ['CNAME www.example.com.vn', 'A example.com.vn']);
  assert.deepEqual(names('shop.example.org'), ['CNAME shop.example.org']);
});
