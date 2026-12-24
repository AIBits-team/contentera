/**
 * Runs the cookie banner in a real browser, with stand-ins for Google, Meta and TikTok and the security
 * rules of the local website. Needs Chrome: set CHROME_PATH or install google-chrome.
 */
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { chromium } from 'playwright-core';
import { compile, plan, prepare, starter, upgrade, uses } from '../build-render/compiler.js';
import { boxPolicy, policyFor } from './policy.mjs';

const script = await readFile(new URL('../build-render/consent.js', import.meta.url), 'utf8');
const tester = await readFile(new URL('../build-render/test.js', import.meta.url), 'utf8');
const all = { gtm: 'GTM-ABC1234', ga: 'G-ABC1234567', meta: '123456789012345', tiktok: 'C4ABCDEFGHIJKLMNOP12' };
const origin = 'https://kyoto.example.com';
let browser;
before(async () => {
  const executablePath = process.env.CHROME_PATH;
  browser = await chromium.launch(executablePath ? { executablePath } : { channel: 'chrome' });
});
after(() => browser?.close());

async function visit(t, { connections = all, banner, code, blocks, key, size = [1280, 800] } = {}) {
  const site = { ...upgrade(starter(), 'Kyoto'), connections, banner, code };
  if (blocks) {
    const [home] = site.pages;
    const links = [{ label: 'Book', to: site.pages[1].id }];
    site.pages[0] = { ...home, blocks, links, grids: blocks.map(() => ({ spans: [12], counts: [1], gap: 16 })) };
  }
  const tree = plan(site);
  if (key) tree.test = { key, script: 'test.js' };
  const boxes = await prepare(tree);
  assert.deepEqual(boxes.faults, []);
  const { files, sheets } = compile(tree, { images: {}, stories: [] }, 'r.mjs', {}, 's.js', 'ask.js');
  const policy = policyFor(uses(site));
  const context = await browser.newContext({ viewport: { width: size[0], height: size[1] } });
  t.after(() => context.close());
  const asked = [];
  const blocked = [];
  await context.route('**/*', (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) {
      asked.push(url.hostname + url.pathname);
      return route.fulfill({ contentType: 'text/javascript', body: url.pathname === '/first.js' ? 'window.order = ["first"]' : '' });
    }
    if (url.pathname === '/ask.js') return route.fulfill({ contentType: 'text/javascript', body: script });
    if (url.pathname === '/test.js') return route.fulfill({ contentType: 'text/javascript', body: tester });
    const own = boxes.files[url.pathname.slice(1)];
    if (own && url.pathname.endsWith('.html'))
      return route.fulfill({ contentType: 'text/html', headers: { 'content-security-policy': boxPolicy }, body: Buffer.from(own, 'base64') });
    const css = own ? Buffer.from(own, 'base64') : sheets[url.pathname.slice(1)];
    if (css) return route.fulfill({ contentType: 'text/css', body: css });
    const body = files[url.pathname];
    return route.fulfill({ status: body ? 200 : 404, contentType: 'text/html', headers: { 'content-security-policy': policy }, body: body ?? '' });
  });
  const page = await context.newPage();
  // The test page tells the window around it. Here that is the page itself.
  const heard = [];
  await page.exposeFunction('hear', (m) => void heard.push(m));
  await page.addInitScript(() => addEventListener('message', (e) => e.data?.test && window.hear(e.data)));
  page.on('console', (m) => m.text().includes('Content Security Policy') && blocked.push(m.text()));
  page.on('pageerror', (e) => blocked.push(String(e)));
  await page.goto(origin);
  return { page, files, asked, blocked, heard, press: (name) => page.getByRole('button', { name, exact: true }).click() };
}
const google = ['www.googletagmanager.com/gtm.js', 'www.googletagmanager.com/gtag/js'];
const ads = ['connect.facebook.net/en_US/fbevents.js', 'analytics.tiktok.com/i18n/pixel/events.js'];

test('nothing loads before the choice, and accepting loads every service once', async (t) => {
  const { page, asked, blocked, press } = await visit(t);
  await page.getByRole('region', { name: 'Your choice about cookies' }).waitFor();
  assert.deepEqual(asked, []);
  await press('Accept all');
  await page.waitForFunction(() => document.querySelectorAll('head script[async]').length === 4);
  await page.waitForTimeout(100);
  assert.deepEqual([...asked].sort(), [...google, ...ads].sort());
  const state = await page.evaluate(() => ({
    layer: window.dataLayer.map((a) => (a.length ? [...a].slice(0, 3) : a.event)),
    meta: window.fbq.queue,
    tiktok: window.ttq.map((v) => v[0]),
    pixel: Object.keys(window.ttq._i)
  }));
  // Google reads the refusal first, then the answer, then starts.
  assert.deepEqual(state.layer.slice(0, 2).map((a) => a.slice(0, 2)), [['consent', 'default'], ['consent', 'update']]);
  assert.ok(Object.values(state.layer[0][2]).every((v) => v === 'denied'));
  assert.ok(Object.values(state.layer[1][2]).every((v) => v === 'granted'));
  assert.equal(state.layer[2], 'gtm.js');
  assert.deepEqual(state.meta, [['init', all.meta], ['track', 'PageView']]);
  assert.deepEqual([state.tiktok, state.pixel], [['page'], [all.tiktok]]);
  assert.deepEqual(blocked, []);
  // The next page remembers the choice.
  await page.goto(origin + '/guides');
  await page.getByRole('button', { name: 'Cookie choices' }).waitFor();
  assert.equal(await page.getByRole('region', { name: 'Your choice about cookies' }).count(), 0);
  assert.equal(asked.length, 8);
});
test('refusing loads nothing, and one purpose loads only its services', async (t) => {
  const { page, asked, press } = await visit(t);
  await press('Only necessary');
  assert.equal(await page.evaluate(() => document.activeElement.textContent), 'Cookie choices');
  await page.reload();
  await press('Cookie choices');
  assert.deepEqual(asked, []);
  await page.getByLabel('Statistics').check();
  await press('Save my choice');
  await page.waitForTimeout(150);
  assert.deepEqual([...asked].sort(), [...google].sort());
  const consent = await page.evaluate(() => window.dataLayer.filter((a) => a[1] === 'update').at(-1)[2]);
  assert.deepEqual([consent.analytics_storage, consent.ad_storage], ['granted', 'denied']);
});
test('taking a choice back removes cookies and starts the page without the services', async (t) => {
  const { page, asked, press } = await visit(t, { connections: { ga: all.ga } });
  // One purpose needs no list to choose from.
  assert.equal(await page.getByRole('button', { name: 'Choose' }).count(), 0);
  await press('Accept all');
  await page.evaluate(() => {
    document.cookie = '_ga=1; path=/; domain=example.com';
    document.cookie = 'basket=1; path=/';
  });
  await press('Cookie choices');
  await Promise.all([page.waitForEvent('load'), press('Only necessary')]);
  await page.getByRole('button', { name: 'Cookie choices' }).waitFor();
  assert.equal(await page.evaluate(() => document.cookie), 'basket=1');
  assert.equal(asked.length, 1);
});
test("the owner's own banner asks, so services load right away", async (t) => {
  const { page, asked } = await visit(t, { connections: { gtm: all.gtm }, banner: { own: true } });
  await page.waitForTimeout(150);
  assert.deepEqual(asked, google.slice(0, 1));
  assert.deepEqual(await page.evaluate(() => window.dataLayer.map((v) => v.event)), ['gtm.js']);
});
test('the banner fits small screens and works with the keyboard', async (t) => {
  for (const banner of [undefined, { corner: true }]) {
    const { page, press } = await visit(t, { banner, size: [320, 560] });
    await page.keyboard.press('Tab');
    assert.equal(await page.evaluate(() => document.activeElement.textContent), 'Accept all');
    await press('Choose');
    const box = await page.getByRole('region', { name: 'Your choice about cookies' }).boundingBox();
    assert.ok(box.x >= 0 && box.x + box.width <= 320 && box.y >= 0 && box.y + box.height <= 560, JSON.stringify(box));
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 320);
    if (process.env.SHOTS) await page.screenshot({ path: process.env.SHOTS + '/phone' + !!banner + '.png' });
  }
  if (!process.env.SHOTS) return;
  const { page } = await visit(t);
  await page.screenshot({ path: process.env.SHOTS + '/wide.png' });
});

const piece = (id, needs, code, more) => ({ id, name: id, needs, code, place: 'end', ...more });
test('custom code waits for its permission, then runs in order and still sees the page load', async (t) => {
  const code = [
    piece('now', 'necessary', '<script>window.now = document.readyState</script>', { place: 'head' }),
    piece(
      'chat',
      'marketing',
      `<div id="chat"></div>
<script src="https://chat.example/first.js"></script>
<script>
  order.push('second', document.currentScript.parentNode === document.body);
  addEventListener('DOMContentLoaded', () => order.push('ready'));
  window.addEventListener('load', () => order.push('load'));
</script>`
    ),
    piece('count', 'statistics', '<script>window.counted = true</script>', { place: 'start' })
  ];
  const { page, asked, blocked, press } = await visit(t, { connections: undefined, code });
  assert.deepEqual(await page.evaluate(() => [window.now, window.order, window.counted, document.getElementById('chat')]), ['loading', undefined, undefined, null]);
  assert.deepEqual(asked, []);
  await press('Choose');
  await page.getByLabel('Marketing').check();
  await press('Save my choice');
  await page.waitForFunction(() => window.order?.length === 5);
  assert.deepEqual(await page.evaluate(() => [window.order, window.counted]), [['first', 'second', true, 'ready', 'load'], undefined]);
  // The next page runs it without asking, only once.
  await page.reload();
  await page.waitForFunction(() => window.order?.length === 5);
  assert.deepEqual(blocked, []);
});
test('the test page says which code failed and on which line', async (t) => {
  const broken = '<p>a</p>\n<script>\n  var a = 1;\n  booking.open();\n</script>';
  const code = [
    piece('now', 'necessary', broken, { place: 'start' }),
    piece('late', 'marketing', '\n' + broken),
    piece('timer', 'necessary', '<script>\n\nsetTimeout(() => {\n  timer.open();\n});</script>')
  ];
  const { page, heard, press } = await visit(t, { connections: { meta: all.meta }, code, key: 'k1' });
  await page.waitForTimeout(100);
  await press('Accept all');
  await page.waitForTimeout(200);
  const faults = heard.filter((m) => m.kind === 'error').map((m) => [m.id, m.line, m.text]);
  assert.deepEqual(faults, [
    ['now', 4, 'ReferenceError: booking is not defined'],
    ['timer', 4, 'ReferenceError: timer is not defined'],
    ['late', 4, 'ReferenceError: booking is not defined']
  ]);
  assert.equal(heard[0].kind, 'ready');
  assert.deepEqual(heard.find((m) => m.kind === 'choice').choice, { marketing: true });
  // The real choice of this browser stays as it was.
  assert.equal(await page.evaluate(() => localStorage.length), 0);
  await page.evaluate(() => document.querySelector('a[href="/guides"]').click());
  await page.waitForTimeout(50);
  assert.equal(heard.at(-1).path, '/guides');
});

const element = (kind, nodeId, more) => ({ kind, heading: kind, text: 'Text', color: '#ffffff', image: '', nodeId, ...more });
const button = (more) => element('Button', 'b1', { action: 0, ...more });
test('code of an element starts at its moment, with the button itself, and one mistake stops nothing else', async (t) => {
  const blocks = [
    button({ code: { js: 'event.preventDefault();\nwindow.hit = (window.hit ?? 0) + 1;\nelement.dataset.hit = hit', on: 'click', needs: 'necessary' } }),
    element('Text', 't1', { code: { js: 'window.opened = element.dataset.node', on: 'load', needs: 'necessary' } }),
    element('Text', 't2', { code: { js: 'var a = 1;\nmissing.open()', on: 'load', needs: 'necessary' } }),
    element('Text', 't3', { code: { js: 'window.ads = (window.ads ?? 0) + 1', on: 'load', needs: 'marketing' } }),
    ...[1, 2, 3, 4, 5, 6].map((i) => element('Hero', 'h' + i)),
    element('Text', 't4', { code: { js: 'window.seen = true', on: 'view', needs: 'necessary' } })
  ];
  const { page, heard, press } = await visit(t, { connections: undefined, blocks, key: 'k1' });
  assert.deepEqual(await page.evaluate(() => [window.opened, window.ads, window.seen]), ['t1', undefined, undefined]);
  const book = page.locator('[data-node="b1"] a');
  await book.click();
  await book.click();
  assert.deepEqual(await page.evaluate(() => [window.hit, document.querySelector('[data-node="b1"] a').dataset.hit]), [2, '2']);
  await press('Accept all');
  assert.equal(await page.evaluate(() => window.ads), 1);
  await page.locator('[data-node="t4"]').scrollIntoViewIfNeeded();
  await page.waitForFunction(() => window.seen);
  await page.waitForTimeout(100);
  assert.deepEqual(heard.filter((m) => m.kind === 'error').map((m) => [m.id, m.line, m.text]), [['t2', 2, 'ReferenceError: missing is not defined']]);
  assert.deepEqual([...new Set(heard.filter((m) => m.kind === 'ran').map((m) => m.id))].sort(), ['b1', 't1', 't2', 't3', 't4']);
});
test('events reach every service that the visitor allows, also the ones from before', async (t) => {
  const blocks = [button({ events: [{ on: 'click', name: 'Lead' }] }), element('Text', 't1', { events: [{ on: 'load', name: 'menu_seen' }] })];
  const { page, heard, press } = await visit(t, { blocks, key: 'k1' });
  await page.evaluate(() => document.querySelector('[data-node="b1"] a').addEventListener('click', (e) => e.preventDefault()));
  const click = () => page.locator('[data-node="b1"] a').click();
  await click();
  assert.equal(await page.evaluate(() => window.fbq), undefined);
  await press('Accept all');
  await click();
  await page.waitForTimeout(100);
  const got = await page.evaluate(() => ({
    gtm: window.dataLayer.filter((d) => d.event && !d.event.startsWith('gtm')).map((d) => d.event),
    ga: window.dataLayer.filter((d) => d[0] === 'event').map((d) => d[1]),
    meta: window.fbq.queue.map((q) => [...q].slice(0, 2)),
    tiktok: window.ttq.map((v) => [...v].slice(0, 2))
  }));
  const names = ['menu_seen', 'Lead', 'Lead'];
  assert.deepEqual([got.gtm, got.ga], [names, names]);
  assert.deepEqual(got.meta.slice(2), [['trackCustom', 'menu_seen'], ['track', 'Lead'], ['track', 'Lead']]);
  assert.deepEqual(got.tiktok.slice(1), names.map((n) => ['track', n]));
  assert.deepEqual(heard.filter((m) => m.kind === 'sent').map((m) => [m.name, m.to.length]), names.map((n) => [n, 4]));
});
test('own styles go to the CSS file of the page, on the element itself', async (t) => {
  const blocks = [
    button({ code: { tailwind: 'rounded-none md:tracking-widest', css: 'color: rgb(1, 2, 3);\n&:hover { opacity: .5 }' } }),
    element('Text', 't1', { code: { tailwind: 'p-10' } })
  ];
  const { page, files, blocked } = await visit(t, { connections: undefined, blocks });
  const look = await page.evaluate(() => {
    const [b, p] = ['[data-node="b1"] a', '[data-node="t1"]'].map((s) => getComputedStyle(document.querySelector(s)));
    return [b.borderRadius, b.color, b.letterSpacing !== 'normal', p.padding];
  });
  assert.deepEqual(look, ['0px', 'rgb(1, 2, 3)', true, '40px']);
  await page.locator('[data-node="b1"] a').hover();
  await page.waitForFunction(() => getComputedStyle(document.querySelector('[data-node="b1"] a')).opacity === '0.5');
  assert.ok(!/ style="|<style/.test(files['/']) && !files['/'].includes('tracking-widest'));
  assert.deepEqual(blocked, []);
});
test('a Code widget waits, fits its content and cannot touch the page', async (t) => {
  const js = [
    'const can = (f) => { try { return !!f() } catch { return false } };',
    'document.getElementById("out").textContent = JSON.stringify([can(() => parent.document.body), can(() => localStorage), can(() => document.cookie = "a=1")]);',
    'setTimeout(() => {',
    '  gone.open();',
    '});'
  ].join('\n');
  const blocks = [
    element('Code', 'w1', { heading: 'Booking calendar', code: { html: '<div class="h-[700px] bg-brand"></div><p id="out"></p>', js, css: '#out { color: rgb(4, 5, 6) }', needs: 'marketing' } }),
    element('Code', 'w2', { heading: 'Clock', code: { html: '<p>12:00</p>', needs: 'necessary', height: 300 } })
  ];
  const { page, heard, blocked, press } = await visit(t, { connections: undefined, blocks, key: 'k1' });
  assert.equal(await page.locator('iframe').count(), 1);
  assert.equal((await page.getByTitle('Clock').boundingBox()).height, 300);
  await page.getByText('This part comes from another provider. It loads after you accept marketing.').waitFor();
  await press('Accept marketing and show it');
  const box = page.frameLocator('iframe[title="Booking calendar"]');
  await box.locator('#out').waitFor();
  assert.equal(await box.locator('#out').textContent(), '[false,false,false]');
  assert.equal(await box.locator('#out').evaluate((e) => getComputedStyle(e).color), 'rgb(4, 5, 6)');
  await page.waitForFunction(() => document.querySelector('iframe[title="Booking calendar"]').offsetHeight > 700);
  await page.waitForTimeout(100);
  const height = await page.evaluate(() => document.querySelector('iframe[title="Booking calendar"]').offsetHeight);
  assert.ok(height < 800, 'grew to ' + height);
  // The answer counts for the whole website, and the banner is gone.
  assert.equal(await page.getByRole('region', { name: 'Your choice about cookies' }).count(), 0);
  assert.deepEqual(heard.filter((m) => m.kind === 'error').map((m) => [m.id, m.line, m.text]), [['w1', 4, 'ReferenceError: gone is not defined']]);
  assert.deepEqual(blocked, ['ReferenceError: gone is not defined']);
});
