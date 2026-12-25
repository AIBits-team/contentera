/**
 * A theme in a real browser, under the rules of the live website: its styles come from one file, its script
 * and its component run, and without permission nothing runs. Set CHROME_PATH or install google-chrome.
 */
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { chromium } from 'playwright-core';
import { inlineScripts, policyFor } from '../policy.mjs';
import { compile, pages } from './builder.mjs';
import { page, theme } from './sample.mjs';

let browser, web, made;
const shown = {};
before(async () => {
  const executablePath = process.env.CHROME_PATH;
  [browser, made] = await Promise.all([
    chromium.launch(executablePath ? { executablePath } : { channel: 'chrome' }),
    compile(theme)
  ]);
  for (const allow of [true, false]) {
    const [parts] = await pages({ server: made.server, scripts: Object.keys(made.scripts), pages: [page(1)], allow: allow ? Object.keys(made.scripts) : [] });
    shown['/' + allow] =
      '<!doctype html><html lang="en"><head><title>Walks</title><link rel="stylesheet" href="/site.css"></head><body>' + parts.map((p) => p.html).join('') + parts.flatMap((p) => p.scripts).join('') + '</body></html>';
  }
  const rules = policyFor([], [], inlineScripts(Object.values(shown)));
  web = createServer((req, res) => {
    const script = made.scripts[req.url.slice(1)];
    if (shown[req.url]) return res.writeHead(200, { 'content-type': 'text/html', 'content-security-policy': rules }).end(shown[req.url]);
    if (req.url === '/site.css') return res.writeHead(200, { 'content-type': 'text/css' }).end(made.css);
    res.writeHead(script ? 200 : 404, { 'content-type': 'text/javascript' }).end(script);
  }).listen(0);
  await once(web, 'listening');
});
after(async () => {
  await browser?.close();
  web?.close();
  web?.closeAllConnections();
});
async function visit(path) {
  const tab = await browser.newPage();
  const problems = [];
  tab.on('console', (m) => m.type() === 'error' && !/favicon/.test(m.location().url) && problems.push(m.text()));
  tab.on('pageerror', (e) => problems.push(e.message));
  await tab.goto('http://127.0.0.1:' + web.address().port + path);
  return { tab, problems };
}
test('styles, the script and the component work under the rules of the website', async () => {
  const { tab, problems } = await visit('/true');
  assert.equal(await tab.$eval('.head', (e) => getComputedStyle(e).borderBottomStyle), 'double');
  await tab.click('[data-less]');
  assert.equal(await tab.$eval('.list', (e) => e.hasAttribute('data-short')), true);
  await tab.locator('.like').scrollIntoViewIfNeeded();
  await tab.waitForSelector('astro-island:not([ssr])');
  await tab.click('.like');
  await tab.getByText('Liked 4 times').waitFor({ timeout: 5000 });
  assert.deepEqual(problems, []);
});
test('without permission the page looks the same and nothing runs', async () => {
  const { tab, problems } = await visit('/false');
  assert.equal(await tab.$$eval('script', (all) => all.length), 0);
  await tab.click('.like');
  await tab.click('[data-less]');
  assert.equal(await tab.textContent('.like'), 'Liked 3 times');
  assert.equal(await tab.$eval('.head', (e) => getComputedStyle(e).borderBottomStyle), 'double');
  assert.deepEqual(problems, []);
});
