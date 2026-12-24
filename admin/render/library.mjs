import { createHash } from 'node:crypto';
import { gunzipSync } from 'node:zlib';
import { ByteCache } from './content.mjs';
// Free fonts come from the Fontsource packages on npm, the same source as the fonts in the build.
const registry = 'https://registry.npmjs.org/';
const cache = new ByteCache(32000000);
const subsets = ['latin', 'latin-ext', 'vietnamese'];
/** The thicknesses people can choose from. A font with one flexible file has them all. */
const weights = [300, 400, 500, 600, 700, 800];
const kinds = { serif: 'serif', handwriting: 'cursive', monospace: 'monospace' };
export const packageOf = (id, variable) => (variable ? '@fontsource-variable/' : '@fontsource/') + id;
function fail(status, message) {
  throw Object.assign(Error(message), { status });
}
async function download(url, limit) {
  let r;
  try {
    r = await fetch(url, { redirect: 'error', signal: AbortSignal.timeout(20000) });
  } catch {
    fail(502, 'The font library did not answer. Check the internet connection of your server and try again.');
  }
  if (r.status === 404) fail(404, 'This font is not in the library any more.');
  if (!r.ok) fail(502, 'The font library did not answer (' + r.status + '). Try again later.');
  const chunks = [];
  let size = 0;
  for await (const chunk of r.body) {
    size += chunk.length;
    if (size > limit) fail(422, 'This font is too large to add.');
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}
/** Files of an npm package: a gzipped tar archive with short names. */
export function unpack(archive) {
  const tar = gunzipSync(archive, { maxOutputLength: 80000000 });
  const files = new Map();
  for (let at = 0; at + 512 <= tar.length && tar[at]; ) {
    const text = (from, length) => tar.toString('utf8', at + from, at + from + length).replace(/\0.*$/s, '');
    const size = parseInt(text(124, 12), 8);
    if (!Number.isSafeInteger(size)) throw Error('Unreadable archive.');
    const type = text(156, 1);
    if (type === '' || type === '0')
      files.set((text(345, 155) + '/' + text(0, 100)).replace(/^\/?package\//, ''), tar.subarray(at + 512, at + 512 + size));
    at += 512 + Math.ceil(size / 512) * 512;
  }
  return files;
}
/** One font of the library: its files per thickness, each split by letters as the source ships it. */
export function describe(files, id, variable) {
  const json = (name) => JSON.parse((files.get(name) ?? fail(422, 'This font has no usable files.')).toString());
  const about = json('metadata.json');
  const ranges = json('unicode.json');
  const steps = variable
    ? [['wght', Math.min(...about.weights) + ' ' + Math.max(...about.weights)]]
    : weights.filter((w) => about.weights.includes(w)).map((w) => [String(w), String(w)]);
  // A font with a single unusual thickness still works.
  if (!steps.length) steps.push([String(about.weights[0]), String(about.weights[0])]);
  const found = steps.map(([step, weight]) => ({
    weight,
    parts: subsets.flatMap((subset) => {
      const file = files.get('files/' + id + '-' + subset + '-' + step + '-normal.woff2');
      return file ? [{ range: ranges[subset], data: file.toString('base64') }] : [];
    })
  }));
  if (!found.every((f) => f.parts.length)) fail(422, 'This font has no usable files.');
  return {
    name: about.family,
    kind: kinds[about.category] ?? 'sans-serif',
    vietnamese: files.has('files/' + id + '-vietnamese-' + steps[0][0] + '-normal.woff2'),
    licence: (files.get('LICENSE') ?? '').toString().slice(0, 12000),
    files: found
  };
}
export async function libraryFont({ font, variable } = {}) {
  if (typeof font !== 'string' || !/^[a-z0-9-]{1,40}$/.test(font)) fail(400, 'Choose a font from the library.');
  const name = packageOf(font, variable === true);
  const known = cache.get(name);
  if (known) return JSON.parse(known);
  const { dist } = JSON.parse((await download(registry + name + '/latest', 2000000)).toString());
  if (!dist?.tarball?.startsWith(registry + name + '/-/')) fail(422, 'This font has no usable files.');
  const archive = await download(dist.tarball, 24000000);
  const digest = 'sha512-' + createHash('sha512').update(archive).digest('base64');
  if (!dist.integrity?.split(' ').includes(digest)) fail(422, 'The font files are damaged. Try again.');
  const result = describe(unpack(archive), font, variable === true);
  cache.set(name, JSON.stringify(result));
  return result;
}
