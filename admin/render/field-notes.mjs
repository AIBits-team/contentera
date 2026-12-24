/** The files of the sample theme (field-notes/). Its font comes from the same packages as the built-in ones. */
import { readdir, readFile } from 'node:fs/promises';
const folder = new URL('field-notes/', import.meta.url);
const font = new URL('../node_modules/@fontsource-variable/newsreader/', import.meta.url);
const fonts = {
  'assets/newsreader.woff2': 'files/newsreader-latin-wght-normal.woff2',
  'assets/newsreader-ext.woff2': 'files/newsreader-latin-ext-wght-normal.woff2',
  'assets/newsreader-vi.woff2': 'files/newsreader-vietnamese-wght-normal.woff2',
  'assets/newsreader-license.txt': 'LICENSE'
};
export async function fieldNotes() {
  const names = (await readdir(folder, { recursive: true })).filter((n) => /[^/]\.\w+$|LICENSE$/.test(n)).sort();
  const files = [...names.map((n) => [n, new URL(n, folder)]), ...Object.entries(fonts).map(([n, path]) => [n, new URL(path, font)])];
  return Object.fromEntries(await Promise.all(files.map(async ([n, url]) => [n, new Uint8Array(await readFile(url))])));
}
