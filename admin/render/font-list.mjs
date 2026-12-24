/*
 * Writes src/lib/website/font-list.json, the fonts people can add in Website Studio. Run it from `admin`
 * with the `data` folder of the npm package google-font-metadata, which is not a dependency:
 *
 *   node render/font-list.mjs /path/to/google-font-metadata/data
 *
 * A row is [family, style, flags]. Styles: s sans serif, r serif, d display, h handwriting, m monospace.
 * Flags: 1 has Vietnamese letters, 2 one file holds every weight.
 */
import { readFile, writeFile } from 'node:fs/promises';
import { packageOf } from './library.mjs';
const dir = process.argv[2];
const read = async (name) => JSON.parse(await readFile(dir + '/' + name, 'utf8'));
const [families, variable, licences] = await Promise.all(
  ['api-response.json', 'variable.json', 'licenses.json'].map(read)
);
const styles = { 'sans-serif': 's', serif: 'r', display: 'd', handwriting: 'h', monospace: 'm' };
const free = /Open Font License|Apache License|Ubuntu Font License/;
// Symbols, barcodes and drawings of letters are no use for text.
const drawn = /\b(Icons?|Symbols|Emoji|Barcode|Dingbats|Redacted|Blocks|Guides|Signwriting|SignWriting)\b|^Flow |^Libre Barcode|^Yarndings|^Playwrite .* Guides/;
const rows = families
  .filter((f) => f.subsets.includes('latin') && !drawn.test(f.family) && /^[A-Za-z0-9 ]{1,40}$/.test(f.family))
  .map((f) => {
    const id = f.family.toLowerCase().replaceAll(' ', '-');
    const flags = (f.subsets.includes('vietnamese') ? 1 : 0) + (variable[id]?.axes?.wght ? 2 : 0);
    return { id, flags, row: [f.family, styles[f.category], flags], licence: licences[id]?.license?.type ?? '' };
  })
  .filter((f) => free.test(f.licence));
// Keep a font only if its files are on npm.
const found = [];
const queue = [...rows];
await Promise.all(
  Array.from({ length: 24 }, async () => {
    for (let f = queue.shift(); f; f = queue.shift()) {
      const r = await fetch('https://registry.npmjs.org/' + packageOf(f.id, !!(f.flags & 2)) + '/latest');
      await r.body?.cancel();
      if (r.ok) found.push(f.row);
      else console.log('Left out', f.row[0], r.status);
    }
  })
);
found.sort((a, b) => a[0].localeCompare(b[0], 'en'));
await writeFile('src/lib/website/font-list.json', '[\n' + found.map((r) => JSON.stringify(r)).join(',\n') + '\n]\n');
console.log(found.length + ' of ' + families.length + ' fonts');
