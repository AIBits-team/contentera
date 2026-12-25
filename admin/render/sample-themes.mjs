/** The files of the themes that come with Contentera (sample-themes/). Their fonts come from the same packages as the built-in ones. */
import { readdir, readFile } from 'node:fs/promises';

const fontFiles = (name, cut) => ({
  [`assets/${name}.woff2`]: `files/${name}-latin-${cut}-normal.woff2`,
  [`assets/${name}-ext.woff2`]: `files/${name}-latin-ext-${cut}-normal.woff2`,
  [`assets/${name}-vi.woff2`]: `files/${name}-vietnamese-${cut}-normal.woff2`,
  [`assets/${name}-license.txt`]: 'LICENSE'
});
const samples = {
  'field-notes': ['newsreader', 'wght'],
  signboard: ['archivo', 'wdth']
};
export const sampleIds = Object.keys(samples);
export async function sampleTheme(id) {
  const [font, cut] = samples[id];
  const folder = new URL('sample-themes/' + id + '/', import.meta.url);
  const from = new URL('../node_modules/@fontsource-variable/' + font + '/', import.meta.url);
  const names = (await readdir(folder, { recursive: true })).filter((n) => /[^/]\.\w+$|LICENSE$/.test(n)).sort();
  const files = [...names.map((n) => [n, new URL(n, folder)]), ...Object.entries(fontFiles(font, cut)).map(([n, path]) => [n, new URL(path, from)])];
  return Object.fromEntries(await Promise.all(files.map(async ([n, url]) => [n, new Uint8Array(await readFile(url))])));
}
