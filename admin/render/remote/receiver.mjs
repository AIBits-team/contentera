// Runs on the server that hosts the websites. It has no dependencies, so the stock Node image can run it.
// It stores each published website, switches versions and answers visitors by web address.
import { createServer } from 'node:http';
import { createHash, randomUUID, timingSafeEqual } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { mkdir, open, readdir, readFile, rename, rm, stat, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { promisify } from 'node:util';
import { gunzip } from 'node:zlib';

const inflate = promisify(gunzip);
const hostname = /^(?=.{1,253}$)(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z][a-z0-9-]{0,61}[a-z0-9]$/;
const digest = /^[a-f0-9]{64}$/;
const siteId = /^[a-zA-Z0-9_-]{1,90}$/;
// No empty, "." or ".." segments and only the file types that Contentera writes.
const fileName = /^(?:[a-zA-Z0-9_-]+\/)*[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)*\.(html|txt|xml|webp|png|jpg|svg|woff2|woff|ttf|otf|js|mjs|css|webmanifest)$/;
const hashed = /^(img|icon|font|site|studio|box)-[a-f0-9]+\.[a-z0-9]+$/;
const types = {
  html: 'text/html; charset=utf-8',
  txt: 'text/plain; charset=utf-8',
  xml: 'application/xml; charset=utf-8',
  js: 'text/javascript; charset=utf-8',
  mjs: 'text/javascript; charset=utf-8',
  css: 'text/css; charset=utf-8',
  webmanifest: 'application/manifest+json',
  svg: 'image/svg+xml',
  webp: 'image/webp',
  png: 'image/png',
  jpg: 'image/jpeg',
  woff2: 'font/woff2',
  woff: 'font/woff',
  ttf: 'font/ttf',
  otf: 'font/otf'
};
// The same rules as in policy.mjs. This file must work alone.
const boxPolicy =
  "sandbox allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox; default-src 'self' https: data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src https: wss:; base-uri 'none'";
const maxUpload = 160_000_000;
const maxExpanded = 240_000_000;
const maxFiles = 10_000;
const keep = 10;

function fail(status, message) {
  throw Object.assign(Error(message), { status });
}
const sha = (data) => createHash('sha256').update(data).digest();

async function save(file, text) {
  const next = file + '.' + randomUUID();
  const handle = await open(next, 'wx');
  try {
    await handle.writeFile(text);
    await handle.sync();
  } finally {
    await handle.close();
  }
  await rename(next, file);
}
async function readBody(req, limit) {
  if (Number(req.headers['content-length']) > limit) fail(413, 'Upload too large.');
  const chunks = [];
  let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > limit) fail(413, 'Upload too large.');
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

export class Sites {
  sites = new Map(); // main address -> { site, active, aliases, releases }
  addresses = new Map(); // every address -> main address
  files = new Map(); // main address -> Map(file name -> size)
  busy = false;
  constructor(dir, reserved = '') {
    this.dir = dir;
    this.reserved = reserved;
  }
  folder(domain, release = '') {
    return join(this.dir, 'sites', domain, release && 'releases', release);
  }
  async init() {
    await mkdir(join(this.dir, 'sites'), { recursive: true });
    // Uploads that were cut off by a restart.
    await rm(join(this.dir, 'incoming'), { recursive: true, force: true });
    await mkdir(join(this.dir, 'incoming'));
    for (const domain of await readdir(join(this.dir, 'sites'))) {
      if (!hostname.test(domain)) continue;
      try {
        const record = JSON.parse(await readFile(join(this.folder(domain), 'site.json'), 'utf8'));
        this.files.set(domain, await this.index(domain, record.active));
        this.register(domain, record);
      } catch (e) {
        // One damaged website must not stop the others. An upload that was never activated has no record.
        if (e.code !== 'ENOENT') console.error('Skipped ' + domain + ': ' + e.message);
      }
    }
  }
  register(domain, record) {
    for (const [address, main] of this.addresses) if (main === domain) this.addresses.delete(address);
    for (const address of [domain, ...record.aliases]) this.addresses.set(address, domain);
    this.sites.set(domain, record);
  }
  async index(domain, release) {
    const root = this.folder(domain, release);
    const found = new Map();
    for (const entry of await readdir(root, { recursive: true, withFileTypes: true }))
      if (entry.isFile()) {
        const file = join(entry.parentPath, entry.name);
        found.set(file.slice(root.length + 1), (await stat(file)).size);
      }
    if (!found.has('index.html')) fail(500, 'Stored version is incomplete.');
    return found;
  }
  // An address belongs to the first website that uses it, so one website never replaces another.
  claim(domain, site, aliases = []) {
    if (!siteId.test(site ?? '')) fail(422, 'Invalid website.');
    if (!Array.isArray(aliases) || aliases.length > 10) fail(422, 'Invalid addresses.');
    for (const address of [domain, ...aliases]) {
      if (typeof address !== 'string' || !hostname.test(address) || address === this.reserved)
        fail(422, 'Invalid web address.');
      const main = this.addresses.get(address);
      if (main && this.sites.get(main).site !== site)
        fail(409, address + ' already belongs to another website.');
    }
  }
  async exclusive(work) {
    if (this.busy) fail(429, 'Another website is being published. Try again shortly.');
    this.busy = true;
    try {
      return await work();
    } finally {
      this.busy = false;
    }
  }
  async has(domain, release) {
    try {
      return (await stat(this.folder(domain, release))).isDirectory();
    } catch (e) {
      if (e.code === 'ENOENT') return false;
      throw e;
    }
  }
  async store(domain, release, packed, checksum) {
    if (sha(packed).toString('hex') !== checksum) fail(422, 'The upload was damaged. Send it again.');
    if (await this.has(domain, release)) return;
    let files;
    try {
      files = Object.entries(JSON.parse(await inflate(packed, { maxOutputLength: maxExpanded })).files);
    } catch {
      fail(422, 'The upload is not a website package.');
    }
    if (files.length > maxFiles) fail(422, 'Too many files.');
    for (const [name, data] of files)
      if (!fileName.test(name) || name.length > 300 || typeof data !== 'string')
        fail(422, 'Unexpected file in the package.');
    const marker = files.find(([name]) => name === 'contentera-release.txt')?.[1];
    if (!files.some(([name]) => name === 'index.html') || Buffer.from(marker ?? '', 'base64').toString() !== release)
      fail(422, 'The package does not match this version.');
    const incoming = join(this.dir, 'incoming', randomUUID());
    try {
      for (const [name, data] of files) {
        const file = join(incoming, name);
        await mkdir(dirname(file), { recursive: true });
        await writeFile(file, Buffer.from(data, 'base64'), { flag: 'wx' });
      }
      await mkdir(join(this.folder(domain), 'releases'), { recursive: true });
      await rename(incoming, this.folder(domain, release));
    } finally {
      await rm(incoming, { recursive: true, force: true });
    }
  }
  // The same website got another main address, so its earlier entry is no longer used.
  async retire(domain, aliases) {
    for (const main of new Set([domain, ...aliases].map((address) => this.addresses.get(address))))
      if (main && main !== domain) await this.remove(main);
  }
  async remove(domain) {
    for (const [address, main] of this.addresses) if (main === domain) this.addresses.delete(address);
    this.sites.delete(domain);
    this.files.delete(domain);
    // Without its record a website does not come back after a restart, even if the rest cannot be deleted.
    await rm(join(this.folder(domain), 'site.json'), { force: true });
    await rm(this.folder(domain), { recursive: true, force: true });
  }
  async activate(domain, release, site, aliases) {
    if (!(await this.has(domain, release))) fail(404, 'This version is not on the server yet.');
    const files = await this.index(domain, release);
    const earlier = this.sites.get(domain)?.releases ?? [];
    const releases = [release, ...earlier.filter((r) => r !== release)];
    const record = { site, active: release, aliases, releases: releases.slice(0, keep) };
    await save(join(this.folder(domain), 'site.json'), JSON.stringify(record));
    // The switch: visitors get the old version before these lines and the new one after them.
    await this.retire(domain, aliases);
    this.files.set(domain, files);
    this.register(domain, record);
    for (const old of await readdir(join(this.folder(domain), 'releases')))
      if (!record.releases.includes(old))
        await rm(this.folder(domain, old), { recursive: true, force: true }).catch((e) =>
          console.error('Could not delete an old version: ' + e.message)
        );
    return record;
  }
}

async function manage(req, res, sites, key) {
  const sent = /^Bearer (.+)$/.exec(req.headers.authorization ?? '')?.[1] ?? '';
  if (!timingSafeEqual(sha(sent), key)) fail(401, 'Wrong key.');
  if (req.method === 'GET' && req.url === '/v1/sites')
    return [...sites.sites].map(([domain, record]) => ({ domain, ...record }));
  const [, whole] = /^\/v1\/sites\/([^/]+)$/.exec(req.url) ?? [];
  if (whole && req.method === 'DELETE')
    return sites.exclusive(async () => {
      sites.claim(whole, req.headers['x-contentera-site']);
      await sites.remove(whole);
      return { removed: whole };
    });
  const [, domain, release] = /^\/v1\/sites\/([^/]+)\/releases\/([^/]+)$/.exec(req.url) ?? [];
  if (!release) fail(404, 'Not found.');
  if (!digest.test(release)) fail(422, 'Invalid version.');
  if (req.method === 'PUT') {
    sites.claim(domain, req.headers['x-contentera-site']);
    return sites.exclusive(async () => {
      await sites.store(domain, release, await readBody(req, maxUpload), req.headers['x-contentera-sha256']);
      return { stored: release };
    });
  }
  if (req.method === 'POST') {
    let body;
    try {
      body = JSON.parse(await readBody(req, 10_000));
    } catch (e) {
      fail(e.status ?? 422, e.status ? e.message : 'Expected JSON.');
    }
    const { site, aliases = [] } = body ?? {};
    return sites.exclusive(() => {
      sites.claim(domain, site, aliases);
      return sites.activate(domain, release, site, aliases);
    });
  }
  fail(405, 'Not allowed.');
}

function visit(req, res, sites, host) {
  if (!['GET', 'HEAD'].includes(req.method)) fail(405, 'Read only.');
  const domain = sites.addresses.get(host);
  if (!domain) fail(404, 'No website is connected to this address.');
  const [path, query] = req.url.split(/\?(.*)/s);
  const tail = query ? '?' + query : '';
  // Always a full address, because a path such as //example.org would lead to another website.
  const forward = (to) => {
    res.writeHead(308, { Location: 'https://' + domain + to, 'Cache-Control': 'no-cache' });
    res.end();
  };
  if (!path.startsWith('/')) fail(400, 'Bad request.');
  if (host !== domain) return forward(req.url);
  if (path !== '/' && path.endsWith('/')) return forward(path.replace(/\/+$/, '') + tail);
  const files = sites.files.get(domain);
  const { active } = sites.sites.get(domain);
  // Only names from the stored list are opened, so a path can never leave the website's folder.
  let name = [path.slice(1), path.slice(1) + '/index.html', path === '/' && 'index.html'].find((n) => files.has(n));
  if (!name) {
    res.statusCode = 404;
    name = '404.html';
    if (!files.has(name)) fail(404, 'Page not found.');
  }
  const fixed = hashed.test(name);
  const tag = 'W/"' + (fixed ? name : active + name) + '"';
  res.setHeader('Content-Type', types[name.split('.').pop()]);
  if (name.startsWith('box-')) res.setHeader('Content-Security-Policy', boxPolicy);
  res.setHeader('Cache-Control', fixed ? 'public, max-age=31536000, immutable' : 'no-cache');
  res.setHeader('ETag', tag);
  if (res.statusCode === 200 && req.headers['if-none-match']?.split(/,\s*/).includes(tag)) {
    res.writeHead(304);
    return res.end();
  }
  res.setHeader('Content-Length', files.get(name));
  if (req.method === 'HEAD') return res.end();
  const file = createReadStream(join(sites.folder(domain, active), name));
  file.on('error', () => res.destroy());
  res.on('close', () => file.destroy());
  file.pipe(res);
}

export async function start({ dir, key, host, port = 8080, askPort = 8081 }) {
  if (!hostname.test(host ?? '')) throw Error('Set DEPLOY_HOST to the address that receives websites.');
  if (!key || key.length < 32) throw Error('Set DEPLOY_KEY to a random value of at least 32 characters.');
  const sites = new Sites(dir, host);
  await sites.init();
  const expected = sha(key);
  const web = createServer(async (req, res) => {
    res.setHeader('X-Content-Type-Options', 'nosniff');
    // YouTube refuses to play without a referrer.
    res.setHeader('Referrer-Policy', 'strict-origin-when-cross-origin');
    const asked = (req.headers.host ?? '').toLowerCase().replace(/:\d+$/, '').replace(/\.$/, '');
    try {
      if (asked !== host) return visit(req, res, sites, asked);
      const result = await manage(req, res, sites, expected);
      res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
      res.end(JSON.stringify(result));
    } catch (e) {
      if (!e.status) console.error(e);
      if (res.headersSent) return res.destroy();
      const headers = { 'Content-Type': 'text/plain; charset=utf-8', 'Cache-Control': 'no-store' };
      // The rest of a refused upload is not read.
      if (!req.complete) headers.Connection = 'close';
      res.writeHead(e.status ?? 500, headers);
      res.end(e.status ? e.message : 'Unavailable.');
    }
  });
  // Caddy asks here before it requests a certificate. Never expose this port.
  const ask = createServer((req, res) => {
    const domain = new URL(req.url, 'http://ask').searchParams.get('domain');
    res.writeHead(req.url === '/health' || sites.addresses.has(domain) ? 200 : 404).end();
  });
  await Promise.all(
    [
      [web, port],
      [ask, askPort]
    ].map(([server, at]) => new Promise((ok, no) => server.once('error', no).listen(at, ok)))
  );
  return { web, ask, sites };
}

if (process.env.DEPLOY_KEY) {
  const { web, ask } = await start({
    dir: process.env.DATA_DIR || '/home/node',
    key: process.env.DEPLOY_KEY,
    host: process.env.DEPLOY_HOST
  });
  console.log('Ready to receive websites at ' + process.env.DEPLOY_HOST);
  for (const signal of ['SIGTERM', 'SIGINT'])
    process.once(signal, () => {
      web.close();
      ask.close();
      web.closeIdleConnections();
    });
}
