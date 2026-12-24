/** The files that make a website installable: its icons, its manifest and its service worker. */
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import sharp from 'sharp';
import { cached, named } from './images.mjs';
/** Outlines of capital letters from Inter (SIL Open Font License), because the server has no fonts. */
const letters = JSON.parse(await readFile(new URL('./letters.json', import.meta.url), 'utf8'));
const save = (data) => {
  const name = named('icon', data, 'png');
  return { src: '/' + name, files: { [name]: data.toString('base64') } };
};
function drawing(name, color, ink) {
  const first = [...name.trim()][0]?.toUpperCase() ?? '';
  const path = letters[first] ?? letters[first.normalize('NFD')[0]];
  // Other scripts get a plain mark.
  const mark = path ? '<path transform="translate(256 256) scale(2.3)" d="' + path + '" fill="' + ink + '"/>' : '<circle cx="256" cy="256" r="104" fill="' + ink + '"/>';
  return Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512"><rect width="512" height="512" fill="' + color + '"/>' + mark + '</svg>');
}
/**
 * `small` and `large` show the picture as it is. `full` fills its square, because phones cut icons to their own
 * shape. `src` is the picture from the library, or nothing for the first letter of the name.
 */
export async function appIcons({ src, name, color, ink, paper }) {
  if (!src) {
    const at = async (size) => save(await sharp(drawing(name, color, ink)).resize(size).png().toBuffer());
    const [small, large] = await Promise.all([at(192), at(512)]);
    return { small, large, full: large };
  }
  return cached('app ' + paper, src, async (image) => {
    const upright = image.rotate();
    const solid = (await sharp(await upright.clone().png().toBuffer()).stats()).isOpaque;
    const at = async (size) =>
      save(await upright.clone().resize({ width: size, height: size, fit: 'contain', background: '#00000000' }).png().toBuffer());
    const room = solid ? 0 : 56;
    const full = await upright
      .clone()
      .resize({ width: 512 - 2 * room, height: 512 - 2 * room, fit: solid ? 'cover' : 'contain', background: paper })
      .extend({ top: room, bottom: room, left: room, right: room, background: paper })
      .flatten({ background: paper })
      .png()
      .toBuffer();
    return { small: await at(192), large: await at(512), full: save(full) };
  });
}
export function manifest({ app, lang, icons }) {
  const icon = (src, size, purpose) => ({ src, sizes: size + 'x' + size, type: 'image/png', purpose });
  return JSON.stringify({
    id: '/',
    name: app.title,
    short_name: app.name,
    lang,
    start_url: '/',
    scope: '/',
    display: 'standalone',
    theme_color: app.color,
    background_color: app.paper,
    icons: [icon(icons.small, 192, 'any'), icon(icons.large, 512, 'any'), icon(icons.full, 512, 'maskable')]
  });
}
const lasting = /\/(?:(?:img|site)-[a-f0-9]{16}|studio-[a-f0-9]{64})\.\w+/g;
/**
 * What the worker saves on the first visit. `pages` are the finished pages by path, and `script` answers with
 * the text of a script. Fonts are saved when a page uses them, because each has many files and few are needed.
 */
export function worker(code, { site, pages, offline, script }) {
  const files = new Set();
  const pictures = new Set();
  const sizes = [];
  const load = (name) => {
    if (files.has(name)) return;
    files.add(name);
    // Scripts name the others that they load.
    if (/\.m?js$/.test(name)) for (const [, more] of (script(name.slice(1)) ?? '').matchAll(/["'`]\.?\/?(site-[a-f0-9]{16}\.js)/g)) load('/' + more);
  };
  for (const html of [offline.html, ...Object.values(pages)]) {
    // Pictures for social apps stand in the meta tags.
    const seen = html.replace(/<meta[^>]*>/g, '');
    const several = new Set();
    for (const [, set] of seen.matchAll(/ srcset="([^"]*)"/g)) {
      const names = set.split(', ').map((part) => part.split(' ')[0]);
      for (const name of names) several.add(name);
      if (!sizes.some((s) => s[0] === names[0])) sizes.push(names);
      pictures.add(names[Math.min(1, names.length - 1)]);
    }
    for (const [name] of seen.matchAll(lasting)) {
      if (!name.startsWith('/img-')) load(name);
      else if (!several.has(name)) pictures.add(name);
    }
  }
  const facts = { site, pages: Object.keys(pages), files: [...files], pictures: [...pictures], sizes, offline: '/' + offline.name };
  const version = createHash('sha256').update(JSON.stringify([facts, pages, code])).digest('hex').slice(0, 16);
  return 'self.app=' + JSON.stringify({ ...facts, version }) + ';\n' + code;
}
/**
 * Stands at the same address for every website that is not an app. If it was one before, browsers find this and
 * delete what they saved.
 */
export const farewell =
  "self.addEventListener('install',()=>self.skipWaiting());self.addEventListener('activate',(e)=>e.waitUntil((async()=>{for(const name of await caches.keys())if(name.startsWith('contentera-'))await caches.delete(name);await self.registration.unregister()})()));\n";
