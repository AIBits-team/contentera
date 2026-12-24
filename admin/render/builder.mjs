import { build } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { resolve } from 'node:path';
import { writeFile } from 'node:fs/promises';
import { collectFonts } from './fonts.mjs';
for (const ssr of [true, false]) {
  const name = ssr ? 'compiler' : 'runtime';
  const entry = resolve('render/' + name + '.mjs');
  await build({
    configFile: false,
    plugins: [
      tailwindcss(),
      svelte({ configFile: false, emitCss: false, compilerOptions: { css: 'injected' } })
    ],
    resolve: { alias: [{ find: /^\.\/delivery$/, replacement: resolve('render/snapshot.mjs') }] },
    ssr: { noExternal: true },
    build: {
      ssr: ssr ? entry : false,
      lib: { entry, formats: ['es'], fileName: () => name + '.mjs' },
      outDir: 'build-render',
      emptyOutDir: ssr,
      copyPublicDir: false,
      minify: true
    }
  });
}
// Plain scripts. `site` has slides, players and timed messages, and a banner runs it before the page is
// complete. `consent` has the cookie banner and the connected services, only for websites that use them.
// `test` runs only on the test page of Studio.
// `app` belongs to websites that visitors can install, and `sw` is their service worker.
for (const name of ['site', 'consent', 'test', 'app', 'sw'])
  await build({
    configFile: false,
    build: {
      lib: { entry: resolve('render/' + name + '.mjs'), formats: ['iife'], name, fileName: () => name + '.js' },
      outDir: 'build-render',
      emptyOutDir: false,
      copyPublicDir: false,
      minify: true
    }
  });
await import('./astro/build.mjs');
const { webfonts, zipSync } = await import(resolve('build-render/compiler.js'));
await collectFonts(Object.keys(webfonts), resolve('node_modules'), resolve('build-render/fonts'));
// The theme that Contentera offers as a first one, as the file that an author would send.
const { fieldNotes } = await import('./field-notes.mjs');
await writeFile('build-render/field-notes.zip', zipSync(await fieldNotes(), { mtime: '2026-01-01' }));
