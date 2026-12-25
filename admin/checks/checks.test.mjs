// Runs the built package in plain Node, as another program would.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir, mkdtemp, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { diagnose, editableSite, insertSection, parseSite, sections, starter, summary, unreachable } from '@contentera/website-checks';

const copy = (value) => JSON.parse(JSON.stringify(value));

test('accepts the starter and names a change to one of its pages', () => {
  const before = editableSite(starter());
  assert.equal(before.pages.length, 5);
  assert.deepEqual(unreachable(before), []);
  assert.ok(diagnose(before).some((f) => f.type === 'SEO' && f.target === 'seo'));
  const after = copy(before);
  after.pages[1].blocks[0].heading = 'Walks for a rainy day';
  assert.deepEqual(summary(before, parseSite(after)), ['Edit sections on Travel guides']);
});

test('adds a ready-made section with its place in the layout', () => {
  const site = editableSite(starter());
  const before = site.pages[0].blocks.length;
  insertSection(site.pages[0], sections[0], site.pages[0].grids.length, 0);
  assert.ok(editableSite(site).pages[0].blocks.length > before);
});

test('refuses what Studio refuses, in the same words', () => {
  const site = starter();
  site.pages[1].path = 'javascript:alert(1)';
  assert.throws(() => parseSite(site), /Choose a unique lowercase path/);
  const other = starter();
  other.pages[0].links[0].to = 'unknown';
  assert.throws(() => parseSite(other), /Choose an existing destination/);
});

test('gives its types to a strict Node project', async () => {
  const here = fileURLToPath(new URL('.', import.meta.url));
  const dir = await mkdtemp(join(tmpdir(), 'checks-'));
  try {
    await mkdir(join(dir, 'node_modules/@contentera'), { recursive: true });
    await symlink(here, join(dir, 'node_modules/@contentera/website-checks'), 'dir');
    await writeFile(join(dir, 'package.json'), '{"type":"module"}');
    await writeFile(
      join(dir, 'use.ts'),
      `import { parseSite, type Site } from '@contentera/website-checks';
export const first: string = (parseSite({}) satisfies Site).pages[0]!.name;
// @ts-expect-error A page has no title.
export const wrong = parseSite({}).pages[0]!.title;
`
    );
    // Without skipLibCheck, so a type that is missing in the package fails here too.
    execFileSync(
      process.execPath,
      [here + '../node_modules/typescript/bin/tsc', '--noEmit', '--strict', '--module', 'nodenext', '--target', 'es2023', 'use.ts'],
      { cwd: dir, stdio: 'inherit' }
    );
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
