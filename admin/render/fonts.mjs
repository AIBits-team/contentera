import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
// Latin and Vietnamese cover the supported site languages and keep exports small.
const subset = /-(latin|latin-ext|vietnamese)-wght-normal\.woff2/;
/** Copy open-licence font files into the build and describe their @font-face rules. */
export async function collectFonts(names, root, out) {
  await mkdir(out, { recursive: true });
  const faces = {};
  const licences = [];
  for (const name of names) {
    const dir = root + '/@fontsource-variable/' + name.toLowerCase().replaceAll(' ', '-') + '/';
    faces[name] = '';
    for (const [block, path] of (await readFile(dir + 'index.css', 'utf8')).matchAll(
      /@font-face\s*\{[^}]*url\(\.\/([^)]+)\)[^}]*\}/g
    )) {
      if (!subset.test(path)) continue;
      const bytes = await readFile(dir + path);
      const file = 'font-' + createHash('sha256').update(bytes).digest('hex').slice(0, 16) + '.woff2';
      await writeFile(out + '/' + file, bytes);
      faces[name] += block.replace(/url\([^)]+\)/, "url('/" + file + "')").replace(/\s+/g, ' ');
    }
    if (!faces[name]) throw Error('No font files for ' + name);
    licences.push(name + '\n\n' + (await readFile(dir + 'LICENSE', 'utf8')));
  }
  await writeFile(out + '/faces.json', JSON.stringify(faces));
  await writeFile(out + '/LICENSES.txt', licences.join('\n\n---\n\n'));
}
const fontPath = /\/(font-[a-f0-9]{16}\.(?:woff2?|ttf|otf))/g;
export const signatures = { '774f4632': 'woff2', '774f4646': 'woff', '00010000': 'ttf', 74727565: 'ttf', '4f54544f': 'otf' };
const formats = { ttf: 'truetype', otf: 'opentype' };
export const letters = /^U\+[0-9A-F?]{1,6}(-[0-9A-F]{1,6})?(,\s*U\+[0-9A-F?]{1,6}(-[0-9A-F]{1,6})?)*$/i;
/**
 * Fonts that the owner added: their files, their @font-face rules by name and their licences. `load` reads
 * one saved file. Everything is checked again, because the files come from the website's own content.
 */
export async function ownFonts(own, names, load) {
  const result = { faces: {}, files: {}, licences: [] };
  for (const font of own ?? []) {
    if (!names.has(font.name)) continue;
    result.faces[font.name] = '';
    const terms = new Set();
    for (const { id, weight } of font.files) {
      const item = await load(id);
      const parts = Array.isArray(item?.parts) ? item.parts.slice(0, 8) : [];
      if (!parts.length) throw Error(font.name + ' has a damaged font file. Add the font again.');
      for (const { data, range } of parts) {
        const bytes = Buffer.from(String(data ?? ''), 'base64');
        const ext = signatures[bytes.toString('hex', 0, 4)];
        if (!ext || bytes.length > 1500000 || (range !== undefined && !letters.test(range)))
          throw Error(font.name + ' has a damaged font file. Add the font again.');
        const file = 'font-' + createHash('sha256').update(bytes).digest('hex').slice(0, 16) + '.' + ext;
        result.files[file] = bytes.toString('base64');
        result.faces[font.name] +=
          "@font-face{font-family:'" + font.name + "';font-style:normal;font-display:swap;font-weight:" + weight +
          ";src:url('/" + file + "') format('" + (formats[ext] ?? ext) + "')" +
          (range ? ';unicode-range:' + range : '') + '}';
      }
      if (item.licence) terms.add(String(item.licence));
    }
    for (const text of terms) result.licences.push(font.name + '\n\n' + text);
  }
  return result;
}
/** Load the font files that a set of rendered pages refers to. `own` holds the ones the owner added. */
export async function fontAssets(pages, dir, own = { files: {}, licences: [] }) {
  const names = new Set(
    pages.flatMap((html) => [...html.matchAll(fontPath)].map((m) => m[1]))
  );
  const fonts = {};
  for (const name of [...names].sort())
    fonts[name] = own.files[name] ?? (await readFile(new URL(name, dir))).toString('base64');
  if (names.size)
    fonts['font-licenses.txt'] = Buffer.from(
      [await readFile(new URL('LICENSES.txt', dir), 'utf8'), ...own.licences].join('\n\n---\n\n')
    ).toString('base64');
  return fonts;
}
