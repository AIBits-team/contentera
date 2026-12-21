// Only called inside e2e.mjs, against its fresh database and disposable server.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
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
    for (const framework of ['next', 'nuxt', 'sveltekit', 'ionic', 'html', 'alpine', 'angular', 'angularjs', 'preact', 'solid', 'lit', 'jquery', 'pwa', 'react', 'vue', 'svelte', 'astro']) {
      const title = framework + ' article';
      await articles.update(row.id, { title });
      const root = resolve('examples', framework);
      const output = { next: 'out', nuxt: '.output/public' }[framework] ?? 'dist';
      if (['next', 'nuxt', 'sveltekit'].includes(framework)) {
        const [tool, ...args] = {
          next: ['next', 'build', '--webpack'],
          nuxt: ['nuxt', 'generate'],
          sveltekit: ['vite', 'build']
        }[framework];
        execFileSync(resolve('node_modules/.bin', tool), args, {
          cwd: root, stdio: 'inherit', env: { ...process.env, NEXT_TELEMETRY_DISABLED: '1', NUXT_TELEMETRY_DISABLED: '1' }
        });
      } else if (['html', 'alpine', 'jquery', 'pwa'].includes(framework)) {
        const dist = resolve(root, 'dist');
        mkdirSync(dist, { recursive: true });
        copyFileSync('dist/contentera.global.js', resolve(dist, 'contentera.global.js'));
        copyFileSync(resolve(root, 'index.html'), resolve(dist, 'index.html'));
        if (framework === 'jquery') {
          copyFileSync('node_modules/jquery/dist/jquery.min.js', resolve(dist, 'jquery.min.js'));
        } else if (framework === 'alpine') {
          copyFileSync('node_modules/alpinejs/dist/cdn.min.js', resolve(dist, 'alpine.min.js'));
        } else if (framework === 'pwa') {
          for (const asset of ['manifest.webmanifest', 'icon.svg', 'sw.js']) {
            copyFileSync(resolve(root, asset), resolve(dist, asset));
          }
        }
      } else if (framework === 'astro') {
        run('astro', 'build', '--root', root);
        run('tsc', '--noEmit', '-p', 'examples/astro/tsconfig.json');
      } else {
        await build({ root, plugins: framework === 'svelte' ? [svelte()] : [], esbuild: { jsx: 'automatic' } });
      }
      const server = await preview({
        root, configFile: false, build: { outDir: output }, preview: { host: '127.0.0.1', port: 0, proxy: {
          '/api': { target: url, rewrite: path => path.slice(4) }
        } }
      });
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', err => {
        errors.push(err.message);
        console.error(framework, err.message);
      });
      page.setDefaultTimeout(8000);
      try {
        await page.goto(server.resolvedUrls.local[0]);
        await page.getByText(title, { exact: true }).waitFor();
        if (framework !== 'astro') {
          await articles.update(row.id, { title: 'Updated ' + title });
          await page.getByRole('button', { name: 'Refresh' }).click();
          await page.getByText('Updated ' + title, { exact: true }).waitFor();
        }
        if (framework === 'html') {
          const literal = '<b>Untrusted headline</b>';
          await articles.update(row.id, { title: literal });
          await page.getByRole('button', { name: 'Refresh' }).click();
          await page.getByText(literal, { exact: true }).waitFor();
          assert.equal(await page.locator('contentera-list b').count(), 0);
          await page.locator('contentera-list').evaluate(list => list.setAttribute('field', '../invalid'));
          await page.getByText('Specify an API, collection and field.').waitFor();
          await page.locator('contentera-list').evaluate(list => list.setAttribute('field', 'title'));
          await page.getByText(literal, { exact: true }).waitFor();
        }
        if (framework === 'pwa') {
          await page.waitForFunction(() => !!globalThis.navigator.serviceWorker.controller);
          await page.getByRole('button', { name: 'Refresh' }).click();
          await page.getByText('Updated ' + title, { exact: true }).waitFor();
          await page.context().setOffline(true);
          await page.reload();
          await page.getByText('Offline · saved articles', { exact: true }).waitFor();
          await page.getByText('Updated ' + title, { exact: true }).waitFor();
          await articles.update(row.id, { title: 'Back online' });
          await page.context().setOffline(false);
          await page.getByText('Back online', { exact: true }).waitFor();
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
