/** The two jobs of the closed builder: compile a theme, and write pages with it. */
import { randomBytes } from 'node:crypto';
import { mkdtemp, realpath, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { apart } from './apart.mjs';
import { check, islandStyle } from './check.mjs';
import { sectionsOf, ThemeError } from './package.mjs';

/** One request asks for at most as many pages. */
const mostPages = 100;
/** The code may read its own files. Node's rules are only a help here: the WebAssembly engine is the wall. */
const reading = ['--permission', '--allow-fs-read=' + fileURLToPath(new URL('../../', import.meta.url)), '--max-old-space-size=512'];
/**
 * A theme, compiled: `server` runs in the closed engine, `scripts` in the browser, and `css` is for the pages.
 * `files` are the texts of the package by their paths.
 */
export async function compile(files, ms = 60000) {
  sectionsOf(files);
  const dir = await realpath(await mkdtemp(join(tmpdir(), 'theme-')));
  try {
    const made = await apart('compile.mjs', { files, dir }, { ms, flags: ['--max-old-space-size=512'] });
    if (Object.keys(files).some((f) => f.endsWith('.svelte'))) made.css = islandStyle + '\n' + made.css;
    return made;
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}
/**
 * The checked `html` of each section of each page, and its `scripts`. A page is a list of `{ name, props }`.
 * `allow` has the names of the scripts that a person allowed. `ms` is the time for all pages together.
 */
export async function pages({ server, scripts = [], pages, allow = [] }, ms = 20000) {
  if (!Array.isArray(pages) || pages.length > mostPages || !pages.every(Array.isArray))
    throw new ThemeError('Ask for up to ' + mostPages + ' pages.');
  const mark = '<!--' + randomBytes(16).toString('hex') + '-->';
  // The engine stops by itself first. The rest is for one that does not.
  const made = await apart('closed.mjs', { server, pages, mark, ms }, { ms: ms + 5000, flags: reading });
  return made.map((html, i) => {
    const parts = pages[i].length ? html.split(mark) : [];
    if (parts.length !== pages[i].length) throw new ThemeError('The theme mixed up its sections.');
    return parts.map((part) => check(part.trim(), scripts, allow));
  });
}
