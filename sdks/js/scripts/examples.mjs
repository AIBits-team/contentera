// Only called inside e2e.mjs, against its fresh database and disposable server.
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import assert from 'node:assert/strict';
import { build, preview } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { chromium } from 'playwright-core';
import { createClient } from '@contentera/client';

export async function verifyExamples(url, credentials) {
  const admin = createClient({ url });
  const { accessToken } = await admin.auth.login(credentials);
  await admin.request('POST', '/schema/collections', {
    body: { name: 'web_posts', fields: [{ name: 'title', type: 'string', nullable: false }] }
  });
  const articles = admin.items('web_posts');
  const row = await articles.create({ title: 'First article' });
  await admin.request('PUT', '/roles/public/permissions', {
    body: [{ collection: 'web_posts', action: 'read', fields: ['title'], filter: null, validation: null, presets: null }]
  });

  execFileSync(process.execPath, ['dist/cli.js', 'codegen', '--url', url, '--out', 'examples/contentera.generated.ts'], {
    stdio: 'inherit', env: { ...process.env, CONTENTERA_TOKEN: accessToken }
  });
  const run = (tool, ...args) => execFileSync(resolve('node_modules/.bin', tool), args, {
    stdio: 'inherit', env: { ...process.env, CONTENTERA_URL: url, ASTRO_TELEMETRY_DISABLED: '1' }
  });
  run('tsc', '-p', 'examples/tsconfig.json');
  run('svelte-check', '--tsconfig', 'examples/tsconfig.json');

  const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
  try {
    for (const framework of ['react', 'vue', 'svelte', 'astro']) {
      const title = framework + ' article';
      await articles.update(row.id, { title });
      const root = resolve('examples', framework);
      if (framework === 'astro') {
        run('astro', 'build', '--root', root);
        run('tsc', '--noEmit', '-p', 'examples/astro/tsconfig.json');
      } else {
        await build({ root, plugins: framework === 'svelte' ? [svelte()] : [], esbuild: { jsx: 'automatic' } });
      }
      const server = await preview({
        root, preview: { host: '127.0.0.1', port: 0, proxy: {
          '/api': { target: url, rewrite: path => path.slice(4) }
        } }
      });
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', err => errors.push(err.message));
      page.setDefaultTimeout(8000);
      try {
        await page.goto(server.resolvedUrls.local[0]);
        await page.getByText(title, { exact: true }).waitFor();
        if (framework !== 'astro') {
          await articles.update(row.id, { title: 'Updated ' + title });
          await page.getByRole('button', { name: 'Refresh' }).click();
          await page.getByText('Updated ' + title, { exact: true }).waitFor();
        }
        assert.deepEqual(errors, []);
        console.log('[web] ' + framework + ' passed');
      } finally {
        await page.close();
        await server.close();
      }
    }
  } finally {
    await browser.close();
  }
}
