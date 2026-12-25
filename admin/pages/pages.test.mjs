/** The package as another program gets it: packed, unpacked elsewhere, and opened in a browser. */
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { existsSync } from 'node:fs';
import { mkdtemp, rm } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { chromium } from 'playwright-core';
import { starter, upgrade } from '../build-render/compiler.js';

const here = fileURLToPath(new URL('.', import.meta.url));
const chrome = [process.env.CHROME_PATH, '/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser', '/opt/pw-browsers/chromium'].find((p) => p && existsSync(p));
const types = { html: 'text/html', css: 'text/css', js: 'text/javascript', mjs: 'text/javascript', woff2: 'font/woff2' };

test('a website becomes files that open in a browser', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-pages-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  execFileSync('pnpm', ['pack', '--pack-destination', dir], { cwd: here });
  execFileSync('tar', ['-xzf', join(dir, 'contentera-website-pages-0.0.0.tgz'), '-C', dir]);
  const { websiteFiles } = await import(pathToFileURL(join(dir, 'package/dist/index.js')));

  const site = upgrade(starter(), 'Kyoto');
  site.theme.font = 'Lora';
  site.pages[0].blocks.find((b) => b.kind === 'Hero').image = 'not-given';
  const { files, warnings } = await websiteFiles(site);
  assert.equal(Object.keys(files).filter((f) => f.endsWith('index.html')).length, site.pages.length);
  assert.ok(warnings.some((w) => w.startsWith('Grey areas')), warnings.join('\n'));
  await assert.rejects(websiteFiles({ version: 99 }), Error);

  const missing = [];
  const server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, 'http://x').pathname).slice(1);
    const name = [path, join(path, 'index.html')].find((n) => files[n] !== undefined);
    if (!name) {
      if (path !== 'favicon.ico') missing.push(path);
      return res.writeHead(404).end();
    }
    res.writeHead(200, { 'Content-Type': types[name.split('.').pop()] }).end(files[name]);
  }).listen(0, '127.0.0.1');
  await once(server, 'listening');
  const browser = await chromium.launch({ executablePath: chrome, args: ['--no-sandbox'] });
  t.after(async () => {
    await browser.close();
    server.close();
  });
  const page = await browser.newPage();
  const problems = [];
  page.on('pageerror', (e) => problems.push(e.message));
  for (const { path } of site.pages) {
    await page.goto(`http://127.0.0.1:${server.address().port}${path}`, { waitUntil: 'networkidle' });
    assert.ok(await page.getByRole('heading').first().isVisible(), path);
  }
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  assert.ok(await page.evaluate(() => document.fonts.ready.then(() => [...document.fonts].some((f) => /Lora/.test(f.family) && f.status === 'loaded'))), 'the font of the theme');
  assert.deepEqual({ missing, problems }, { missing: [], problems: [] });
});
