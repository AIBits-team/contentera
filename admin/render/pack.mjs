/** Reads the zip file of a theme. Everything in it comes from other people, so nothing here trusts it. */
import { createHash } from 'node:crypto';
import sharp from 'sharp';
import { parseManifest, unzipSync } from '../build-render/compiler.js';
import { letters, signatures } from './fonts.mjs';
import { named } from './images.mjs';

export const largest = 10000000;
const most = { files: 300, all: 30000000, picture: 3000000, drawing: 500000, font: 1500000 };
const source = /\.(astro|svelte|css|js|ts|json)$/;
const readable = /^(LICENSE|LICENCE|README|CHANGELOG|NOTICE)(\.(md|txt))?$/i;
const pictures = { svg: 'svg', png: 'png', jpg: 'jpg', jpeg: 'jpg', webp: 'webp' };
const hash = (...parts) => {
  const h = createHash('sha256');
  for (const p of parts) h.update(p).update('\0');
  return h.digest('hex');
};
/** What stops a theme. `author` helps the person who made it: a file, a line and what stands there. */
export function wrong(message, author) {
  return Object.assign(Error(message), { status: 422, details: { author } });
}
const lineAt = (text, at) => text.slice(0, at).split('\n').length;
const place = (file, text, at) => ({ file, line: lineAt(text, at), code: text.split('\n')[lineAt(text, at) - 1].trim().slice(0, 200) });

/** The files by their paths, without the one folder that many programs put around them. */
export function unzip(bytes) {
  if (bytes.length > largest) throw wrong('The theme is larger than 10 MB.');
  let all = 0;
  let count = 0;
  let found;
  try {
    found = unzipSync(bytes, {
      filter({ name, originalSize }) {
        if (name.endsWith('/') || /(^|\/)(__MACOSX\/|\.DS_Store$|\._)/.test(name)) return false;
        all += originalSize;
        if (++count > most.files || all > most.all) throw wrong('The theme has too many or too large files.');
        return true;
      }
    });
  } catch (e) {
    throw e.status ? e : wrong('This file is not a zip file, or it is damaged.');
  }
  const names = Object.keys(found);
  const [folder] = names[0]?.split('/') ?? [];
  const inside = !found['theme.json'] && names.every((n) => n.startsWith(folder + '/'));
  return Object.fromEntries(names.map((n) => [inside ? n.slice(folder.length + 1) : n, Buffer.from(found[n])]));
}
/** An SVG shows as a picture, where nothing in it runs. It may still not hold scripts or load anything. */
function checkDrawing(name, text) {
  const at = text.search(/<script|<foreignObject|<!ENTITY|<!DOCTYPE[^>]*\[|\son\w+\s*=|javascript:|@import|(?:href|src)\s*=\s*["']?\s*(?!["']?\s*(?:#|data:image\/))|url\(\s*["']?\s*(?!["']?\s*#)/i);
  if (!/<svg[\s>]/i.test(text)) throw wrong('The picture ' + name + ' is not an SVG drawing.');
  if (at >= 0) throw wrong('The picture ' + name + ' has a script or loads another file.', place(name, text, at));
}
async function picture(name, bytes) {
  const ext = pictures[name.split('.').pop().toLowerCase()];
  if (bytes.length > (ext === 'svg' ? most.drawing : most.picture)) throw wrong('The picture ' + name + ' is too large.');
  if (ext === 'svg') checkDrawing(name, bytes.toString());
  else {
    const { format } = await sharp(bytes, { limitInputPixels: 40000000 }).metadata().catch(() => ({}));
    if (pictures[format] !== ext) throw wrong('The picture ' + name + ' is damaged, or its name does not say what it is.');
  }
  return named('img', bytes, ext);
}
/** A picture in the code while the theme is compiled. No tool looks for a file behind it. */
const stand = (id) => 'data:image/x-theme,' + id;
const stands = /data:image\/x-theme,([a-f0-9]{16})/g;
/** Puts the addresses of the pictures into compiled code. */
export function settle(text, files) {
  const names = Object.fromEntries(Object.keys(files).map((name) => [name.slice(4, 20), name]));
  return text.replace(stands, (_, id) => '/' + names[id]);
}
/** Refuses what loads from other servers early, because here the author can still be told where it is. */
function checkCode(path, text) {
  const patterns = /url\(\s*["']?\s*(?:https?:)?\/\/|<(?:img|source|video|audio|script|link|iframe)\b[^>]*\s(?:src|srcset|href|poster)\s*=\s*["']\s*(?:https?:)?\/\/|@import\s+(?:url\()?["']?\s*(?:https?:)?\/\//i;
  const at = text.search(patterns);
  if (at < 0) return;
  const name = /^sections\/(\w+)\.astro$/.exec(path)?.[1];
  const [hit] = patterns.exec(text);
  throw wrong(
    (name ? 'The section ' + name : 'The file ' + path) + ' loads a file from another server. Themes must bring their own files.',
    place(path, text, at + hit.length - 1)
  );
}
/** Fonts as websites keep them (src/lib/website/fontset.ts), with their files by ID. */
function fontsOf({ id, fonts }, files) {
  const made = { list: [], items: {} };
  for (const use of ['headings', 'text']) {
    const font = fonts[use];
    if (!font) continue;
    made[use] = typeof font === 'string' ? font : font.name;
    if (typeof font === 'string' || made.list.some((f) => f.name === font.name)) continue;
    const weights = Map.groupBy(font.files, (f) => f.weight);
    if (weights.size > 9) throw wrong('The font ' + font.name + ' has too many files.');
    const licence = font.licence && files[font.licence]?.toString();
    if (font.licence && !licence) throw wrong('theme.json names the license ' + font.licence + ', which is not in the theme.', { file: 'theme.json' });
    const saved = [...weights].map(([weight, list]) => {
      if (list.length > 8) throw wrong('The font ' + font.name + ' has too many files.');
      const parts = list.map(({ file, letters: range }) => {
        const bytes = files[file];
        if (!bytes) throw wrong('theme.json names the font ' + file + ', which is not in the theme.', { file: 'theme.json' });
        if (!signatures[bytes.toString('hex', 0, 4)] || bytes.length > most.font) throw wrong('The font ' + file + ' is damaged or too large.');
        if (range && !letters.test(range)) throw wrong('theme.json describes the letters of ' + file + ' in a wrong way. Write them as U+0000-00FF.', { file: 'theme.json' });
        return { data: bytes.toString('base64'), ...(range ? { range } : {}) };
      });
      const key = 'theme--' + id + '--' + hash(JSON.stringify(parts)).slice(0, 12);
      made.items[key] = { parts, ...(licence ? { licence } : {}) };
      return { id: key, weight };
    });
    made.list.push({ name: font.name, kind: font.kind, files: saved });
  }
  return made;
}
/** The theme in a zip file. */
export async function open(bytes) {
  const all = unzip(bytes);
  if (!all['theme.json']) throw wrong('This zip file is not a theme. It has no theme.json.');
  return { ...(await read(all)), bytes: bytes.length };
}
/**
 * The theme in these files, by their paths: its `manifest`, the `sources` for the closed builder, the `files`
 * that websites serve, by their public names, and its `fonts`.
 */
export async function read(all) {
  const json = all['theme.json']?.toString();
  if (!json) throw wrong('The theme has no theme.json.', { file: 'theme.json' });
  let manifest;
  try {
    manifest = parseManifest(JSON.parse(json));
  } catch (e) {
    const at = /\(line (\d+)/.exec(e.message)?.[1];
    throw wrong(e instanceof SyntaxError ? 'theme.json has a typing mistake.' : e.message, { file: 'theme.json', ...(at ? { line: Number(at) } : {}), code: e.message.slice(0, 200) });
  }
  const assets = {};
  const files = {};
  const sources = {};
  let preview;
  for (const [path, content] of Object.entries(all)) {
    const ext = path.split('.').pop().toLowerCase();
    if (path === 'theme.json' || readable.test(path)) continue;
    if (/^preview\.(png|jpe?g|webp)$/i.test(path)) {
      await picture(path, content);
      const small = await sharp(content, { limitInputPixels: 40000000 }).resize({ width: 640, height: 400, fit: 'cover', position: 'top' }).webp({ quality: 80 }).toBuffer();
      preview = 'data:image/webp;base64,' + small.toString('base64');
    } else if (path.startsWith('assets/')) {
      if (Object.hasOwn(pictures, ext)) {
        const name = await picture(path, content);
        assets[path] = name.slice(4, 20);
        files[name] = content.toString('base64');
      } else if (!Object.values(signatures).includes(ext) && ext !== 'txt') throw wrong('A theme cannot have the file "' + path.slice(0, 200) + '".');
    } else if (source.test(path)) sources[path] = content.toString();
    else throw wrong('A theme cannot have the file "' + path.slice(0, 200) + '".');
  }
  for (const [path, text] of Object.entries(sources)) {
    checkCode(path, text);
    sources[path] = text.replace(/theme:([\w./-]+)/g, (word, name, at) => {
      if (Object.hasOwn(assets, name)) return stand(assets[name]);
      if (!name.startsWith('assets/')) return word;
      throw wrong('The theme uses the picture ' + name + ', which is not in it.', place(path, text, at));
    });
  }
  const drawn = Object.keys(sources).flatMap((p) => /^sections\/(\w+)\.astro$/.exec(p)?.[1] ?? []);
  for (const name of Object.keys(manifest.sections))
    if (!drawn.includes(name)) throw wrong('theme.json has the section ' + name + ', but there is no sections/' + name + '.astro.', { file: 'theme.json' });
  for (const name of drawn)
    if (!Object.hasOwn(manifest.sections, name)) throw wrong('theme.json does not mention the section ' + name + '.', { file: 'sections/' + name + '.astro' });
  const fonts = fontsOf(manifest, all);
  const digest = hash(json, ...Object.keys(all).sort().flatMap((p) => [p, all[p]]));
  return { manifest, sources, files, fonts, preview, digest, bytes: Object.values(all).reduce((n, f) => n + f.length, 0) };
}
/** Where the author finds a mistake that the builder reported. */
export function pointed(message, sources) {
  const [, file, line] = /((?:[\w-]+\/)*[\w-]+\.(?:astro|svelte|css|js|ts|json))(?::(\d+))?/.exec(message) ?? [];
  const text = file && sources[file];
  if (!text) return undefined;
  return { file, ...(line ? { line: Number(line), code: text.split('\n')[line - 1]?.trim().slice(0, 200) } : {}) };
}
