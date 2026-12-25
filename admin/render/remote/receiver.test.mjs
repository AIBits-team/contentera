import { test } from 'node:test';
import assert from 'node:assert/strict';
import { request as open } from 'node:http';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { access, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { unzipSync } from 'fflate';
import { configured, push } from '../hosting.mjs';
import { Servers } from '../servers.mjs';
import { Sites, start } from './receiver.mjs';

const key = 'k'.repeat(64);
const host = 'deploy.example.org';
const hash = (text) => createHash('sha256').update(text).digest('hex');
const version = (text) => ({
  asset: 'studio-' + 'a'.repeat(64) + '.mjs',
  runtime: '',
  digest: hash(text),
  files: { '/': '<main>' + text + '</main>', '/guide/trails': 'Trails ' + text },
  assets: {
    'img-0123456789abcdef.webp': Buffer.from('picture').toString('base64'),
    'site-0123456789abcdef.css': Buffer.from('p{color:red}').toString('base64')
  },
  extras: { '404.html': 'Lost' }
});
const site = (domain, id = 'one', aliases) =>
  configured([
    { name: 'server', provider: 'remote', site: id, domain, aliases, endpoint: 'https://' + host }
  ])[0];

async function setup(t) {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-remote-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const running = await start({ dir, key, host, port: 0, askPort: 0 });
  t.after(() => {
    for (const server of [running.web, running.ask]) {
      server.close();
      server.closeAllConnections();
    }
  });
  const ask = async (domain) =>
    (await fetch('http://127.0.0.1:' + running.ask.address().port + '/?domain=' + domain)).status;
  // The tests choose the address with the Host header, as Caddy does.
  const call = (address, path = '/', { method = 'GET', headers = {}, body } = {}) =>
    new Promise((ok, no) => {
      const req = open(
        { port: running.web.address().port, host: '127.0.0.1', path, method, headers: { ...headers, host: address } },
        async (res) => {
          const chunks = [];
          for await (const chunk of res) chunks.push(chunk);
          const text = Buffer.concat(chunks).toString();
          ok({ status: res.statusCode, ok: res.statusCode === 200, headers: res.headers, text: async () => text });
        }
      );
      req.on('error', no);
      req.end(body);
    });
  const sent = [];
  const publish = (target, release, secret = key) =>
    push(target, release, {
      secret: async () => secret,
      request: (url, options) => {
        const { host: address, pathname } = new URL(url);
        sent.push(options.method);
        return call(address, pathname, options);
      }
    });
  return { ...running, dir, ask, call, publish, sent };
}

test('publishes, updates and restores a whole website, and keeps it after a restart', async (t) => {
  const { dir, call, publish, sent, ask } = await setup(t);
  const target = site('www.example.org', 'one', ['example.org']);
  assert.equal((await call('www.example.org')).status, 404);
  assert.equal(await ask('www.example.org'), 404);
  await publish(target, version('first'));
  assert.deepEqual(sent.splice(0), ['POST', 'PUT', 'POST']);
  const home = await call('www.example.org');
  assert.equal(await home.text(), '<main>first</main>');
  assert.equal(home.headers['content-type'], 'text/html; charset=utf-8');
  assert.equal(home.headers['cache-control'], 'no-cache');
  assert.equal(await (await call('www.example.org', '/guide/trails?a=1')).text(), 'Trails first');
  assert.match((await call('www.example.org', '/img-0123456789abcdef.webp')).headers['cache-control'], /immutable/);
  const sheet = await call('www.example.org', '/site-0123456789abcdef.css');
  assert.equal(sheet.headers['content-type'], 'text/css; charset=utf-8');
  assert.match(sheet.headers['cache-control'], /immutable/);
  const cached = await call('www.example.org', '/', { headers: { 'if-none-match': home.headers.etag } });
  assert.equal(cached.status, 304);
  const lost = await call('www.example.org', '/nowhere');
  assert.deepEqual([lost.status, await lost.text()], [404, 'Lost']);
  assert.equal((await call('www.example.org', '/', { method: 'POST' })).status, 405);
  const other = await call('example.org', '/guide/trails?a=1');
  assert.deepEqual([other.status, other.headers.location], [308, 'https://www.example.org/guide/trails?a=1']);
  assert.equal(
    (await call('www.example.org', '//evil.example/')).headers.location,
    'https://www.example.org//evil.example'
  );
  for (const name of ['www.example.org', 'example.org']) assert.equal(await ask(name), 200);
  assert.equal(await ask('stranger.example.org'), 404);

  await publish(target, version('second'));
  sent.length = 0;
  assert.equal(await (await call('www.example.org')).text(), '<main>second</main>');
  // An older version is still there, so restoring it sends no files.
  await publish(target, version('first'));
  assert.deepEqual(sent, ['POST']);
  assert.equal(await (await call('www.example.org')).text(), '<main>first</main>');

  const again = new Sites(dir, host);
  await again.init();
  assert.equal(again.sites.get('www.example.org').active, version('first').digest);
  assert.equal(again.addresses.get('example.org'), 'www.example.org');
});

test('websites on one server never replace each other', async (t) => {
  const { dir, call, publish, ask } = await setup(t);
  await publish(site('one.example.org'), version('one'));
  await publish(site('two.example.org', 'two'), version('two'));
  assert.equal(await (await call('one.example.org')).text(), '<main>one</main>');
  assert.equal(await (await call('two.example.org')).text(), '<main>two</main>');
  await assert.rejects(publish(site('one.example.org', 'two'), version('two')), /already belongs/);
  await assert.rejects(
    publish(site('three.example.org', 'two', ['one.example.org']), version('two')),
    /already belongs/
  );
  assert.equal(await (await call('one.example.org')).text(), '<main>one</main>');
  // The same website can move to a new main address.
  await publish(site('new.example.org', 'one', ['one.example.org']), version('one'));
  assert.equal((await call('one.example.org')).headers.location, 'https://new.example.org/');
  assert.deepEqual((await readdir(join(dir, 'sites'))).sort(), ['new.example.org', 'two.example.org']);
  assert.equal(await ask('one.example.org'), 200);
});

test('a deleted website is gone from the server, and the others stay', async (t) => {
  const { dir, call, publish, ask } = await setup(t);
  const servers = new Servers(dir, {
    request: (url, options) => call(new URL(url).host, new URL(url).pathname, options)
  });
  const name = await servers.add('one', { domain: 'www.example.org', server: host });
  await publish(site('www.example.org', 'one', ['example.org']), version('one'));
  await publish(site('two.example.org', 'two'), version('two'));
  const secret = servers.entries[0].key;
  servers.entries[0].key = 'wrong';
  await assert.rejects(servers.takeDown('one', name), /Wrong key/);
  servers.entries[0].key = key;
  const remove = (domain, id) =>
    call(host, '/v1/sites/' + domain, {
      method: 'DELETE',
      headers: { authorization: 'Bearer ' + key, 'x-contentera-site': id }
    });
  assert.equal((await remove('two.example.org', 'one')).status, 409);
  assert.equal((await remove('..%2Fincoming', 'one')).status, 422);
  assert.notEqual(secret, key);
  await servers.takeDown('one', name);
  assert.equal((await call('www.example.org')).status, 404);
  assert.equal(await ask('example.org'), 404);
  assert.equal(await (await call('two.example.org')).text(), '<main>two</main>');
  assert.deepEqual(await readdir(join(dir, 'sites')), ['two.example.org']);
  // Deleting it again is fine, and its address is free for another website.
  await servers.takeDown('one', name);
  await publish(site('www.example.org', 'three'), version('three'));
  // A server package from before this existed answers 404.
  servers.request = async () => new Response('Not found.', { status: 404 });
  await assert.rejects(servers.takeDown('one', name), /too old/);
  servers.request = async () => { throw Error('offline'); };
  await assert.rejects(servers.takeDown('one', name), /still online/);
});

test('a refused or broken upload leaves the live website alone', async (t) => {
  const { dir, call, publish } = await setup(t);
  const target = site('www.example.org');
  await publish(target, version('live'));
  await assert.rejects(publish(target, version('next'), 'wrong'), /Wrong key/);
  await assert.rejects(publish(target, version('next'), ' '), /Deployment|settings/);
  // A package from before pages had a CSS file.
  const refuse = async (_, { method }) => new Response('Unexpected file in the package.', { status: method === 'PUT' ? 422 : 404 });
  await assert.rejects(
    push(target, version('next'), { secret: async () => key, request: refuse }),
    /The package on deploy\.example\.org is too old for this version\. Update it/
  );
  const release = hash('next');
  const page = Buffer.from('x').toString('base64');
  const marker = Buffer.from(release).toString('base64');
  const good = { 'index.html': page, 'contentera-release.txt': marker };
  const send = (files, { checksum, path = 'www.example.org/releases/' + release, body } = {}) => {
    const packed = body ?? gzipSync(JSON.stringify({ files }));
    return call(host, '/v1/sites/' + path, {
      method: 'PUT',
      body: packed,
      headers: {
        authorization: 'Bearer ' + key,
        'x-contentera-site': 'one',
        'x-contentera-sha256': checksum ?? hash(packed)
      }
    });
  };
  for (const [reason, reply] of Object.entries({
    'path outside the folder': () => send({ ...good, '../../escape.html': page }),
    'absolute path': () => send({ ...good, '/etc/x.txt': page }),
    'unknown file type': () => send({ ...good, 'run.sh': page }),
    'no home page': () => send({ 'contentera-release.txt': marker }),
    'another version': () => send({ ...good, 'contentera-release.txt': page }),
    'damaged upload': () => send(good, { checksum: hash('other') }),
    'not a package': () => send(null, { body: Buffer.from('hello') }),
    'too large when unpacked': () => send(null, { body: gzipSync(Buffer.alloc(130_000_000)) }),
    'invalid address': () => send(good, { path: '..%2F..%2Fetc/releases/' + release }),
    'invalid version': () => send(good, { path: 'www.example.org/releases/latest' }),
    'the receiving address itself': () => send(good, { path: host + '/releases/' + release })
  })) {
    assert.equal((await reply()).status, 422, reason);
  }
  await assert.rejects(access(join(dir, 'escape.html')));
  assert.deepEqual(await readdir(join(dir, 'incoming')), []);
  assert.equal(await (await call('www.example.org')).text(), '<main>live</main>');
  assert.equal((await call('www.example.org', '/v1/sites')).status, 404);
  assert.equal((await call(host, '/v1/sites')).status, 401);
});

test('old versions are cleaned up and a damaged website does not stop the others', async (t) => {
  const { dir, publish } = await setup(t);
  for (let n = 0; n < 13; n++) await publish(site('one.example.org'), version('v' + n));
  await publish(site('two.example.org', 'two'), version('two'));
  const kept = await readdir(join(dir, 'sites/one.example.org/releases'));
  assert.equal(kept.length, 10);
  assert.ok(kept.includes(version('v12').digest));
  await writeFile(join(dir, 'sites/one.example.org/site.json'), '{');
  const again = new Sites(dir, host);
  await again.init();
  assert.deepEqual([...again.sites.keys()], ['two.example.org']);
});

test('settings are checked and the server package matches the CMS settings', async () => {
  const valid = { name: 'server', provider: 'remote', site: 'one', domain: 'www.example.org' };
  for (const change of [
    { endpoint: 'http://' + host },
    { endpoint: 'https://' + host + '/path' },
    { endpoint: 'https://www.example.org' },
    { endpoint: 'https://' + host, aliases: ['bad address'] },
    { endpoint: 'https://' + host, aliases: [host] }
  ])
    assert.throws(() => configured([{ ...valid, ...change }]));
  const script = new URL('package.mjs', import.meta.url).pathname;
  const files = unzipSync(
    execFileSync(process.execPath, [script, host, 'one', 'www.example.org', 'example.org'])
  );
  const text = (name) => Buffer.from(files[name]).toString();
  const [target] = configured(JSON.parse(text('cms/targets.json')));
  assert.deepEqual([target.domain, target.aliases], ['www.example.org', ['example.org']]);
  assert.match(text('contentera-server/.env'), new RegExp('DEPLOY_KEY=' + text('cms/tokens/' + target.name) + '\n'));
  for (const name of ['compose.yaml', 'Caddyfile', 'receiver.mjs']) assert.ok(files['contentera-server/' + name].length);
  await assert.rejects(start({ dir: '/nowhere', key: 'short', host }), /DEPLOY_KEY/);
});
