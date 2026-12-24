/**
 * Installable websites in a real browser, through the real website service and both engines, with a stand-in
 * CMS. Being offline means that the service is stopped. Needs Chrome: set CHROME_PATH or install google-chrome.
 */
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import { chromium, devices } from 'playwright-core';
import sharp from 'sharp';
import { parseSite, starter, upgrade } from '../build-render/compiler.js';
import { bundle, publicFiles } from './hosting.mjs';
import { appIcons, farewell } from './installable.mjs';

const noisy = async (width, height) =>
  'data:image/png;base64,' +
  (await sharp({ create: { width, height, channels: 3, background: '#775533', noise: { type: 'gaussian', mean: 120, sigma: 30 } } }).png().toBuffer()).toString('base64');
const media = { cover: { picture: await noisy(1600, 900), alt: 'Gate' }, icon: { picture: await noisy(600, 600), alt: 'Icon' } };
function website(engine, app = {}) {
  const site = upgrade(starter(), 'Kyoto, slowly');
  const [home, guides, story, letters] = site.pages;
  guides.blocks.find((b) => b.kind === 'Hero').image = 'cover';
  Object.assign(story.blocks[1], { kind: 'Tabs', settings: { entries: [{ label: 'One', detail: 'First', url: '', image: '' }, { label: 'Two', detail: 'Second', url: '', image: '' }] } });
  Object.assign(letters.blocks[1], {
    nodeId: 'write', kind: 'Contact', heading: 'Write',
    settings: { source: 'answers', questions: [{ id: 'q', label: 'Your question', kind: 'short', field: 'question' }] }
  });
  return parseSite({
    ...site,
    ...(engine ? { engine } : {}),
    ...(app ? { app: { pages: [home.id, guides.id], ...app } } : {}),
    seo: { name: 'Kyoto, slowly', url: 'https://example.org' }
  });
}
let browser, dir, cms, engine, live, control, url;
const item = { name: 'Kyoto', status: 'published', document: website(), updated_at: '1' };
before(async () => {
  const executablePath = process.env.CHROME_PATH;
  browser = await chromium.launch(executablePath ? { executablePath } : { channel: 'chrome' });
  dir = await mkdtemp(join(tmpdir(), 'contentera-app-'));
  cms = createServer((req, res) => {
    const { pathname } = new URL(req.url, 'http://cms');
    if (pathname === '/items/articles') return res.end('{"data":[]}');
    if (pathname.endsWith('/publish')) return res.writeHead(204).end();
    const picture = media[/^\/items\/studio_media\/(\w+)$/.exec(pathname)?.[1]];
    res.end(JSON.stringify({ data: picture ?? (pathname === '/users/me' ? { id: 'owner', admin: true } : item) }));
  }).listen(0, '127.0.0.1');
  await once(cms, 'listening');
  process.env.ENGINE_PORT = process.env.LIVE_PORT = process.env.CONTROL_PORT = '0';
  ({ engine } = await import('./astro/server.mjs'));
  if (!engine.listening) await once(engine, 'listening');
  process.env.ASTRO_URL = 'http://127.0.0.1:' + engine.address().port;
  process.env.CMS_URL = 'http://127.0.0.1:' + cms.address().port;
  process.env.RELEASE_DIR = dir;
  ({ live, control } = await import('./server.mjs'));
  if (!live.listening) await once(live, 'listening');
  url = 'http://127.0.0.1:' + live.address().port;
});
const stop = async (s) => {
  const closed = new Promise((ok) => s.close(ok));
  s.closeAllConnections();
  await closed;
};
after(async () => {
  await browser?.close();
  for (const s of [cms, engine, live, control]) if (s?.listening) await stop(s);
  await rm(dir, { recursive: true, force: true });
});
const back = async () => {
  live.listen(Number(new URL(url).port));
  await once(live, 'listening');
};
async function send(action, body = {}) {
  const r = await fetch('http://127.0.0.1:' + control.address().port + '/' + action, {
    method: 'POST',
    headers: { Origin: 'http://localhost:8081', Authorization: 'Bearer a', 'Content-Type': 'application/json' },
    body: JSON.stringify({ id: 'kyoto', ...body })
  });
  const data = await r.json();
  assert.equal(r.status, 200, JSON.stringify(data).slice(0, 300));
  return data;
}
async function publish(document) {
  item.document = document;
  const review = await send('review');
  await send('deploy', { active: review.active, digest: review.digest });
  return review;
}
/** Waits until the worker of the page has saved what it was asked to. */
const saved = (page, path) =>
  page.waitForFunction(async (path) => navigator.serviceWorker.controller && !!(await caches.match(path)), path, { polling: 100, timeout: 15000 });

for (const name of [undefined, 'astro'])
  test('visitors keep their pages without a connection, and get new versions with one: ' + (name ?? 'svelte'), async (t) => {
    const context = await browser.newContext();
    t.after(() => context.close());
    const page = await context.newPage();
    page.setDefaultTimeout(8000);
    const wrong = [];
    page.on('console', (m) => m.text().includes('Content Security Policy') && wrong.push(m.text()));
    page.on('pageerror', (e) => wrong.push(String(e)));
    await publish(website(name));

    const facts = await (await fetch(url + '/manifest.webmanifest')).json();
    assert.deepEqual([facts.name, facts.short_name, facts.display, facts.start_url], ['Kyoto, slowly', 'Kyoto', 'standalone', '/']);
    for (const { src, sizes } of facts.icons) {
      const icon = await sharp(Buffer.from(await (await fetch(url + src)).arrayBuffer())).metadata();
      assert.equal(icon.width + 'x' + icon.height, sizes);
    }

    await page.goto(url + '/story');
    await saved(page, '/story');
    // Chosen pages are saved, and a page that nobody opened is not.
    await saved(page, '/guides');
    assert.equal(await page.evaluate(() => caches.match('/newsletter').then((r) => !!r)), false);
    const cdp = await context.newCDPSession(page);
    const { installabilityErrors } = await cdp.send('Page.getInstallabilityErrors');
    // A private window can never install.
    assert.deepEqual(installabilityErrors.map((e) => e.errorId).filter((id) => id !== 'in-incognito'), []);
    await page.goto(url + '/newsletter');
    await page.locator('form input:not([data-trap])').first().fill('Is the garden open?');

    await stop(live);
    const answer = page.waitForFunction(() => document.querySelector('[data-note]').textContent);
    await context.setOffline(true);
    await page.locator('form [type=submit]').click();
    assert.match(await (await answer).jsonValue(), /You are offline, so your answers were not sent/);
    assert.equal(await page.locator('form input:not([data-trap])').first().inputValue(), 'Is the garden open?');
    await context.setOffline(false);

    await page.goto(url + '/guides?from=mail');
    assert.match(await page.locator('h1').textContent(), /Travel guides/);
    // Its CSS file and one size of its picture were saved too.
    assert.notEqual(await page.evaluate(() => getComputedStyle(document.querySelector('.site')).getPropertyValue('--accent')), '');
    await page.waitForFunction(() => [...document.images].some((i) => i.naturalWidth > 300));
    // Widgets that run in the browser still do.
    await page.goto(url + '/story');
    await page.waitForFunction(() => {
      [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Two').click();
      return [...document.querySelectorAll('p')].some((p) => p.textContent === 'Second');
    });
    await page.goto(url + '/thanks');
    assert.equal(await page.locator('h1').textContent(), 'You are offline');
    await page.getByRole('link', { name: 'Newsletter' }).waitFor();
    const list = await page.locator('main nav a').evaluateAll((links) => links.map((a) => a.getAttribute('href')).sort());
    assert.deepEqual(list, ['/', '/guides', '/newsletter', '/story']);

    await back();
    await page.getByRole('button', { name: 'Try again' }).click();
    await page.getByRole('heading', { name: 'Thank you' }).first().waitFor();
    // The next version shows at once, and what was saved follows.
    const next = website(name);
    next.pages[1].blocks.find((b) => b.kind === 'Hero').heading = 'Fresh guides';
    await publish(next);
    await page.goto(url + '/guides');
    assert.equal(await page.locator('h1').textContent(), 'Fresh guides');
    await page.waitForFunction(
      async () => {
        const names = (await caches.keys()).filter((k) => k.includes('-1-'));
        const page = names.length === 1 && (await (await caches.open(names[0])).match('/guides'));
        return page && (await page.text()).includes('Fresh guides');
      },
      undefined,
      { polling: 100 }
    );

    // A website that is no app any more leaves nothing behind.
    await publish(website(name, null));
    assert.equal(await (await fetch(url + '/sw.js')).text(), farewell);
    assert.equal((await fetch(url + '/manifest.webmanifest')).status, 404);
    await page.goto(url + '/');
    await page.waitForFunction(
      async () => !(await navigator.serviceWorker.getRegistrations()).length && !(await caches.keys()).length,
      undefined,
      { polling: 100 }
    );
    assert.equal(await page.locator('[data-install]').count(), 0);
    assert.deepEqual(wrong, []);
  });

test('the offer shows only where it works, in the language of the website', async (t) => {
  const document = website();
  document.seo.lang = 'vi';
  await publish(parseSite(document));
  const phone = await browser.newContext({ ...devices['iPhone 15'], defaultBrowserType: undefined });
  const desk = await browser.newContext();
  t.after(() => Promise.all([phone.close(), desk.close()]));
  const page = await phone.newPage();
  await page.goto(url);
  await page.getByRole('button', { name: 'Cài ứng dụng' }).click();
  await page.getByRole('dialog', { name: 'Cài Kyoto' }).waitFor();
  await page.getByText('Thêm vào MH chính').waitFor();
  await page.getByRole('button', { name: 'Xong' }).click();
  assert.equal(await page.getByRole('dialog').count(), 0);

  const other = await desk.newPage();
  await other.goto(url);
  assert.equal(await other.locator('[data-install]').isVisible(), false);
  // Chrome tells the page when the visitor can install it.
  await other.evaluate(() => {
    const event = new Event('beforeinstallprompt', { cancelable: true });
    event.prompt = async () => ((window.asked = true), { outcome: 'accepted' });
    dispatchEvent(event);
  });
  await other.locator('[data-install-now]').click();
  assert.equal(await other.evaluate(() => window.asked), true);
  assert.equal(await other.locator('[data-install]').isVisible(), false);

  const quiet = website();
  quiet.app.quiet = true;
  await publish(quiet);
  assert.doesNotMatch(await (await fetch(url)).text(), /data-install/);
  // Studio shows the pages in a frame, without any of it.
  assert.doesNotMatch((await send('preview', { document: quiet, path: '/' })).html, /manifest/);
});

test('every host gets the same files, and a website that is no app tells browsers to forget it', async () => {
  const asset = 'studio-' + 'a'.repeat(64) + '.mjs';
  const files = { '/': '<main></main>' };
  const release = { files, asset, runtime: '', digest: 'x', extras: { 'manifest.webmanifest': '{}', 'sw.js': 'self.app={}' } };
  assert.equal(publicFiles(release).get('sw.js'), 'self.app={}');
  assert.equal(publicFiles({ ...release, extras: {} }).get('sw.js'), farewell);
  assert.ok(bundle(release, { provider: 'docker' }).length);
  // Pictures with see-through parts get a ground, because phones would show black.
  const logo = await sharp({ create: { width: 300, height: 100, channels: 4, background: '#ff000000' } }).png().toBuffer();
  const look = { name: 'Kyoto', color: '#1a4a3e', ink: '#ffffff', paper: '#fcf1dd' };
  const { full } = await appIcons({ ...look, src: 'data:image/png;base64,' + logo.toString('base64') });
  const { channels } = await sharp(Buffer.from(Object.values(full.files)[0], 'base64')).stats();
  assert.deepEqual(channels.slice(0, 3).map((c) => Math.round(c.mean)), [0xfc, 0xf1, 0xdd]);
  // Other scripts than Latin, Greek and Cyrillic get a mark instead of an empty box.
  const icons = await Promise.all(['Kyoto', '京都', '東京'].map((name) => appIcons({ ...look, name })));
  assert.notEqual(icons[0].full.src, icons[1].full.src);
  assert.equal(icons[1].full.src, icons[2].full.src);
});
