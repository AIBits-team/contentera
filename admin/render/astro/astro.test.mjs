/**
 * The Astro engine writes the same pages as the Svelte engine, and widgets that run in the browser work
 * under the rules of the live website. Uses the real website service with a stand-in CMS, and a browser:
 * set CHROME_PATH or install google-chrome.
 */
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import { chromium } from 'playwright-core';
import { compile, groups, pageTemplates, parseSite, plan, prepare, starter, templatePage, upgrade } from '../../build-render/compiler.js';
import { policyFor } from '../policy.mjs';
import { around } from '../astro.mjs';
import { whole } from '../testing.mjs';

process.env.ENGINE_PORT = process.env.LIVE_PORT = process.env.CONTROL_PORT = '0';
const { engine, pages } = await import('./server.mjs');
const theme = {
  accent: '#25483e', paper: '#fcf8ef', ink: '#19372e', font: 'Georgia',
  scale: 100, space: 24, radius: 14, width: 1280, shadow: 0
};
const sizes = [
  [320, 700], [360, 780], [390, 844], [600, 960], [768, 1024], [1024, 768], [1280, 800], [1440, 900],
  [1600, 1000], [1920, 1080], [2560, 1440], [3440, 1440], [3840, 2160], [667, 375], [844, 390], [932, 430]
];
const running = ['Tabs', 'Modal', 'Carousel', 'Collection list', 'Article detail', 'Search'];
const rows = Array.from({ length: 9 }, (_, i) => ({ title: 'Walk ' + (i + 1), body: 'Along the <river>', category: '' }));
const facts = () => ({
  images: {},
  stories: [],
  tables: { [JSON.stringify(['walks', 'title', 'summary', '', ''])]: rows },
  forms: { site: 'walks' },
  shared: {}
});
const markup = {
  'Animated drawing': '<svg viewBox="0 0 10 10"><path d="M0 0h10v10z"/></svg>',
  'HTML and CSS': '<p>Hello</p>'
};
const widget = (kind, i) => ({
  kind,
  heading: kind + ' of the week',
  text: markup[kind] ?? 'Start at the river gate. </section><script>alert(1)</script>',
  color: '#ffffff',
  image: '',
  settings: {
    source: 'walks', titleField: 'title', bodyField: 'summary', limit: 4,
    entries: [1, 2, 3].map((n) => ({ label: 'Part ' + n, detail: 'Detail ' + n, url: '', image: '' }))
  },
  nodeId: 'w' + i
});
function website(kinds, look) {
  const page = (id, path, blocks) => ({
    id, path, name: id, x: 0, y: 0, blocks,
    links: [{ label: 'Other', to: id === 'home' ? 'other' : 'home' }],
    grids: blocks.map(() => ({ spans: [12], counts: [1], gap: 16 }))
  });
  return {
    version: 20, engine: 'astro', theme: look ? { ...theme, look } : theme,
    pages: [page('home', '/', kinds.map(widget)), page('other', '/other', [widget('Text', 99)])]
  };
}
const options = (document, test, planned = plan(document)) => {
  const { pages, missing, ...tree } = planned;
  // The website service sends its pages as JSON.
  const sent = JSON.parse(JSON.stringify({ ...around({ ...tree, test }), pages: [...pages, missing] }));
  return { tree: sent, data: facts(), faces: {}, small: 'site.js', consent: 'consent.js' };
};
// Comments are marks for Svelte in the browser. Static pages do not need them.
const bare = (html) => html.replace(/<!--.*?-->/gs, '').replace(/^<!doctype html>\s*/i, '').replace(/\s+(<\/html>)?\s*$/, '');

let browser;
before(async () => {
  const executablePath = process.env.CHROME_PATH;
  browser = await chromium.launch(executablePath ? { executablePath } : { channel: 'chrome' });
  if (!engine.listening) await once(engine, 'listening');
  process.env.ASTRO_URL = 'http://127.0.0.1:' + engine.address().port;
});
after(async () => {
  await browser?.close();
  engine.close();
  engine.closeAllConnections();
});

test('the engine is part of the document, and only a known one is accepted', () => {
  const site = parseSite({ ...starter(), engine: 'astro' });
  assert.deepEqual([site.engine, site.version], ['astro', 20]);
  assert.equal(parseSite(starter()).engine, undefined);
  assert.throws(() => parseSite({ ...starter(), engine: 'other' }), /engine/);
  assert.equal(upgrade(site, 'Walks').engine, 'astro');
});

test('every template and every other widget gives the same page in both engines', async () => {
  const same = async (document) => {
    const { files, sheets, scripts } = await pages(options(document));
    const tree = plan(document);
    const { files: svelte, sheets: styles } = compile({ ...tree, pages: [...tree.pages, tree.missing] }, facts(), 'r.mjs');
    for (const { props: { page } } of [...tree.pages, tree.missing])
      assert.equal(bare(files[page.id]), bare(svelte[page.path]), page.name);
    assert.deepEqual(sheets, styles);
    assert.deepEqual(scripts, {});
  };
  const made = pageTemplates.map((t, i) => templatePage(t, t.name, i ? '/' + i : '/', i, 'Kyoto guide'));
  for (const [i, page] of made.entries()) page.links = [{ label: 'Next', to: made[(i + 1) % made.length].id }];
  await same({ version: 20, engine: 'astro', theme: { ...theme, look: 2 }, pages: made });
  await same({ ...starter(), engine: 'astro' });
  const still = Object.values(groups).flat().filter((k) => !['Tabs', 'Modal', 'Carousel', 'Countdown'].includes(k))
    .filter((k) => !groups.Content.includes(k) || k === 'Articles' || k === 'Author');
  assert.ok(still.length > 35);
  // A page holds up to 40 rows.
  for (const look of [2, undefined])
    for (const some of [still.slice(0, 30), still.slice(30)]) await same(website(some, look));
});

test('custom code stands in the same places, and a test page counts its lines', async () => {
  const code = ['head', 'start', 'end'].map((place, i) => ({
    id: 'c' + i, name: place, place, needs: i ? 'marketing' : 'necessary', code: '<script>\nsay(' + i + ');\n</script>'
  }));
  const document = { ...upgrade(starter(), 'Walks'), engine: 'astro', code, connections: { ga: 'G-ABC1234567' } };
  const [{ id }] = document.pages;
  const own = await pages(options(document));
  const tree = plan(document);
  assert.equal(bare(own.files[id]), bare(compile(tree, facts(), 'r.mjs').files['/']));
  const { files } = await pages(options(document, { key: 'k', script: 't.js' }));
  assert.match(files[id], /<html[^>]* data-test="k"/);
  const [, line] = files[id].match(/ data-code="c0:\d+:(\d+)"/);
  assert.match(files[id].split('\n')[line - 1], /data-code="c0:/);
});

test('code, styles, events and Code widgets of elements are the same in both engines', async () => {
  const document = { ...website(['Button', 'Text', 'Image', 'Code', 'Code'], 2), version: 22 };
  const [button, text, image, waits, off] = document.pages[0].blocks;
  Object.assign(button, { action: 0, code: { js: 'say(1)', on: 'click', needs: 'marketing', css: 'color: red' }, events: [{ on: 'click', name: 'book' }] });
  text.code = { js: 'say(2)', on: 'view', needs: 'necessary' };
  image.code = { tailwind: 'rotate-3' };
  waits.code = { html: '<p>Hello</p>', needs: 'statistics' };
  off.code = { html: '<p>Hello</p>', needs: 'necessary', off: true };
  const tree = plan(document);
  await prepare(tree);
  const { files: svelte, sheets: styles } = compile(tree, facts(), 'r.mjs', {}, 'site.js', 'consent.js');
  const { files, sheets } = await pages(options(document, undefined, tree));
  assert.equal(bare(files.home), bare(svelte['/']));
  for (const name of Object.keys(styles).filter((n) => svelte['/'].includes(n))) assert.equal(sheets[name], styles[name]);
  assert.equal(files.home.match(/<iframe/g).length, 1);
  assert.match(files.home, /<template data-wait="marketing"><script>\(window\.elementCode/);
  assert.match(files.home, /data-events=/);
  assert.match(files.home, /src="\/box-[a-f0-9]{16}\.html"/);
  assert.match(Object.values(sheets).join(''), /rotate/);
});

test('pages with widgets that run in the browser look the same on every screen', async () => {
  for (const look of [2, undefined]) {
    const document = website(running, look);
    const { files, sheets, scripts } = await pages(options(document));
    assert.ok(Object.keys(scripts).length >= 2);
    assert.doesNotMatch(files.home.replace(/ props="[^"]*"/g, ''), /<script>alert/);
    const { '/': svelte } = whole(compile(plan(document), facts(), 'r.mjs'));
    const seen = [];
    for (const html of [svelte, whole({ files, sheets }).home]) {
      const page = await browser.newPage({ reducedMotion: 'reduce' });
      await page.setContent(html);
      const shots = [];
      for (const [width, height] of sizes) {
        await page.setViewportSize({ width, height });
        shots.push(
          await page.evaluate(() =>
            [...document.querySelectorAll('#site *')]
              .filter((e) => !e.closest('script,style') && e.localName !== 'astro-island')
              .map((e) => {
                const r = e.getBoundingClientRect();
                return [e.localName, r.x, r.y, r.width, r.height, getComputedStyle(e).color].join(' ');
              })
          )
        );
      }
      seen.push(shots);
      await page.close();
    }
    for (const [i, size] of sizes.entries()) assert.deepEqual(seen[1][i], seen[0][i], size.join('x'));
  }
});

test('a website on Astro is reviewed, published and works for visitors', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-astro-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const item = { name: 'Walks', status: 'published', document: website([...running, 'Countdown'], 2), updated_at: '1' };
  item.document.pages[0].blocks.at(-1).settings.deadline = new Date(Date.now() + 9e7).toISOString();
  let title = 'Walk';
  const cms = createServer((req, res) => {
    if (req.url.startsWith('/items/walks?'))
      return res.end(JSON.stringify({ data: rows.map((r, i) => ({ title: title + ' ' + (i + 1), summary: r.body })) }));
    if (req.url.endsWith('/publish')) return res.writeHead(204).end();
    res.end(JSON.stringify({ data: req.url === '/users/me' ? { id: 'owner', admin: true } : item }));
  }).listen(0, '127.0.0.1');
  await once(cms, 'listening');
  process.env.CMS_URL = 'http://127.0.0.1:' + cms.address().port;
  process.env.RELEASE_DIR = dir;
  const { live, control } = await import('../server.mjs');
  t.after(() => {
    for (const s of [cms, live, control]) {
      s.close();
      s.closeAllConnections();
    }
  });
  const send = async (action, body = {}) => {
    const r = await fetch('http://127.0.0.1:' + control.address().port + '/' + action, {
      method: 'POST',
      headers: { Origin: 'http://localhost:8081', Authorization: 'Bearer a', 'Content-Type': 'application/json' },
      body: JSON.stringify({ id: 'walks', ...body })
    });
    const data = await r.json();
    assert.equal(r.status, 200, JSON.stringify(data).slice(0, 200));
    return data;
  };
  const review = await send('review');
  await send('deploy-live', { active: review.active, digest: review.digest });
  const url = 'http://127.0.0.1:' + live.address().port;
  const page = await browser.newPage();
  page.setDefaultTimeout(8000);
  const wrong = [];
  const loaded = [];
  page.on('console', (m) => m.type() === 'error' && wrong.push(m.text()));
  page.on('pageerror', (e) => wrong.push(e.message));
  page.on('response', (r) => loaded.push(new URL(r.url()).pathname));
  await page.goto(url);
  const part = (kind) => page.locator('section', { has: page.locator('h2', { hasText: kind + ' of the week' }) }).first();
  const wake = async (kind) => {
    await part(kind).scrollIntoViewIfNeeded();
    await part(kind).locator('astro-island:not([ssr])').waitFor({ state: 'attached' });
  };
  await wake('Tabs');
  await part('Tabs').getByRole('button', { name: 'Part 2' }).click();
  await part('Tabs').getByText('Detail 2').waitFor();
  await wake('Collection list');
  await part('Collection list').getByRole('button', { name: 'Next' }).click();
  await part('Collection list').getByText('Walk 5').waitFor();
  await wake('Search');
  await part('Search').getByRole('searchbox').fill('walk 7');
  await part('Search').getByRole('button', { name: 'Search' }).click();
  await part('Search').getByText('Walk 7').waitFor();
  assert.equal(await part('Search').getByText('Walk 1').count(), 0);
  const dialog = page.getByRole('button', { name: 'Modal of the week' });
  await dialog.scrollIntoViewIfNeeded();
  await page.waitForFunction(() => !document.querySelector('astro-island[ssr] dialog'));
  await dialog.click();
  await page.getByRole('dialog').getByRole('button', { name: 'Close' }).click();
  await wake('Countdown');
  const clock = part('Countdown').locator('strong');
  const first = await clock.textContent();
  await page.waitForFunction(([e, was]) => e.textContent !== was, [await clock.elementHandle(), first]);
  assert.deepEqual(wrong, []);
  // Svelte's whole page runtime stays away. Every script keeps its name and can be cached for good.
  const scripts = loaded.filter((p) => /\.m?js$/.test(p));
  assert.ok(scripts.length && scripts.every((p) => /^\/site-[a-f0-9]{16}\.js$/.test(p)), scripts.join());
  const other = await (await fetch(url + '/other')).text();
  assert.doesNotMatch(other, /<script/);
  const missing = await fetch(url + '/nothing-here');
  assert.equal(missing.status, 404);
  assert.match(await missing.text(), /Page not found/);

  // Without the engine, a build stops with a reason and the live website stays.
  engine.close();
  engine.closeAllConnections();
  const stopped = await fetch('http://127.0.0.1:' + control.address().port + '/review', {
    method: 'POST',
    headers: { Origin: 'http://localhost:8081', Authorization: 'Bearer a', 'Content-Type': 'application/json' },
    body: JSON.stringify({ id: 'walks' })
  });
  assert.equal(stopped.status, 503);
  assert.match((await stopped.json()).error, /Astro engine does not answer/);
  assert.equal((await fetch(url)).status, 200);
});

test('scripts of the engine are allowed by digest, except where Tag Manager needs more', () => {
  assert.match(policyFor([], [], ["'sha256-x'"]), /script-src 'self' 'sha256-x';/);
  assert.doesNotMatch(policyFor(['gtm'], [], ["'sha256-x'"]), /sha256/);
});
