// SDK build: clean dist/, compile, mark the CLI entry executable.
import { chmodSync, rmSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
rmSync(join(root, 'dist'), { recursive: true, force: true });

const tsc = join(root, 'node_modules', 'typescript', 'bin', 'tsc');
const res = spawnSync(process.execPath, [tsc, '-p', join(root, 'tsconfig.build.json')], {
  stdio: 'inherit',
  cwd: root
});
if (res.status !== 0) process.exit(res.status ?? 1);

chmodSync(join(root, 'dist', 'cli.js'), 0o755);
console.log('built dist/');

// A self-contained classic script for sites without a bundler or import map.
const { build } = await import('vite');
await build({
  configFile: false,
  build: {
    emptyOutDir: false,
    lib: {
      entry: join(root, 'src/web/browser.ts'),
      name: 'Contentera',
      formats: ['iife'],
      fileName: () => 'contentera.global.js'
    }
  }
});
