import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { loadEnv } from 'vite';
import { defineConfig } from 'vitest/config';

export default defineConfig(({ mode }) => {
  // `CONTENTERA_BUILD_DIR` lets the smoke test build a mock-mode copy without touching `build/`.
  const outDir = loadEnv(mode, '.', 'CONTENTERA_').CONTENTERA_BUILD_DIR || 'build';
  return {
    plugins: [
      tailwindcss(),
      sveltekit({
        // Static SPA: every route falls back to index.html, rendered client-side.
        adapter: adapter({ pages: outDir, assets: outDir, fallback: 'index.html', strict: false }),
        // Only the app's own scripts run. The build adds the hash of its inline start script and
        // writes the policy into index.html, so it holds wherever the files are served from. The
        // server sends the rest (framing, plugins, base URL) as headers.
        csp: { mode: 'hash', directives: { 'script-src': ['self'] } }
      })
    ],
    // Component tests run in jsdom (opted in per file) and need Svelte's browser build.
    resolve: mode === 'test' ? { conditions: ['browser'] } : undefined,
    test: {
      include: ['src/**/*.{test,spec}.ts'],
      environment: 'node',
      // Element styles read Tailwind's own files. Otherwise they are empty in tests.
      css: { include: [/tailwindcss/] }
    }
  };
});
