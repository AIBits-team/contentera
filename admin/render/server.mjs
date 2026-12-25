import { ByteCache, keyOf, loadFeeds, refresher } from './content.mjs';
const pageCache = new ByteCache(64000000);
import { gzip } from 'node:zlib';
import { promisify } from 'node:util';
import { createServer } from 'node:http';
import { createHash, randomUUID } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import {
  art,
  boxStyles,
  codes,
  contentPages,
  plan,
  prepare,
  compile,
  fontTheme,
  fontsOf,
  formsIn,
  hardToRead,
  listing,
  offlinePage,
  initialIcon,
  limit,
  parseSite,
  showcase,
  signature,
  starter,
  upgrade,
  uses,
  useTheme,
  withoutOutside
} from '../build-render/compiler.js';
import { fontAssets, ownFonts } from './fonts.mjs';
import { libraryFont } from './library.mjs';
import { icon, named, pick, previewAssets, responsive, social, types } from './images.mjs';
import { appIcons, farewell, manifest, worker } from './installable.mjs';
import { answers } from './answers.mjs';
import { LocalTarget } from './target.mjs';
import { boxPolicy, inlineScripts, policyFor, sealedFrame, sealedPolicy, stillPolicy } from './policy.mjs';
import { astroPages } from './astro.mjs';
import { heaviest, loadEntries } from './entries.mjs';
import { agentServer } from './agents.mjs';
import { Drafts, shown } from './drafts.mjs';
import { drawingOf, Themes } from './themed.mjs';
import { largest as largestTheme } from './pack.mjs';
import { arrived, bundle, Hosting, robots } from './hosting.mjs';
import { listStamps, readStamps, Updates } from './updates.mjs';
import { Clouds } from './clouds.mjs';
import { Servers } from './servers.mjs';
const small = await readFile(new URL('../build-render/site.js', import.meta.url), 'utf8');
const smallName = named('site', small, 'js');
// The cookie banner and the connected services. The name starts like the other script, so every host caches it.
const consent = await readFile(new URL('../build-render/consent.js', import.meta.url), 'utf8');
const consentName = named('site', consent, 'js');
const tester = await readFile(new URL('../build-render/test.js', import.meta.url), 'utf8');
const testerName = named('site', tester, 'js');
// Installable websites: the script of their pages, and their service worker.
const installer = await readFile(new URL('../build-render/app.js', import.meta.url), 'utf8');
const installerName = named('site', installer, 'js');
// The light and the dark version.
const look = await readFile(new URL('../build-render/look.js', import.meta.url), 'utf8');
const lookName = named('site', look, 'js');
const workerCode = await readFile(new URL('../build-render/sw.js', import.meta.url), 'utf8');
const smallFile = {
  [lookName]: Buffer.from(look).toString('base64'),
  [installerName]: Buffer.from(installer).toString('base64'),
  [smallName]: Buffer.from(small).toString('base64'),
  [consentName]: Buffer.from(consent).toString('base64'),
  [testerName]: Buffer.from(tester).toString('base64')
};
const target = new LocalTarget(process.env.RELEASE_DIR || '/releases');
const themes = new Themes(target.dir);
/** Themes that come with Contentera. */
const sampleThemes = JSON.parse(await readFile(new URL('../build-render/samples.json', import.meta.url), 'utf8'));
const sampleZip = ({ id }) => readFile(new URL('../build-render/' + id + '.zip', import.meta.url));
const drafts = new Drafts(target.dir, themes, async (ref) => {
  const found = sampleThemes.find((s) => s.id === ref?.id && s.version === ref.version);
  return found ? sampleZip(found) : null;
});
const runtime = await readFile(new URL('../build-render/runtime.mjs', import.meta.url), 'utf8');
const fontDir = new URL('../build-render/fonts/', import.meta.url);
const faces = JSON.parse(await readFile(new URL('faces.json', fontDir), 'utf8'));
const hash = (s) => createHash('sha256').update(s).digest('hex');
const asset = 'studio-' + hash(runtime) + '.mjs';
const cms = process.env.CMS_URL || 'http://contentera:8080';
const origins = new Set(
  (process.env.STUDIO_ORIGINS || 'http://localhost:8081,http://127.0.0.1:8081').split(',')
);
function fail(status, message, more) {
  throw Object.assign(Error(message), { status, ...more });
}
async function get(path, authorization) {
  const r = await fetch(cms + path, {
    headers: authorization ? { authorization } : {},
    redirect: 'error',
    signal: AbortSignal.timeout(7000)
  });
  if (!r.ok) {
    if (authorization) fail(403, 'Sign in and check website permissions.');
    const source = decodeURIComponent(path.match(/^\/items\/([^/?]+)/)?.[1] ?? 'content');
    fail(
      422,
      [401, 403].includes(r.status)
        ? 'Visitors cannot read ' + source + '. Give the Public role Read access to it.'
        : 'Could not load ' + source + ' for visitors (' + r.status + ').',
      { answer: r.status }
    );
  }
  return r.status === 204 ? null : (await r.json()).data;
}
// The drawings of the earlier design are the same on every website, so they are shared files too.
const drawings = art.map((src) => {
  const svg = decodeURIComponent(src.slice(src.indexOf(',') + 1));
  return { src, name: named('img', svg, 'svg'), data: Buffer.from(svg).toString('base64') };
});
const drawn = Object.fromEntries(drawings.map((d) => [d.name, d.data]));
function linked(html) {
  for (const { src, name } of drawings)
    html = html.replaceAll(src.replaceAll('&', '&amp;').replaceAll('"', '&quot;'), '/' + name);
  return html;
}
function letterIcon(tree) {
  const svg = initialIcon(tree);
  const name = named('icon', svg, 'svg');
  return { src: '/' + name, files: { [name]: Buffer.from(svg).toString('base64') } };
}
/** The name of the CSS file that a page uses. */
const sheetOf = (html) => /<link rel="stylesheet" href="\/(site-[a-f0-9]{16}\.css)">/.exec(html)[1];
/**
 * `few` builds content pages from a small sample of their entries. `first` says where the first page of each
 * page of the document is, because a content page has no address of its own. `draft` is a theme that is not
 * installed, and stands for the theme of the document.
 */
async function build(doc, previewPath, site = '', test, few = previewPath !== undefined, draft) {
  const { pages: designs, package: chosen } = parseSite(doc);
  const pack = draft ?? (chosen && (await themes.ready(chosen)));
  const whole = !few && !test;
  // Before the lists themselves, so that a change in between is found later.
  const lists = whole ? await listStamps(doc, get) : null;
  const known = await loadEntries(parseSite(doc), get, fail, few);
  const tree = plan(doc, known.stock, pack?.manifest);
  const first = Object.fromEntries(
    designs.flatMap(({ id, path }) => {
      const made = tree.pages.find(({ props: { page } }) => (page.of ?? page.id) === id);
      return made ? [[path, made.props.page.path]] : [];
    })
  );
  tree.look = lookName;
  if (test) tree.test = { key: test, script: testerName };
  // Studio shows and tries the pages in a frame, where nothing can be installed.
  if (!whole) tree.app = null;
  if (previewPath !== undefined) {
    const at = (path) => (p) => p.props.page.path === path;
    // A content page without entries shows its design.
    const page = tree.pages.find(at(first[previewPath] ?? previewPath)) ?? plan(doc, undefined, pack?.manifest).pages.find(at(previewPath));
    if (!page) fail(404, 'Page unavailable.');
    tree.pages = [page];
    tree.images = [...page.media];
    tree.articles = page.stories;
    tree.missing = null;
  }
  const made = await prepare(tree);
  // The test page shows where a mistake is, and a preview runs no code.
  if (made.faults.length && !test && previewPath === undefined) fail(422, made.faults[0]);
  const data = {
    images: known.images,
    stories: [],
    tables: await loadFeeds(tree, get),
    forms: { site },
    lang: tree.seo.lang
  };
  const found = { ...drawn, ...smallFile, ...known.files, ...pack?.files, ...made.files };
  const use = ({ files, ...rest }) => {
    Object.assign(found, files);
    return rest;
  };
  let size = 0;
  const loaded = new Map();
  const load = async (id) => {
    if (loaded.has(id)) return loaded.get(id);
    const item = await get('/items/studio_media/' + id);
    if (!/^data:image\/(webp|png|jpeg);base64,[a-zA-Z0-9+/]+=*$/.test(item.picture))
      fail(422, 'Invalid library image.');
    size += item.picture.length;
    if (size > 12000000) fail(422, 'Media exceeds 12 MB.');
    loaded.set(id, item);
    return item;
  };
  for (const id of tree.images) {
    if (data.images[id]) continue;
    const item = await load(id);
    data.images[id] = { ...use(await responsive(item.picture)), alt: String(item.alt ?? '') };
  }
  const scripts = pack ? await themes.dress(tree, pack, data.images) : {};
  data.icon = use(tree.seo.icon ? await icon((await load(tree.seo.icon)).picture) : letterIcon(tree)).src;
  let icons;
  if (tree.app) {
    const { icon: id, ...look } = tree.app;
    const made = await appIcons({ ...look, src: id && (await load(id)).picture });
    icons = Object.fromEntries(Object.entries(made).map(([kind, picture]) => [kind, use(picture).src]));
    data.touch = icons.full;
    Object.assign(tree.app, tree.app.dress(icons.full), { script: installerName });
  }
  data.shared = Object.create(null);
  if (tree.seo.url)
    for (let i = 0; i < tree.pages.length; i += 8)
      await Promise.all(
        tree.pages.slice(i, i + 8).map(async ({ props: { page } }) => {
          const id = tree.shared.get(page.id);
          if (!id) return;
          // The picture of an entry is a file already.
          const name = known.images[id]?.src.slice(1);
          const picture = known.files[name]
            ? 'data:' + types[name.split('.').pop()] + ';base64,' + known.files[name]
            : (await load(id)).picture;
          data.shared[page.id] = use(await social(picture)).src;
        })
      );
  if (tree.articles) {
    const rows = await get('/items/articles?limit=3&sort=-created_at&fields=title,summary');
    data.stories = rows.map((r) => ({
      title: String(r.title ?? ''),
      summary: String(r.summary ?? '').slice(0, 320)
    }));
  }
  const pagesToBuild = [...tree.pages, ...(tree.missing ? [tree.missing] : [])];
  const own = await ownFonts(
    tree.pages[0]?.props.theme?.fonts,
    new Set(pagesToBuild.flatMap((p) => fontsOf(p.props))),
    (id) => (fontTheme(id) ? pack?.fonts.items[id] : get('/items/studio_fonts/' + id))
  ).catch((e) => fail(e.status ?? 422, e.message));
  const allFaces = { ...faces, ...own.faces };
  const files = Object.create(null);
  // The same pages for other servers, where forms need a full address or give way to an email button.
  const away = Object.create(null);
  const sheets = {};
  /** The chosen engine turns these pages into HTML, by their path. */
  const write = async (some, content) => {
    if (tree.engine !== 'astro' || !some.length) {
      const { files, sheets: styles } = compile({ ...tree, pages: some }, content, asset, allFaces, smallName, consentName);
      Object.assign(sheets, styles);
      return files;
    }
    const answer = await astroPages({ ...tree, pages: some }, content, {
      faces: allFaces,
      small: smallName,
      consent: consentName
    });
    Object.assign(scripts, answer.scripts);
    Object.assign(sheets, answer.sheets);
    return Object.fromEntries(some.map(({ props: { page } }) => [page.path, answer.files[page.id]]));
  };
  const keys = new Map();
  for (const p of tree.pages) {
    // Pages with their own scripts are built each time, because the cache does not hold those.
    if (test || previewPath !== undefined || p.nodes.some((n) => ['Countdown', 'Flash banner'].includes(n.kind))) continue;
    if (tree.engine === 'astro' && p.interactive) continue;
    keys.set(p, keyOf([
      asset,
      tree.engine,
      smallName,
      lookName,
      tree.connected && [consentName, tree.connected],
      tree.styles[p.props.page.of ?? p.props.page.id],
      p.nodes.map((n) => tree.boxes[n.key]),
      p.asks && site,
      p.props,
      p.drawn,
      p.scripts,
      tree.seo,
      tree.visits,
      tree.feeds.map((f) => [f.path, f.title]),
      own.faces,
      data.icon,
      data.touch,
      tree.app && [tree.app.offer, tree.app.name, tree.app.color, tree.app.script],
      data.shared[p.props.page.id],
      tree.paths,
      [...p.media].map((id) => data.images[id]),
      p.stories ? data.stories : null,
      p.bindings.map((b) => data.tables[JSON.stringify(b)])
    ]));
  }
  const saved = new Map(tree.pages.map((p) => [p, keys.has(p) && pageCache.get(keys.get(p))]));
  const fresh = await write(tree.pages.filter((p) => !saved.get(p)), data);
  let total = 0;
  for (const p of tree.pages) {
    const { path } = p.props.page;
    // The cache holds a page together with its CSS file.
    const [html, css] = saved.get(p) ? JSON.parse(saved.get(p)) : [linked(fresh[path])];
    const name = sheetOf(html);
    files[path] = html;
    sheets[name] ??= css;
    total += Buffer.byteLength(files[path]);
    if (total > limit) fail(422, 'The pages exceed 64 MB. Shorten texts, or leave entries out.');
    if (keys.has(p)) pageCache.set(keys.get(p), JSON.stringify([html, sheets[name]]));
  }
  if (tree.reach) {
    const asking = tree.pages.filter((p) => p.asks);
    const there = await write(asking, { ...data, forms: { site, ...tree.reach } });
    for (const [path, html] of Object.entries(there)) away[path] = linked(html);
  }
  const extras = {};
  if (tree.missing) {
    const [html] = Object.values(await write([tree.missing], data));
    // A page the owner made at /404 replaces the built-in one.
    Object.assign(extras, listing(tree), { '404.html': files['/404'] ?? linked(html) });
  }
  if (tree.app) {
    const page = offlinePage(tree, data, allFaces);
    sheets[page.name] = page.css;
    const offline = { html: page.html, name: named('site', page.html, 'html') };
    found[offline.name] = Buffer.from(page.html).toString('base64');
    const text = (name) => (name === asset ? runtime : Buffer.from(scripts[name] ?? found[name] ?? '', 'base64').toString());
    extras['manifest.webmanifest'] = manifest({ app: tree.app, lang: tree.seo.lang ?? 'en', icons });
    extras['sw.js'] = worker(workerCode, {
      site,
      pages: Object.fromEntries(tree.app.paths.map((path) => [path, away[path] ?? files[path]])),
      offline,
      script: text
    });
  }
  for (const [name, css] of Object.entries(sheets)) found[name] = Buffer.from(css).toString('base64');
  const pages = [...Object.values(files), ...Object.values(extras), ...Object.values(away)];
  const plain = pick(pages, found);
  // A box and the offline page name their own files.
  const inside = Object.entries(plain).flatMap(([name, file]) => (name.endsWith('.html') ? [Buffer.from(file, 'base64').toString()] : []));
  const styles = Object.values(sheets);
  const assets = { ...plain, ...pick([...inside, ...styles], found), ...scripts, ...(await fontAssets(styles, fontDir, own)) };
  if (Object.values(assets).reduce((n, s) => n + s.length, 0) > heaviest)
    fail(422, 'Pictures and fonts exceed 96 MB. Use fewer or smaller ones.');
  return {
    files,
    extras,
    assets,
    first,
    ...(Object.keys(away).length ? { away } : {}),
    warnings: [...tree.warnings, ...made.warnings],
    // What this version was made from. Automatic updates compare it with the CMS.
    ...(whole && {
      stamps: {
        pages: Object.fromEntries(Object.entries(known.stock).map(([page, list]) => [page, Object.fromEntries(list.map((e) => [e.id, e.edited]))])),
        lists
      }
    }),
    digest: hash(JSON.stringify([files, extras, ...(tree.reach ? [away] : [])]) + asset)
  };
}
// A refreshed page can use pictures that were added to the library after its release.
const recent = new WeakMap();
const refresh = refresher(async (document, path) => {
  const result = await build(document, path, target.current?.site);
  recent.set(document, { ...recent.get(document), ...result.assets });
  return result;
});
const demo = upgrade(starter(), 'Kyoto, slowly');
demo.pages[0].blocks.find((b) => b.kind === 'Hero').text =
  'Contentera sample site · Deploy a published website from Studio to replace this example.';
const outline = plan(demo);
const mark = letterIcon(outline);
const facts = { images: {}, stories: [], icon: mark.src };
await prepare(outline);
const { files: sample, sheets: sampleSheets } = compile(outline, facts, asset, faces);
const absent = compile({ ...outline, pages: [outline.missing] }, facts, asset, faces);
const sampleExtras = { ...listing(outline), '404.html': Object.values(absent.files)[0] };
Object.assign(sampleSheets, absent.sheets);
const sampleAssets = {
  ...mark.files,
  ...Object.fromEntries(Object.entries(sampleSheets).map(([name, css]) => [name, Buffer.from(css).toString('base64')])),
  ...(await fontAssets(Object.values(sampleSheets), fontDir))
};
await target.init();
await themes.init();
await drafts.init();
const servers = new Servers(target.dir);
await servers.init();
const clouds = new Clouds(target.dir);
await clouds.init();
const hosting = new Hosting(
  target.dir,
  process.env.HOSTING_CONFIG ? JSON.parse(await readFile(process.env.HOSTING_CONFIG, 'utf8')) : [],
  servers,
  clouds
);
const signIn = [...origins, cms].map((o) => new URL(o).hostname).filter((h) => !['localhost', '127.0.0.1'].includes(h));
hosting.shared = (release, t) =>
  [t.domain, ...(t.aliases ?? []), t.address?.domain].some((d) => signIn.includes(d)) &&
  !!release.document &&
  codes(parseSite(release.document)).length > 0;
// The version of a website that visitors get in a place, without its files. Reading one takes a while.
const briefs = new Map();
async function liveIn(site, place) {
  let id = target.current?.site === site && target.current.id;
  if (place !== 'here') {
    const t = (await hosting.list(site)).find((t) => t.name === place);
    id = t?.events.find((e) => arrived.includes(e.state))?.release;
  }
  if (!id) return null;
  if (!briefs.has(id)) {
    const release = target.current?.id === id ? target.current : await target.read(id);
    if (briefs.size >= 40) briefs.delete(briefs.keys().next().value);
    briefs.set(id, {
      id,
      digest: release.digest,
      document: release.document,
      stamps: release.stamps,
      refreshPaths: release.refreshPaths ?? [],
      refresh: !!release.refreshPaths?.length,
      paths: Object.keys(release.files)
    });
  }
  return briefs.get(id);
}
export const updates = new Updates(target.dir, {
  live: liveIn,
  read: (document) => readStamps(document, get),
  /** The live design with the entries of now. The draft is never read, so nothing unpublished gets out. */
  async publish(entry, before, document, news) {
    const { site, place } = entry;
    const active = target.current?.id ?? 'sample';
    const find = async () => (await hosting.list(site)).find((t) => t.name === place);
    const there = place === 'here' ? null : await find();
    const { files, extras, assets, away, digest, stamps } = await build(document, undefined, site);
    if (digest === before.digest) return false;
    // The place can have been changed, switched off or deleted while the pages were built.
    const moved = there && (await find())?.events[0]?.id !== there.events[0]?.id;
    if (moved || !updates.active(entry)) fail(409, 'The settings changed. Try again.');
    // An upload that failed left its version here.
    const waiting = there && target.history.find((r) => r.site === site);
    const id =
      waiting?.digest === digest
        ? waiting.id
        : await target.activate(
            { site, files, away, extras, assets, asset, runtime, digest, document, stamps, refreshPaths: before.refreshPaths },
            active,
            { staged: !!there, auto: news }
          );
    if (there)
      await hosting.deliver(
        site,
        await target.read(id),
        { name: place, revision: there.revision, previous: there.events[0]?.id ?? null },
        'automatic'
      );
    const needed = (await hosting.list(site)).flatMap((t) => [t.events[0]?.release, t.events.find((e) => arrived.includes(e.state))?.release]);
    await target.prune(site, needed);
    return true;
  }
});
await updates.init();
// Asks the CMS twice a minute. Nothing else tells this service about changes, so it needs no key and no message bus.
setInterval(() => void updates.tick(), 30000).unref();
/** Websites with content pages follow their entries from the first publish on, except where every update costs money. */
const follows = (document, provider) =>
  document && contentPages(parseSite(document)).length ? provider !== 'netlify' : undefined;
// Only a website with outside code may load it, and only from the services it uses. Custom code can use any address.
const used = (document) => uses(parseSite(document));
const ownScripts = (document, files) => (document.engine === 'astro' ? inlineScripts(Object.values(files)) : []);
const boxes = (document) => boxStyles(parseSite(document));
const policies = new WeakMap();
function policyOf(release) {
  if (!release) return policyFor([]);
  if (!policies.has(release))
    policies.set(
      release,
      policyFor(
        release.document ? used(release.document) : [],
        [],
        release.document ? ownScripts(release.document, release.files) : [],
        // Versions from before pages had a CSS file keep their styles inside the page.
        Object.keys(release.assets ?? {}).some((name) => name.endsWith('.css')) ? boxes(release.document) : null
      )
    );
  return policies.get(release);
}
// Forms of the versions that visitors see now, here and on the other servers.
const kept = new Map();
async function formsOf(release) {
  if (!kept.has(release)) {
    const { document } = target.current?.id === release ? target.current : await target.read(release);
    if (kept.size >= 40) kept.delete(kept.keys().next().value);
    // The build names forms without an identifier, and so does this.
    kept.set(release, document ? formsIn({ pages: plan(document).pages.map((p) => p.props.page) }) : new Map());
  }
  return kept.get(release);
}
const receive = answers({
  async find(site, form) {
    if (!target.history.some((r) => r.site === site)) return null;
    const sent = (await hosting.list(site)).map((t) => t.events.find((e) => arrived.includes(e.state))?.release);
    for (const release of new Set([target.current?.site === site && target.current.id, ...sent])) {
      const found = release && (await formsOf(release)).get(form);
      if (found) return found;
    }
    return null;
  },
  async store(source, row) {
    const r = await fetch(cms + '/items/' + source, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(row),
      redirect: 'error',
      signal: AbortSignal.timeout(7000)
    });
    // The reason can name fields, so it stays in the log of this service.
    if (!r.ok) throw Error('Contentera refused an answer for ' + source + ' (' + r.status + ').');
  },
  addressHeader: process.env.FORMS_ADDRESS_HEADER
});
// Keys are immutable release objects. Old variants become collectible on activation.
const variants = new WeakMap();
const compress = promisify(gzip);
function acceptsGzip(value = '') {
  const tokens = value
    .toLowerCase()
    .split(',')
    .map((item) => item.trim().split(/\s*;\s*/));
  const choice = tokens.find(([name]) => name === 'gzip') ?? tokens.find(([name]) => name === '*');
  return !!choice && (choice.length === 1 || (/^q=/.test(choice[1]) && Number(choice[1].slice(2)) > 0));
}
async function serve(req, res, owner, path, body, fixed) {
  let pages = variants.get(owner);
  if (!pages) {
    pages = new Map();
    variants.set(owner, pages);
  }
  let entry = pages.get(path);
  if (entry?.source !== body) entry = null;
  if (!entry) {
    entry = { source: body, tag: 'W/"' + hash(body) + '"' };
    pages.set(path, entry);
  }
  res.setHeader('Vary', 'Accept-Encoding');
  res.setHeader('ETag', entry.tag);
  if (fixed) res.setHeader('Cache-Control', 'public, max-age=31536000, immutable');
  const tags = req.headers['if-none-match']?.split(',').map((tag) => tag.trim().replace(/^W\//, ''));
  if (tags?.includes('*') || tags?.includes(entry.tag.slice(2))) {
    res.writeHead(304);
    return res.end();
  }
  let payload = body;
  if (acceptsGzip(req.headers['accept-encoding'])) {
    entry.gzip ??= compress(body, { level: 6 });
    payload = await entry.gzip;
    res.setHeader('Content-Encoding', 'gzip');
  }
  res.setHeader('Content-Length', Buffer.byteLength(payload));
  res.end(req.method === 'HEAD' ? undefined : payload);
}
/**
 * Test pages of Studio run unpublished code. They have this address instead of Studio's, so that the code cannot
 * use anybody's account, and open only inside Studio. They are gone after a while.
 */
const tests = new Map();
function serveTest(req, res, path, inside) {
  const [, key, page] = /^\/_test\/([\w-]{36})(\/.*)$/.exec(path) ?? [];
  const test = tests.get(key);
  if (!test || test.expires < Date.now() || (!test.alone && req.headers['sec-fetch-dest'] !== 'iframe')) fail(404, 'Page not found');
  const body = Object.hasOwn(test.files, page) ? test.files[page] : test.missing;
  if (!body) fail(404, 'Page not found');
  const { html, policy } = test.sealed && !inside ? sealedFrame(path + '?inside', [...origins]) : { html: body, policy: test.policy };
  res.setHeader('Content-Security-Policy', policy);
  res.setHeader('Cache-Control', 'no-store');
  res.setHeader('X-Robots-Tag', 'noindex, nofollow');
  res.setHeader('Content-Type', 'text/html; charset=utf-8');
  res.end(req.method === 'HEAD' ? undefined : html);
}
/** Keeps a test page for a while, and says its key. */
function keep(test, key = randomUUID()) {
  for (const [old, t] of tests) if (t.expires < Date.now()) tests.delete(old);
  if (tests.size >= 12) tests.delete(tests.keys().next().value);
  tests.set(key, { ...test, expires: Date.now() + 1800000 });
  return key;
}
/** The address of a page with every section of a theme. No script runs there, so it may stand alone. */
async function previewTheme(pack) {
  const { files, assets } = await build(useTheme(showcase(pack.manifest), { ...drawingOf(pack), fonts: pack.fonts }), '/', '', undefined, true, pack);
  const key = keep({ files: { '/': Object.values(files)[0] }, assets, alone: true, policy: stillPolicy });
  return 'http://localhost:' + (live.address()?.port ?? 8082) + '/_test/' + key + '/';
}
export const live = createServer(async (req, res) => {
  res.setHeader('X-Content-Type-Options', 'nosniff');
  res.setHeader('Referrer-Policy', 'no-referrer');
  res.setHeader('Content-Security-Policy', policyOf(target.current));
  res.setHeader('Cache-Control', 'no-cache');
  try {
    const path = req.url.split('?')[0];
    if (path.startsWith('/_forms/')) return await receive(req, res, path);
    if (!['GET', 'HEAD'].includes(req.method)) fail(405, 'Read only');
    if (path.startsWith('/_test/')) return serveTest(req, res, path, req.url.endsWith('?inside'));
    const release = target.current;
    const extras = release ? (release.extras ?? {}) : sampleExtras;
    if (path.endsWith('/rss.xml') && Object.hasOwn(extras, path.slice(1))) {
      res.setHeader('Content-Type', 'application/rss+xml; charset=utf-8');
      return res.end(extras[path.slice(1)]);
    }
    if (path === '/robots.txt' || (path === '/sitemap.xml' && extras['sitemap.xml'])) {
      const xml = path === '/sitemap.xml';
      res.setHeader('Content-Type', xml ? 'application/xml; charset=utf-8' : 'text/plain; charset=utf-8');
      return res.end(extras[path.slice(1)] ?? robots);
    }
    if (path === '/sw.js' || (path === '/manifest.webmanifest' && Object.hasOwn(extras, 'manifest.webmanifest'))) {
      res.setHeader('Content-Type', types[path.split('.').pop()]);
      return res.end(extras[path.slice(1)] ?? farewell);
    }
    const name = path.slice(1);
    const stored = release ? (release.assets ?? release.fonts) : sampleAssets;
    const file = [stored, release?.document && recent.get(release.document), ...[...tests.values()].map((t) => t.assets)].find(
      (set) => set && Object.hasOwn(set, name)
    )?.[name];
    if (file) {
      const bytes = Buffer.from(file, 'base64');
      const type = name.split('.').pop();
      res.setHeader('Content-Type', types[type]);
      // A sealed page has no address, so its browser asks for scripts and fonts as if from another website.
      if (['js', 'woff2', 'woff', 'ttf', 'otf'].includes(type) && tests.size) res.setHeader('Access-Control-Allow-Origin', '*');
      if (name.startsWith('box-')) res.setHeader('Content-Security-Policy', boxPolicy);
      // Drawings, scripts and styles are text, so they compress well. The other files are compressed already.
      if (['svg', 'js', 'css', 'html'].includes(type)) return await serve(req, res, release ?? sample, path, bytes.toString(), true);
      res.setHeader('Content-Length', bytes.length);
      // The name is a digest of the file, so it never changes.
      res.setHeader('Cache-Control', 'public, max-age=31536000, immutable');
      return res.end(req.method === 'HEAD' ? undefined : bytes);
    }
    const saved = path === '/' + (release?.asset ?? asset);
    // Test pages use the newest runtime.
    const js = saved || (tests.size > 0 && path === '/' + asset);
    let body = js
      ? ((saved && release?.runtime) || runtime)
      : Object.hasOwn(release?.files ?? sample, path)
        ? (release?.files ?? sample)[path]
        : null;
    if (!body) {
      if (!extras['404.html'] || /\.\w+$/.test(path)) fail(404, 'Page not found');
      res.statusCode = 404;
      body = extras['404.html'];
    }
    if (!js && release?.refreshPaths?.includes(path) && release.asset === asset) {
      const updated = await refresh(release, path);
      res.setHeader('X-Contentera-Content', updated ? 'refreshed' : 'snapshot');
      if (updated) body = updated;
    }
    res.setHeader('Content-Type', js ? 'text/javascript; charset=utf-8' : 'text/html; charset=utf-8');
    res.setHeader('X-Contentera-Release', release?.id ?? 'sample');
    // Every unknown address shares one cached copy of the page.
    await serve(req, res, release ?? sample, res.statusCode === 404 ? '404.html' : path, body, js);
  } catch (e) {
    res.writeHead(e.status || 500);
    res.end(e.status ? e.message : 'Unavailable');
  }
}).listen(Number(process.env.LIVE_PORT ?? 8082));

// Recheck the CMS revision on activation but ship exactly the bytes reviewed,
// including time-sensitive widgets. Keep only a bounded set of short-lived approvals.
const reviews = new Map();
let jobs = 0;
/** One page of each design, by the address it has in the document, and the files that Studio needs to show them. */
function samples({ files, assets, first }) {
  const some = Object.fromEntries(Object.entries(first).map(([path, real]) => [path, files[real]]));
  return { files: some, assets: previewAssets(Object.values(some), assets) };
}
const nameOf = (user) => [user.first_name, user.last_name].filter(Boolean).join(' ') || user.email || '';
/** The websites that use a theme, in the draft or in the version that visitors see. Without a version, any of them. */
async function usesOf({ id, version }, auth) {
  const uses = (document) => document?.package?.id === id && (!version || document.package.version === version);
  const found = [];
  for (let offset = 0; ; offset += 50) {
    const rows = await get('/items/studio_sites?limit=50&offset=' + offset + '&sort=id&fields=id,name,document', auth);
    for (const site of rows) {
      const places = ['here', ...(await hosting.list(site.id)).map((t) => t.name)];
      const online = await Promise.all(places.map((place) => liveIn(site.id, place)));
      const live = online.some((r) => uses(r?.document));
      if (live || uses(site.document)) found.push({ id: site.id, name: String(site.name ?? ''), live, ...(uses(site.document) ? { version: site.document.package.version } : {}) });
    }
    if (rows.length < 50) return found;
  }
}
/** Everything that Studio needs to draw with a theme. The code of the theme itself stays here. */
const drawingPack = (pack) => ({ ...drawingOf(pack), css: pack.made.css, files: pack.files, fonts: pack.fonts });
/** The HTML of sections before anything runs. Studio starts no scripts of a theme. */
async function drawAll(pack, jobs) {
  if (!Array.isArray(jobs) || jobs.length > 200) fail(400, 'Ask for up to 200 sections.');
  const clean = jobs.map(({ name, props }) => ({ name: String(name), props: { ...props } }));
  const html = await themes.draw(pack, clean).then((all) => all.map((h) => h.html), async (e) => {
    if (!e.theme) throw e;
    // The editor marks the section that fails and shows the others.
    const one = (job) => themes.draw(pack, [job]).then(([h]) => h.html, (e) => (e.theme ? { error: e.message } : Promise.reject(e)));
    const all = [];
    for (const job of clean) all.push(await one(job));
    return all;
  });
  return { html };
}
/** Themes that people and agents work on. Everybody in Studio can write one, and only an administrator installs it. */
async function manageDrafts(action, options, user) {
  const { id, revision } = options;
  const who = { id: user.id, name: nameOf(user) };
  const described = ({ files, ...draft }) => ({ draft, files: shown(files) });
  if (action === '/theme-drafts') return { drafts: drafts.list() };
  if (action === '/theme-draft-start') return described(await drafts.start(options, who));
  if (action === '/theme-draft') return described(await drafts.open(id));
  if (action === '/theme-draft-write') {
    const draft = { ...(await drafts.write(id, revision, options.files, who)) };
    delete draft.files;
    return { draft };
  }
  if (action === '/theme-draft-check') {
    const pack = await drafts.check(id, options.files);
    return { digest: pack.digest, theme: themes.card(pack), pack: drawingPack(pack) };
  }
  if (action === '/theme-draft-draw') return drawAll(await drafts.pack(options.digest), options.jobs);
  if (action === '/theme-draft-zip') return drafts.zip(id);
  if (action === '/theme-draft-install') return { theme: await drafts.install(id, revision, who.name) };
  if (action === '/theme-draft-remove') {
    await drafts.remove(id);
    return {};
  }
  fail(404, 'Unknown action.');
}
/** Themes belong to the whole installation, so these actions need no website. */
async function manageThemes(action, options = {}, user, auth) {
  if (action === '/themes') return { themes: themes.list(), samples: sampleThemes.filter((s) => !themes.has(s)) };
  if (action === '/theme-check') {
    const chosen = sampleThemes.find((s) => s.id === options.sample);
    const zip = chosen ? await sampleZip(chosen) : Buffer.from(String(options.zip ?? ''), 'base64');
    const found = await themes.check(zip);
    // Websites stay on their version, so the person who installs another one sees which these are.
    return { ...found, used: found.versions.length ? await usesOf({ id: found.theme.id }, auth) : [] };
  }
  if (action === '/theme-install') return { theme: await themes.install(options.token, nameOf(user)) };
  if (action === '/theme-remove') {
    const used = await usesOf(options, auth);
    if (!used.length) await themes.remove(options);
    return { used };
  }
  if (action === '/theme-open') return drawingPack(await themes.ready(options));
  if (action === '/theme-draw') return drawAll(await themes.ready(options), options.jobs);
  fail(404, 'Unknown action.');
}
async function manage(req) {
  const auth = req.headers.authorization;
  if (!auth?.startsWith('Bearer ')) fail(401, 'Sign in required.');
  if (req.method !== 'POST' || req.headers['content-type'] !== 'application/json')
    fail(400, 'Expected JSON.');
  const user = await get('/users/me', auth);
  if (!user?.id || (!user.app_access && !user.admin)) fail(403, 'Studio access required.');
  // Agents have tools of their own (agents.mjs), which stop before a person has to decide.
  if (user.agent && req.url.startsWith('/theme')) fail(403, 'Agents write themes through their own tools.');
  const theme = ['/theme-check', '/theme-draft-start', '/theme-draft-write', '/theme-draft-check'].includes(req.url);
  if (['/theme-check', '/theme-install', '/theme-remove', '/theme-draft-install'].includes(req.url) && !user.admin)
    fail(403, 'Only administrators can install and remove themes.');
  // A theme comes as base64, which takes a third more.
  const limit = theme ? largestTheme * 1.34 + 1000 : 900000;
  let bytes = 0;
  const chunks = [];
  for await (const chunk of req) {
    bytes += chunk.length;
    if (bytes > limit) fail(413, theme ? 'The theme is larger than 10 MB.' : 'Snapshot too large.');
    chunks.push(chunk);
  }
  const { id, document, digest, active, release, path, options } = JSON.parse(
    Buffer.concat(chunks).toString()
  );
  // A font can be chosen before the website is saved. Nothing is stored here.
  if (req.url === '/font') return libraryFont(options);
  if (req.url.startsWith('/theme-draft')) return manageDrafts(req.url, options ?? {}, user);
  if (req.url === '/themes' || req.url.startsWith('/theme-')) return manageThemes(req.url, options, user, auth);
  if (!/^[a-zA-Z0-9_-]{1,90}$/.test(id) || typeof id !== 'string') fail(400, 'Save the site first.');
  const endpoint = '/items/studio_sites/' + id;
  const item = await get(endpoint, auth);
  if (!item?.document) fail(403, 'Website access required.');
  // Private render responses have no URL, cache entry or persistent snapshot.
  if (req.url === '/preview') {
    if (typeof path !== 'string') fail(400, 'Choose a page.');
    const result = await build(document, path, id);
    return {
      html: Object.values(result.files)[0],
      assets: previewAssets(Object.values(result.files), result.assets),
      warnings: result.warnings
    };
  }
  // The whole website as visitors would get it. Nothing is stored.
  if (req.url === '/check') {
    return samples(await build(document, undefined, id, undefined, true));
  }
  // The website with its unpublished code, for a frame in Studio. Nothing is stored on disk.
  if (req.url === '/test') {
    const key = randomUUID();
    // Somebody who tries the scripts of a theme gets nothing else that runs, and no way out of the frame.
    const sealed = options?.sealed === true;
    const shown = sealed ? { ...withoutOutside(document), package: document.package } : document;
    const { files, extras, assets, first } = await build(shown, undefined, id, key, true);
    for (const [path, real] of Object.entries(first)) files[path] ??= files[real];
    keep({
      files,
      missing: extras['404.html'],
      sealed,
      assets,
      policy: sealed ? sealedPolicy([...origins], ownScripts(shown, files)) : policyFor(used(document), [...origins], ownScripts(document, files), boxes(document))
    }, key);
    return { key };
  }
  if (!user.admin) fail(403, 'Only an administrator can put a website live.');
  await get(endpoint + '/publish', auth);
  const by = nameOf(user);
  const history = async () => {
    const releases = target.releases(id);
    const live = (release) => {
      if (!release) return release;
      const paths = Object.keys(release.files).filter((path) => !path.endsWith('.xml'));
      return {
        id: release.id,
        number: releases.find((r) => r.id === release.id)?.number,
        at: releases.find((r) => r.id === release.id)?.at,
        pages: paths.length,
        refresh: !!release.refreshPaths?.length,
        // Tells which entries have a page already.
        paths: release.document?.pages.some((p) => p.entries) ? paths : undefined,
        document: release.document ?? null
      };
    };
    const targets = await hosting.list(id);
    for (const t of targets) {
      // The newest upload that finished, whether or not its address answered yet.
      const sent = t.events.find((e) => arrived.includes(e.state));
      t.live = sent ? live(await target.read(sent.release)) : null;
    }
    const current = target.current;
    const other = current && current.site !== id;
    return {
      targets,
      servers: servers.hosts(),
      signIn,
      active: current?.id ?? 'sample',
      live: current && !other ? live(current) : null,
      // Another website uses the live place now. It may be deleted since.
      other: other
        ? await get('/items/studio_sites/' + current.site, auth).then(
            (site) => String(site.name ?? ''),
            () => ''
          )
        : null,
      history: releases,
      updates: updates.describe(id)
    };
  };
  if (req.url === '/history') return history();
  if (req.url === '/form-address') {
    await receive.reachable(options?.address);
    return {};
  }
  if (req.url === '/server-add') {
    const added = await servers.add(id, options, [...hosting.fixed, ...clouds.addresses().map((domain) => ({ domain }))]);
    return { ...(await history()), added };
  }
  if (req.url === '/server-package') return servers.package(id, options?.name);
  if (req.url === '/server-check') {
    await servers.check(id, options?.name);
    return { ...(await history()), astray: await servers.astray(servers.find(id, options?.name).target) };
  }
  if (req.url === '/server-remove') {
    await servers.remove(id, options?.name);
    await updates.forget(id, options?.name);
    return history();
  }
  if (req.url === '/cloud-accounts') return { accounts: await clouds.accounts(options) };
  if (req.url === '/cloud-add') {
    const added = await clouds.add(id, options, hosting.fixed);
    return { ...(await history()), added };
  }
  if (req.url === '/cloud-key') {
    await clouds.replaceKey(id, options?.name, options?.key);
    return history();
  }
  if (req.url === '/cloud-check') {
    await clouds.check(id, options?.name);
    return history();
  }
  if (req.url === '/cloud-address') {
    const used = [...hosting.fixed, ...servers.targets].flatMap((t) => [t.domain, ...(t.aliases ?? [])]);
    await clouds.setAddress(id, options?.name, options?.domain, used);
    return history();
  }
  if (req.url === '/cloud-remove') {
    await clouds.remove(id, options?.name);
    await updates.forget(id, options?.name);
    return history();
  }
  if (req.url === '/site-remove') {
    await hosting.forget(id, options);
    await updates.forget(id);
    await target.forget(id);
    for (const key of reviews.keys()) if (key.endsWith(':' + id)) reviews.delete(key);
    return {};
  }
  if (req.url === '/updates' || req.url === '/update') {
    const place = options?.place;
    if (place !== 'here' && !hosting.targets.some((t) => t.site === id && t.name === place))
      fail(422, 'This place is no longer connected. Refresh the page.');
    if (req.url === '/updates') await updates.set(id, place, options);
    const sent = req.url === '/update' && (await updates.update(id, place, options));
    return { ...(await history()), sent };
  }
  if (item.status !== 'published') fail(409, 'Publish the site in Studio before deploying.');
  if (req.url === '/external' || (req.url === '/export' && release)) {
    if (!target.history.some((r) => r.site === id && r.id === release)) fail(404, 'Unknown release.');
    const saved = await target.read(release);
    if (req.url === '/export') return bundle(saved, options);
    const mine = () => hosting.targets.find((t) => t.site === id && t.name === options?.name);
    const last = (await hosting.list(id)).find((t) => t.name === options?.name)?.events[0]?.release;
    await hosting.deliver(id, saved, options, user.id);
    // Sending an older version is a step back. Sending the same one again is not.
    if (release === target.history.find((r) => r.site === id).id) await updates.started(id, options.name, follows(saved.document, mine()?.provider));
    else if (release !== last) await updates.off(id, options.name);
    return history();
  }
  if (req.url === '/rollback') {
    await target.rollback(id, release, active, by);
    await updates.off(id, 'here');
    return history();
  }
  // The version that is live, without its outside code. Changes in the draft stay there.
  if (req.url === '/quiet') {
    if (!target.history.some((r) => r.site === id && r.id === release)) fail(404, 'Unknown release.');
    const { document: before, refreshPaths = [] } = await target.read(release);
    if (!before) fail(409, 'This version is too old to change. Publish without outside code instead.');
    const plain = withoutOutside(parseSite(before));
    const { files, extras, assets, away, digest, stamps } = await build(plain, undefined, id);
    await target.activate(
      { site: id, files, away, extras, assets, asset, runtime, digest, document: plain, stamps, refreshPaths },
      active,
      { staged: !!options?.staged, by }
    );
    if (!options?.staged) await updates.started(id, 'here', follows(plain));
    return history();
  }
  const key = user.id + ':' + id;
  const stamp = hash(JSON.stringify([item.updated_at, item.document]));
  if (req.url === '/review') {
    const plain = options?.outside === false;
    const reviewed = plain ? withoutOutside(parseSite(item.document)) : item.document;
    const result = await build(reviewed, undefined, id);
    const active = (await history()).active;
    reviews.delete(key);
    if (reviews.size >= 4) reviews.delete(reviews.keys().next().value);
    reviews.set(key, { result, reviewed, active, stamp, expires: Date.now() + 600000 });
    const { warnings, digest } = result;
    const all = [...Object.values(result.files), ...Object.values(result.extras)];
    const bytes =
      all.reduce((n, text) => n + Buffer.byteLength(text), 0) +
      Object.values(result.assets).reduce((n, data) => n + Buffer.byteLength(data, 'base64'), 0);
    // Studio shows one page of each design, not all of them.
    return {
      ...samples(result),
      extras: result.extras,
      warnings,
      digest,
      active,
      total: { pages: Object.keys(result.files).length, files: all.length + Object.keys(result.assets).length, bytes }
    };
  }
  const review = reviews.get(key);
  if (
    !['/deploy', '/deploy-live', '/stage', '/export'].includes(req.url) ||
    !review ||
    review.expires < Date.now() ||
    review.stamp !== stamp ||
    review.active !== active ||
    review.result.digest !== digest
  )
    fail(409, 'Review expired or content changed. Review the build again.');
  const { result: { files, extras, assets, away, stamps }, reviewed } = review;
  // Other people's code goes live only if the administrator was shown exactly this code.
  if (JSON.stringify(signature(parseSite(reviewed))) !== JSON.stringify(options?.outside ?? []))
    fail(409, 'Look at the outside code of this website before you publish it.');
  if (req.url === '/export') return bundle({ files, away, extras, assets, asset, runtime, digest }, options);
  const refreshPaths = req.url === '/deploy-live'
    ? plan(reviewed)
        .pages.filter((p) => p.stories || p.bindings.length)
        // Entries change with a new version, so that a page and its lists always agree.
        .filter(({ props: { page } }) => !page.entries && !page.blocks.some((b) => b.kind === 'Entry list'))
        .map((p) => p.props.page.path)
    : [];
  await target.activate(
    {
      site: id,
      files,
      away,
      extras,
      assets,
      asset,
      runtime,
      digest,
      // Kept so the Studio can say what changed since this version.
      document: reviewed,
      stamps,
      refreshPaths
    },
    active,
    { staged: req.url === '/stage', by }
  );
  if (req.url !== '/stage') await updates.started(id, 'here', follows(reviewed));
  reviews.delete(key);
  return history();
}
const agents = agentServer({ drafts, themes, samples: sampleThemes, get, preview: previewTheme, readability: hardToRead, origins });
export const control = createServer(async (req, res) => {
  // Agents are not browsers, so they send no origin. Two of the three places are for them, one stays for people.
  if (req.url === '/mcp') {
    if (jobs >= 2) return res.writeHead(429, { 'Retry-After': '2' }).end();
    jobs++;
    return agents(req, res).finally(() => jobs--);
  }
  res.setHeader('Cache-Control', 'private, no-store');
  res.setHeader('X-Robots-Tag', 'noindex, nofollow');
  res.setHeader('Content-Type', 'application/json');
  res.setHeader('Vary', 'Origin');
  if (!origins.has(req.headers.origin)) {
    res.writeHead(403);
    return res.end('{}');
  }
  res.setHeader('Access-Control-Allow-Origin', req.headers.origin);
  res.setHeader('Access-Control-Allow-Headers', 'Authorization, Content-Type');
  res.setHeader('Access-Control-Allow-Methods', 'POST');
  if (req.method === 'OPTIONS') {
    res.writeHead(204);
    return res.end();
  }
  if (jobs >= 3) {
    res.writeHead(429);
    return res.end('{}');
  }
  jobs++;
  try {
    const result = await manage(req);
    if (Buffer.isBuffer(result)) {
      res.setHeader('Content-Type', 'application/zip');
      res.end(result);
    } else res.end(JSON.stringify(result));
  } catch (e) {
    res.writeHead(e.status || 422);
    res.end(
      JSON.stringify({
        error: e.status ? e.message : 'Build failed. Check widget compatibility, site data and public assets.',
        details: e.status ? e.details : undefined
      })
    );
  } finally {
    jobs--;
  }
}).listen(Number(process.env.CONTROL_PORT ?? 8083));
