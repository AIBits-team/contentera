import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, stat } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { unzipSync } from 'fflate';
import { Hosting } from './hosting.mjs';
import { counterpart, Servers } from './servers.mjs';

async function setup(t, options) {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-servers-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const servers = new Servers(dir, options);
  await servers.init();
  return { dir, servers };
}
const www = { domain: 'www.example.org', server: 'deploy.example.org' };

test('a connected server is kept privately and its key only leaves in the package', async (t) => {
  const { dir, servers } = await setup(t);
  const name = await servers.add('one', www);
  const [{ key }] = servers.entries;
  assert.equal(key.length, 64);
  assert.equal((await stat(join(dir, 'servers.json'))).mode & 0o777, 0o600);
  const files = unzipSync(await servers.package('one', name));
  assert.match(Buffer.from(files['contentera-server/.env']).toString(), new RegExp('DEPLOY_KEY=' + key));
  const hosting = new Hosting(dir, [], servers);
  const [shown] = await hosting.list('one');
  assert.deepEqual(
    [shown.server, shown.aliases, shown.connected],
    ['deploy.example.org', ['example.org'], false]
  );
  assert.ok(!JSON.stringify(shown).includes(key));
  assert.deepEqual(await hosting.list('two'), []);
  for (const action of ['package', 'check', 'remove'])
    await assert.rejects(servers[action]('two', name), /no longer connected/);
  const again = new Servers(dir);
  await again.init();
  assert.deepEqual(again.entries, servers.entries);
  await again.remove('one', name);
  assert.deepEqual(JSON.parse(await readFile(join(dir, 'servers.json'), 'utf8')), []);
});

test('websites share a server and its key, but never an address', async (t) => {
  const { servers } = await setup(t);
  await servers.add('one', www);
  await servers.add('two', { domain: 'shop.example.org', server: 'deploy.example.org' });
  assert.equal(servers.entries[0].key, servers.entries[1].key);
  assert.deepEqual(servers.hosts(), ['deploy.example.org']);
  const refused = [
    [{ domain: 'example.org', server: 'deploy.example.org' }, /already in use/],
    [{ domain: 'deploy.example.org', server: 'other.example.org' }, /already in use/],
    [{ domain: 'new.example.org', server: 'shop.example.org' }, /address of a website/],
    [{ domain: 'same.example.org', server: 'same.example.org' }, /different addresses/],
    [{ domain: 'bad address', server: 'deploy.example.org' }, /hostname/],
    [{ domain: 'new.example.org', server: 'deploy.example.org/path' }, /./],
    [{ domain: 'fixed.example.org', server: 'deploy.example.org' }, /already in use/],
    [undefined, /both addresses/]
  ];
  for (const [input, reason] of refused)
    await assert.rejects(servers.add('three', input, [{ domain: 'fixed.example.org' }]), reason);
  assert.equal(servers.entries.length, 2);
  // Two people pressing the button at once must not both get the address.
  const both = await Promise.allSettled(
    ['three', 'four'].map((site) => servers.add(site, { domain: 'late.example.org', server: 'deploy.example.org' }))
  );
  assert.deepEqual(both.map((r) => r.status).sort(), ['fulfilled', 'rejected']);
  assert.deepEqual(
    ['www.example.org', 'example.org', 'shop.example.org', 'www.org'].map(counterpart),
    ['example.org', 'www.example.org', null, 'www.www.org']
  );
});

test('the check explains what is wrong and remembers success', async (t) => {
  let answer;
  const { servers } = await setup(t, {
    request: async (url, options) => {
      assert.equal(url, 'https://deploy.example.org/v1/sites');
      assert.equal(options.redirect, 'error');
      return answer();
    },
    resolve: async (host) => {
      if (host === 'example.org') throw Error('no record');
      return [{ address: host === 'www.example.org' ? '203.0.113.9' : '203.0.113.5' }];
    }
  });
  const name = await servers.add('one', www);
  const broken = (code) => () => {
    throw Object.assign(Error('fetch failed'), { cause: { code } });
  };
  for (const [reply, reason] of [
    [broken('ENOTFOUND'), /no DNS record/],
    [broken('ECONNREFUSED'), /Start the package/],
    [broken('ERR_SSL_TLSV1_ALERT_INTERNAL_ERROR'), /HTTPS is not ready/],
    [broken('UND_ERR_CONNECT_TIMEOUT'), /does not answer/],
    [() => new Response('', { status: 401 }), /different key/],
    [() => new Response('<h1>Shop</h1>'), /Something else/],
    [() => new Response('', { status: 502 }), /Something else/]
  ]) {
    answer = reply;
    await assert.rejects(servers.check('one', name), reason);
    assert.equal(servers.entries[0].connected, false);
  }
  answer = () => Response.json([]);
  await servers.check('one', name);
  assert.equal(servers.entries[0].connected, true);
  assert.deepEqual(await servers.astray(servers.entries[0].target), ['www.example.org', 'example.org']);
});
