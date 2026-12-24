/** Builds the Astro engine into build-render/astro. Afterwards it runs without Astro, Vite or node_modules. */
import { build } from 'astro';
import { passthroughImageService } from 'astro/config';
import svelte from '@astrojs/svelte';
import tailwindcss from '@tailwindcss/vite';
import { fileURLToPath } from 'node:url';

const at = (path) => fileURLToPath(new URL(path, import.meta.url));
/** Pages are written to files, so the engine is a function and not a server. */
const files = {
  name: 'contentera-files',
  hooks: {
    'astro:config:done': ({ setAdapter }) =>
      setAdapter({
        name: 'contentera-files',
        entrypointResolution: 'auto',
        serverEntrypoint: at('entry.mjs'),
        adapterFeatures: { buildOutput: 'server' },
        supportedAstroFeatures: { serverOutput: 'stable' }
      })
  }
};
// The same names as the other scripts of a website, so every host accepts and caches them.
const names = {
  entryFileNames: 'site-[hash:16].js',
  chunkFileNames: 'site-[hash:16].js',
  hashCharacters: 'hex'
};
await build({
  root: at('.'),
  configFile: false,
  outDir: at('../../build-render/astro'),
  cacheDir: at('../../node_modules/.astro'),
  output: 'server',
  logLevel: 'warn',
  // Spaces between elements stay as the Svelte engine writes them.
  compressHTML: false,
  session: false,
  image: { service: passthroughImageService() },
  integrations: [svelte({ compilerOptions: { css: 'injected' } })],
  adapter: files,
  vite: {
    plugins: [tailwindcss()],
    resolve: { alias: [{ find: /^\.\/delivery$/, replacement: at('../snapshot.mjs') }] },
    ssr: { noExternal: true },
    environments: { client: { build: { rolldownOptions: { output: names } } } }
  }
});
