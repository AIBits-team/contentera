import { build } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { resolve } from 'node:path';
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
