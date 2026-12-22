import { build } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { resolve } from 'node:path';
import { collectFonts } from './fonts.mjs';
for (const ssr of [true, false]) {
  const name = ssr ? 'compiler' : 'runtime';
  const entry = resolve('render/' + name + '.mjs');
  await build({
    configFile: false,
    plugins: [svelte({ configFile: false, emitCss: false, compilerOptions: { css: 'injected' } })],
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
const { webfonts } = await import(resolve('build-render/compiler.js'));
await collectFonts(Object.keys(webfonts), resolve('node_modules'), resolve('build-render/fonts'));
