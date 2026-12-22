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
const fontPath = /\/(font-[a-f0-9]{16}\.woff2)/g;
/** Load the font files that a set of rendered pages refers to. */
export async function fontAssets(files, dir) {
  const names = new Set(
    Object.values(files).flatMap((html) => [...html.matchAll(fontPath)].map((m) => m[1]))
  );
  const fonts = {};
  for (const name of [...names].sort())
    fonts[name] = (await readFile(new URL(name, dir))).toString('base64');
  if (names.size)
    fonts['font-licenses.txt'] = (await readFile(new URL('LICENSES.txt', dir))).toString('base64');
  return fonts;
}
