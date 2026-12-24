import { assetName } from './images.mjs';
import { farewell } from './installable.mjs';
import { boxPolicy } from './policy.mjs';
import { publish as sendNetlify } from './netlify.mjs';
import { zipSync } from '../build-render/compiler.js';
import { readFile, writeFile, mkdir, rename, symlink, appendFile, mkdtemp, rm } from 'node:fs/promises';
import { createHash, randomUUID } from 'node:crypto';
import { dirname, join } from 'node:path';
import { tmpdir } from 'node:os';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { gzip } from 'node:zlib';
const run = promisify(execFile);
const compress = promisify(gzip);
const slug = /^[a-z][a-z0-9-]{0,54}[a-z0-9]$/;
export function check(ok, message = 'Invalid hosting settings.') {
  if (!ok) throw Object.assign(Error(message), { status: 422 });
}
export function validateDomain(domain) {
  check(
    typeof domain === 'string' &&
      domain.length <= 253 &&
      /^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$/.test(domain),
    'Enter a lowercase hostname without a scheme or path.'
  );
}
export const robots = 'User-agent: *\nAllow: /\n';
// Names contain a digest of the content, so browsers can keep these files.
const forever = 'public, max-age=31536000, immutable';
const listed = ['robots.txt', 'sitemap.xml', '404.html', 'manifest.webmanifest', 'sw.js'];
/** `flat` names pages the way Cloudflare Pages and Netlify serve without a redirect: about.html answers /about. */
export function publicFiles(release, flat = false) {
  const out = new Map();
  for (const [path, page] of Object.entries(release.files)) {
    const html = release.away?.[path] ?? page;
    // A path of its own only works on the server that also takes the answers.
    check(
      !html.includes(' data-post="/_forms/'),
      'A form on this version cannot reach Contentera from another server. Choose how it works in Publish, then publish again.'
    );
    check(path === '/' || /^\/[a-z0-9-]+(?:\/[a-z0-9-]+)*$/.test(path));
    out.set(path === '/' ? 'index.html' : path.slice(1) + (flat ? '.html' : '/index.html'), html);
  }
  check(out.has('index.html') && /^studio-[a-f0-9]{64}\.mjs$/.test(release.asset));
  if ([...out.values()].some((s) => s.includes('/' + release.asset))) out.set(release.asset, release.runtime);
  // Releases saved before pictures became files keep their fonts under another name.
  for (const [name, data] of Object.entries(release.assets ?? release.fonts ?? {})) {
    check(assetName.test(name));
    out.set(name, Buffer.from(data, 'base64'));
  }
  out.set('robots.txt', robots);
  out.set('sw.js', farewell);
  out.set('contentera-release.txt', release.digest);
  out.set(
    '404.html',
    '<!doctype html><title>Page unavailable</title><h1>Page not found</h1><a href="/">Home</a>'
  );
  for (const [name, text] of Object.entries(release.extras ?? {})) {
    check(listed.includes(name) || /^(?:[a-z0-9-]+\/)*rss\.xml$/.test(name));
    out.set(name, text);
  }
  return out;
}
function worker(project, domain) {
  check(slug.test(project));
  if (domain) validateDomain(domain);
  return JSON.stringify(
    {
      name: project,
      compatibility_date: '2025-04-01',
      assets: {
        directory: './public',
        // Canonical addresses have no slash at the end.
        html_handling: 'drop-trailing-slash',
        not_found_handling: '404-page'
      },
      ...(domain ? { routes: [{ pattern: domain, custom_domain: true }] } : {})
    },
    null,
    2
  );
}
// Cloudflare reads this file for both Workers and Pages, and Netlify reads it too.
// Endings are listed because a page can have an address such as /site-map.
export const headers = Object.entries({
  img: ['webp', 'png', 'jpg', 'svg'],
  icon: ['png', 'svg'],
  font: ['woff2', 'woff', 'ttf', 'otf'],
  site: ['js', 'css'],
  studio: ['mjs'],
  box: ['html']
})
  .flatMap(([kind, ends]) => ends.map((end) => '/' + kind + '-*.' + end))
  .map((path) => path + '\n  Cache-Control: ' + forever + '\n')
  // Cloudflare and Netlify also serve a page without its ending.
  .concat('/box-*\n  Content-Security-Policy: ' + boxPolicy + '\n')
  .join('');
const caddy =
  ' {\n root * /srv\n encode gzip zstd\n try_files {path} {path}/index.html\n @assets path_regexp ^/(img|icon|font|site|studio|box)-[a-f0-9]+\\.[a-z0-9]+$\n header @assets Cache-Control "' +
  forever +
  '"\n @boxes path /box-*\n header @boxes Content-Security-Policy "' +
  boxPolicy +
  '"\n handle_errors {\n  header Cache-Control no-cache\n  rewrite * /404.html\n  file_server\n }\n file_server\n}\n';
export function bundle(release, { provider = 'static', project = '', domain = '' } = {}) {
  check(['static', 'workers', 'pages', 'docker'].includes(provider));
  const files = Object.create(null);
  const add = (name, text) => {
    files[name] = Buffer.from(text);
  };
  if (provider === 'workers' || provider === 'pages') add('public/_headers', headers);
  for (const [key, value] of publicFiles(release, provider === 'pages'))
    add((provider === 'static' ? '' : 'public/') + key, value);
  if (provider === 'workers') {
    add('wrangler.json', worker(project, domain));
    add(
      'README.txt',
      'With Wrangler 4 authenticated, run wrangler deploy from this folder. Review routes first.\n'
    );
  }
  if (provider === 'pages') {
    check(slug.test(project));
    add(
      'README.txt',
      'Run wrangler pages deploy public --project-name ' +
        project +
        ' for an existing Pages project. Manage custom domains in Pages.\n'
    );
  }
  if (provider === 'docker') {
    if (domain) validateDomain(domain);
    add('Caddyfile', (domain || ':80') + caddy);
    add(
      'compose.yaml',
      'services:\n  web:\n    image: caddy:2-alpine\n    restart: unless-stopped\n    ports:\n' +
        (domain ? '      - "80:80"\n      - "443:443"\n' : '      - "127.0.0.1:8090:80"\n') +
        '    volumes:\n      - ./public:/srv:ro\n      - ./Caddyfile:/etc/caddy/Caddyfile:ro\n      - certificates:/data\nvolumes:\n  certificates:\n'
    );
    add(
      'README.txt',
      'Run docker compose up -d in this folder. ' +
        (domain
          ? 'Point DNS at this VPS and open ports 80 and 443 for automatic HTTPS.'
          : 'Local test at http://127.0.0.1:8090/') +
        '\n'
    );
  }
  return Buffer.from(zipSync(files, { level: 5 }));
}
export function configured(targets) {
  check(Array.isArray(targets));
  const seen = new Set();
  return targets.map((t) => {
    check(
      typeof t.name === 'string' &&
        slug.test(t.name) &&
        !seen.has(t.name) &&
        typeof t.site === 'string' &&
        ['workers', 'pages', 'netlify', 'vps', 'remote', 'custom'].includes(t.provider)
    );
    seen.add(t.name);
    validateDomain(t.domain);
    if (['workers', 'pages'].includes(t.provider))
      check(typeof t.project === 'string' && slug.test(t.project) && /^[a-f0-9]{32}$/.test(t.account));
    if (t.provider === 'netlify')
      check(typeof t.siteId === 'string' && /^[a-zA-Z0-9-]{1,64}$/.test(t.siteId));
    if (t.provider === 'pages' && t.branch !== undefined)
      check(typeof t.branch === 'string' && /^[a-zA-Z0-9][a-zA-Z0-9_./-]{0,60}$/.test(t.branch));
    if (t.provider === 'custom') {
      const url = new URL(t.endpoint);
      check(url.protocol === 'https:' && !url.username && !url.password && !url.search && !url.hash);
    }
    if (t.provider === 'remote') {
      const url = new URL(t.endpoint);
      check(url.protocol === 'https:' && url.origin === t.endpoint && url.hostname !== t.domain);
      check(t.aliases === undefined || (Array.isArray(t.aliases) && t.aliases.length <= 10));
      for (const alias of t.aliases ?? []) {
        validateDomain(alias);
        check(alias !== t.domain && alias !== url.hostname);
      }
    }
    const revision = createHash('sha256').update(JSON.stringify(t)).digest('hex');
    return { ...t, revision };
  });
}
async function writeSite(root, release, flat) {
  for (const [key, value] of publicFiles(release, flat)) {
    const file = join(root, key);
    await mkdir(dirname(file), { recursive: true });
    await writeFile(file, value, { flag: 'wx' });
  }
}
/** Sends a version to render/remote/receiver.mjs. A version that is already there is only switched on. */
async function sendRemote(t, release, token, request) {
  const call = async (method, body, headers, wait) => {
    try {
      return await request(t.endpoint + '/v1/sites/' + t.domain + '/releases/' + release.digest, {
        method,
        redirect: 'error',
        headers: { authorization: 'Bearer ' + token, 'x-contentera-site': t.site, ...headers },
        body,
        signal: AbortSignal.timeout(wait)
      });
    } catch {
      check(false, 'Could not reach ' + t.endpoint + '. Check that the server is running and its DNS is set.');
    }
  };
  const accepted = async (response) => {
    if (response.ok) return;
    const answer = await response.text();
    // A package from before pages had a CSS file refuses it.
    check(
      answer !== 'Unexpected file in the package.',
      'The package on ' + new URL(t.endpoint).hostname + ' is too old for this version. Update it, then publish again.'
    );
    check(false, 'The website server answered: ' + answer.slice(0, 200));
  };
  const activate = () =>
    call(
      'POST',
      JSON.stringify({ site: t.site, aliases: t.aliases ?? [] }),
      { 'content-type': 'application/json' },
      30000
    );
  const known = await activate();
  if (known.status !== 404) return accepted(known);
  const files = {};
  for (const [name, data] of publicFiles(release)) files[name] = Buffer.from(data).toString('base64');
  const body = await compress(JSON.stringify({ files }));
  const headers = {
    'content-type': 'application/gzip',
    'x-contentera-sha256': createHash('sha256').update(body).digest('hex')
  };
  await accepted(await call('PUT', body, headers, 300000));
  await accepted(await activate());
}
export async function push(
  t,
  release,
  { request = fetch, command = run, secret = readFile, root = '/releases/hosts' } = {}
) {
  if (t.provider === 'vps') {
    const parent = join(root, t.name),
      dir = join(parent, randomUUID());
    await writeSite(dir, release);
    const link = dir + '.next';
    await symlink(dir.split('/').pop(), link);
    await rename(link, join(parent, 'current'));
    return;
  }
  const token = (await secret('/run/secrets/' + t.name, 'utf8')).trim();
  check(token.length > 0);
  if (t.provider === 'remote') return sendRemote(t, release, token, request);
  if (t.provider === 'netlify') return sendNetlify(request, token, t, release);
  if (t.provider === 'custom') {
    const response = await request(t.endpoint, {
      method: 'POST',
      redirect: 'error',
      headers: {
        authorization: 'Bearer ' + token,
        'content-type': 'application/zip',
        'x-contentera-release': release.digest
      },
      body: bundle(release),
      signal: AbortSignal.timeout(60000)
    });
    check(response.ok, 'The deployment endpoint rejected the package.');
    return;
  }
  const cwd = await mkdtemp(join(tmpdir(), 'contentera-'));
  try {
    await writeSite(join(cwd, 'public'), release, t.provider === 'pages');
    await writeFile(join(cwd, 'public', '_headers'), headers);
    if (t.provider === 'workers') await writeFile(join(cwd, 'wrangler.json'), worker(t.project, t.domain));
    await command(
      'wrangler',
      t.provider === 'workers'
        ? ['deploy']
        : ['pages', 'deploy', 'public', '--project-name', t.project, '--branch', t.branch || 'main'],
      {
        cwd,
        timeout: 120000,
        env: {
          PATH: process.env.PATH,
          HOME: cwd,
          CI: 'true',
          WRANGLER_SEND_METRICS: 'false',
          CLOUDFLARE_ACCOUNT_ID: t.account,
          CLOUDFLARE_API_TOKEN: token
        }
      }
    );
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
}
export async function verify(t, digest, request = fetch) {
  const r = await request('https://' + t.domain + '/contentera-release.txt', {
    redirect: 'error',
    signal: AbortSignal.timeout(8000),
    cache: 'no-store'
  });
  check(r.ok && (await r.text()).trim() === digest, 'HTTPS release marker does not match.');
}
/** The first visit to a new address requests its certificate, which can take a few seconds. */
async function verifySoon(t, digest, tries) {
  for (let left = tries; ; left--)
    try {
      return await verify(t, digest);
    } catch (e) {
      if (left <= 1) throw e;
      await new Promise((ok) => setTimeout(ok, 4000));
    }
}
/** The upload finished, whether or not its address answered yet. */
export const arrived = ['Verified', 'HTTPS unverified'];
/** The newest events, and always the one that says which version is online. */
function recent(events, count) {
  const some = events.slice(-count);
  const online = events.findLast((e) => arrived.includes(e.state));
  return online && !some.includes(online) ? [online, ...some] : some;
}
export class Hosting {
  locks = new Set();
  /** `stores` hold the places that were connected in the Publish tab. */
  constructor(dir, targets, ...stores) {
    this.dir = dir;
    this.fixed = configured(targets);
    this.stores = stores;
  }
  get targets() {
    return [...this.fixed, ...this.stores.flatMap((s) => s.targets)];
  }
  store(name) {
    return this.stores.find((s) => s.entry(name));
  }
  async list(site) {
    const result = [];
    for (const t of this.targets.filter((t) => t.site === site)) {
      let events = [];
      try {
        events = (await readFile(join(this.dir, t.name + '.log'), 'utf8'))
          .trim()
          .split('\n')
          .map((l) => JSON.parse(l))
          .filter((e) => e.revision === t.revision);
      } catch (e) {
        if (e.code !== 'ENOENT') throw e;
      }
      const store = this.store(t.name);
      result.push({
        name: t.name,
        provider: t.provider,
        domain: t.domain,
        revision: t.revision,
        events: recent(events, 20).reverse(),
        // Only places that were connected in the Publish tab can be changed there.
        ...store?.describe(store.entry(t.name))
      });
    }
    return result;
  }
  /** Where people sign in to Contentera. Outside code there could act with their account. */
  shared = () => false;
  /**
   * Forgets the places that were connected for a website. The ones in `offline` are taken offline first,
   * the ones in `keep` stay as they are. A place that stops this keeps its connection, so it can be tried again.
   */
  async forget(site, { offline = [], keep = [] } = {}) {
    check(Array.isArray(offline) && Array.isArray(keep));
    const own = this.stores.flatMap((store) =>
      store.targets.filter((t) => t.site === site).map(({ name }) => ({ store, name }))
    );
    // Nothing stays online without the administrator knowing.
    check(
      own.every(({ name }) => offline.includes(name) !== keep.includes(name)),
      'The places of this website changed. Close this window, then try again.'
    );
    check(!own.some(({ name }) => this.locks.has(name)), 'This website is being published. Try again shortly.');
    for (const { name } of own) this.locks.add(name);
    try {
      for (const { store, name } of own) {
        if (offline.includes(name)) await store.takeDown(site, name);
        await store.remove(site, name);
        await rm(join(this.dir, name + '.log'), { force: true });
      }
    } finally {
      for (const { name } of own) this.locks.delete(name);
    }
  }
  /** Automatic updates write a lot, and nobody reads the oldest events. */
  async trim({ name, revision }) {
    const file = join(this.dir, name + '.log');
    const lines = (await readFile(file, 'utf8').catch(() => '')).trim().split('\n');
    if (lines.length < 400) return;
    const events = lines.map((l) => JSON.parse(l)).filter((e) => e.revision === revision);
    await writeFile(file + '.next', recent(events, 100).map((e) => JSON.stringify(e) + '\n').join(''));
    await rename(file + '.next', file);
  }
  async deliver(site, release, request, user) {
    const t = this.targets.find(
      (t) => t.site === site && t.name === request.name && t.revision === request.revision
    );
    check(t && release.site === site, 'Target changed. Refresh the dashboard.');
    check(!this.locks.has(t.name), 'Deployment already running.');
    this.locks.add(t.name);
    try {
      const [status] = (await this.list(site)).filter((v) => v.name === t.name);
      check(
        (status.events[0]?.id ?? null) === request.previous,
        'Deployment history changed. Refresh before continuing.'
      );
      check(
        !this.shared(release, { ...t, ...status }),
        'This address is also where you sign in to Contentera. Give the website its own address, or publish without outside code.'
      );
      await this.trim(t);
      const record = (state) =>
        appendFile(
          join(this.dir, t.name + '.log'),
          JSON.stringify({
            state,
            id: randomUUID(),
            at: new Date().toISOString(),
            revision: t.revision,
            release: release.id,
            user
          }) + '\n'
        );
      if (!request.verifyOnly) {
        await record('Deploying');
        const store = this.store(t.name);
        const key = store?.entry(t.name).key;
        try {
          await push(t, release, key && { secret: async () => key });
        } catch (e) {
          await record('Upload failed');
          // Says that the key was refused, when that is the reason.
          if ((!e.status || e.refused) && store) await store.check(site, t.name);
          check(false, e.status ? e.message : 'Deployment failed. Check provider configuration and credentials.');
        }
      }
      try {
        // A new address at a hosting service needs up to a minute before it answers everywhere.
        const tries = !this.store(t.name) && t.provider !== 'remote' ? 1 : t.provider === 'remote' || request.verifyOnly ? 5 : 15;
        await verifySoon(t, release.digest, tries);
        await record('Verified');
      } catch {
        await record('HTTPS unverified');
      }
    } finally {
      this.locks.delete(t.name);
    }
  }
}
