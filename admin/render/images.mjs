import sharp from 'sharp';
import { createHash } from 'node:crypto';
import { ByteCache, keyOf } from './content.mjs';
// Phones, tablets and desktops each download a file close to the size they show.
const widths = [480, 960, 1440];
const largest = 1920;
const cache = new ByteCache(96000000);
const kinds = { webp: 'webp', png: 'png', jpeg: 'jpg' };
export const types = {
  webp: 'image/webp',
  png: 'image/png',
  jpg: 'image/jpeg',
  svg: 'image/svg+xml',
  woff2: 'font/woff2',
  woff: 'font/woff',
  ttf: 'font/ttf',
  otf: 'font/otf',
  js: 'text/javascript; charset=utf-8',
  css: 'text/css; charset=utf-8',
  html: 'text/html; charset=utf-8',
  webmanifest: 'application/manifest+json',
  txt: 'text/plain; charset=utf-8'
};
/** File names for release assets. The digest changes with the content, so browsers can keep a file forever. */
export const assetName = /^(?:(?:font|img|icon|site)-[a-f0-9]{16}\.(?:woff2?|ttf|otf|webp|png|jpg|svg|js|css)|box-[a-f0-9]{16}\.html|font-licenses\.txt)$/;
const used = /\/((?:img|icon|site|box)-[a-f0-9]{16}\.(?:webp|png|jpg|svg|js|css|html))/g;
export function named(prefix, bytes, ext) {
  return prefix + '-' + createHash('sha256').update(bytes).digest('hex').slice(0, 16) + '.' + ext;
}
/** Keeps what `make` returns for a picture, by `kind`. */
export async function cached(kind, src, make) {
  const key = keyOf([kind, src]);
  const known = cache.get(key);
  if (known) return JSON.parse(known);
  const result = await make(sharp(Buffer.from(src.split(',')[1], 'base64'), { limitInputPixels: 40000000 }));
  cache.set(key, JSON.stringify(result));
  return result;
}
/**
 * Turn a library picture into files of several sizes with the attributes that let a browser choose one. A website
 * can have thousands of entries with pictures, so those get fewer and lighter files with `many`.
 */
export function responsive(src, many = false) {
  const top = many ? 1280 : largest;
  const less = many ? [480] : widths;
  return cached(many ? 'many' : 'responsive', src, async (image) => {
    const raw = Buffer.from(src.split(',')[1], 'base64');
    const original = () => {
      const name = named('img', raw, kinds[src.slice(11, src.indexOf(';'))]);
      return { src: '/' + name, files: { [name]: raw.toString('base64') } };
    };
    // Animated pictures would lose their motion.
    if ((await image.metadata()).pages > 1) return original();
    const size = (n) =>
      image
        .clone()
        .rotate()
        .resize({ width: n, height: n === top ? top : undefined, fit: 'inside', withoutEnlargement: true })
        .webp({ quality: many ? 74 : 80 })
        .toBuffer({ resolveWithObject: true });
    const full = await size(top);
    if (full.data.length >= raw.length && full.info.width <= widths[0]) return original();
    const steps = await Promise.all(less.filter((n) => n < full.info.width * 0.85).map(size));
    const files = {};
    const set = [...steps, full].map(({ data, info }) => {
      const name = named('img', data, 'webp');
      files[name] = data.toString('base64');
      return '/' + name + ' ' + info.width + 'w';
    });
    return {
      src: set.at(-1).split(' ')[0],
      ...(set.length > 1 ? { srcset: set.join(', ') } : {}),
      files
    };
  });
}
/** A 1200 by 630 picture for links shared in social apps, which rarely accept WebP. */
export function social(src) {
  return cached('social', src, async (image) => {
    const data = await image
      .rotate()
      .resize({ width: 1200, height: 630, fit: 'cover', position: 'attention' })
      .flatten({ background: '#ffffff' })
      .jpeg({ quality: 82 })
      .toBuffer();
    const name = named('img', data, 'jpg');
    return { src: '/' + name, files: { [name]: data.toString('base64') } };
  });
}
/** A square browser tab icon. */
export function icon(src) {
  return cached('icon', src, async (image) => {
    const data = await image
      .rotate()
      .resize({ width: 192, height: 192, fit: 'contain', background: '#00000000' })
      .png()
      .toBuffer();
    const name = named('icon', data, 'png');
    return { src: '/' + name, files: { [name]: data.toString('base64') } };
  });
}
/** Keep only the files that the given pages refer to. */
export function pick(pages, files) {
  const names = new Set(pages.flatMap((html) => [...html.matchAll(used)].map((m) => m[1])));
  return Object.fromEntries([...names].sort().flatMap((n) => (files[n] ? [[n, files[n]]] : [])));
}
/** Files that Studio needs to show a page in its sandboxed preview: one size of each picture, the fonts and the CSS. */
export function previewAssets(pages, assets) {
  const seen = (texts) =>
    texts.flatMap((text) =>
      [...text.matchAll(/(?:\ssrc="|url\(['"]?|rel="stylesheet" href=")\/((?:font|img|site)-[a-f0-9]{16}\.(?!js\b)\w+)/g)].map((m) => m[1])
    );
  const names = seen(pages);
  const styles = names.filter((n) => n.endsWith('.css') && assets[n]).map((n) => Buffer.from(assets[n], 'base64').toString());
  const wanted = new Set([...names, ...seen(styles)]);
  return Object.fromEntries(Object.entries(assets).filter(([name]) => wanted.has(name)));
}
