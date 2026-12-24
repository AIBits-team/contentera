/**
 * Runs the cookie banner in a real browser, with stand-ins for Google, Meta and TikTok and the security
 * rules of the local website. Needs Chrome: set CHROME_PATH or install google-chrome.
 */
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { chromium } from 'playwright-core';
import { compile, outside, plan, starter, upgrade } from '../build-render/compiler.js';
import { policyFor } from './policy.mjs';

const script = await readFile(new URL('../build-render/consent.js', import.meta.url), 'utf8');
const all = { gtm: 'GTM-ABC1234', ga: 'G-ABC1234567', meta: '123456789012345', tiktok: 'C4ABCDEFGHIJKLMNOP12' };
const origin = 'https://kyoto.example.com';
let browser;
before(async () => {
  const executablePath = process.env.CHROME_PATH;
  browser = await chromium.launch(executablePath ? { executablePath } : { channel: 'chrome' });
});
after(() => browser?.close());

async function visit(t, { connections = all, banner, size = [1280, 800] } = {}) {
  const site = { ...upgrade(starter(), 'Kyoto'), connections, banner };
  const files = compile(plan(site), { images: {}, stories: [] }, 'r.mjs', {}, 's.js', 'ask.js');
  const policy = policyFor(outside(site).map((s) => s.id));
  const context = await browser.newContext({ viewport: { width: size[0], height: size[1] } });
  t.after(() => context.close());
  const asked = [];
  const blocked = [];
  await context.route('**/*', (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) {
      asked.push(url.hostname + url.pathname);
      return route.fulfill({ contentType: 'text/javascript', body: '' });
    }
    if (url.pathname === '/ask.js') return route.fulfill({ contentType: 'text/javascript', body: script });
    const body = files[url.pathname];
    return route.fulfill({ status: body ? 200 : 404, contentType: 'text/html', headers: { 'content-security-policy': policy }, body: body ?? '' });
  });
  const page = await context.newPage();
  page.on('console', (m) => m.text().includes('Content Security Policy') && blocked.push(m.text()));
  page.on('pageerror', (e) => blocked.push(String(e)));
  await page.goto(origin);
  return { page, asked, blocked, press: (name) => page.getByRole('button', { name, exact: true }).click() };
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
