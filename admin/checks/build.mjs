// Compiles Studio's own modules into `checks/dist`, as plain JavaScript with types.
import { execFileSync } from 'node:child_process';
import { readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
await rm(here + 'dist', { recursive: true, force: true });
execFileSync('pnpm', ['exec', 'tsc', '-p', 'checks/tsconfig.json'], { cwd: here + '..', stdio: 'inherit' });
// The admin's bundler finds './site' by itself. Node needs './site.js'.
for (const name of await readdir(here + 'dist', { recursive: true })) {
  if (!/\.(js|ts)$/.test(name)) continue;
  const text = await readFile(here + 'dist/' + name, 'utf8');
  await writeFile(
    here + 'dist/' + name,
    text.replace(/(\bfrom\s*|\bimport\(\s*)(['"])(\.\.?\/[^'"]+)\2/g, '$1$2$3.js$2')
  );
}
