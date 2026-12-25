// Collects what the website service uses to write pages into `pages/dist`. Run `render/builder.mjs` first.
import { cp, mkdir, rm } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const built = here + '../build-render/';
await rm(here + 'dist', { recursive: true, force: true });
await mkdir(here + 'dist', { recursive: true });
for (const name of ['compiler.js', 'runtime.mjs', 'site.js', 'consent.js', 'fonts']) await cp(built + name, here + 'dist/' + name, { recursive: true });
await cp(here + 'index.mjs', here + 'dist/index.js');
await cp(here + 'index.d.ts', here + 'dist/index.d.ts');
