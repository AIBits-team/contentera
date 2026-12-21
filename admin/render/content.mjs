import sharp from 'sharp';
import { createHash } from 'node:crypto';
export const keyOf = (value) => createHash('sha256').update(JSON.stringify(value)).digest('hex');
export class ByteCache {
  entries = new Map();
  bytes = 0;
  constructor(limit) {
    this.limit = limit;
  }
  get(key) {
    return this.entries.get(key);
  }
  set(key, value) {
    const n = Buffer.byteLength(value);
    if (n > this.limit || this.entries.has(key)) return;
    while (this.bytes + n > this.limit) {
      const first = this.entries.keys().next().value;
      this.bytes -= Buffer.byteLength(this.entries.get(first));
      this.entries.delete(first);
    }
    this.entries.set(key, value);
    this.bytes += n;
  }
}
const optimized = new ByteCache(12000000);
export async function optimize(src) {
  const key = keyOf(src);
  if (optimized.get(key)) return optimized.get(key);
  const raw = Buffer.from(src.split(',')[1], 'base64');
  const image = sharp(raw, { limitInputPixels: 40000000 });
  const meta = await image.metadata();
  if (meta.pages > 1) return src;
  const bytes = await image
    .rotate()
    .resize({ width: 1920, height: 1920, fit: 'inside', withoutEnlargement: true })
    .webp({ quality: 82 })
    .toBuffer();
  const result = bytes.length < raw.length ? 'data:image/webp;base64,' + bytes.toString('base64') : src;
  optimized.set(key, result);
  return result;
}
export async function loadFeeds(tree, get) {
  const tables = Object.create(null);
  let size = 0;
  for (const page of tree.pages)
    for (const binding of page.bindings) {
      const key = JSON.stringify(binding);
      if (tables[key]) continue;
      const [source, title, body, category, match] = binding;
      if (
        !source ||
        !title ||
        /^(studio_sites|studio_media)$/i.test(source) ||
        Object.keys(tables).length >= 24
      )
        throw Error('Check CMS bindings.');
      const params = new URLSearchParams({
        limit: '100',
        sort: '-created_at',
        fields: [...new Set([title, body, category].filter(Boolean))].join(',')
      });
      if (category && match) params.set('filter', JSON.stringify({ [category]: { _eq: match } }));
      const rows = await get('/items/' + source + '?' + params);
      const field = (r, k, n) =>
        k && Object.hasOwn(r, k) && ['number', 'boolean', 'string'].includes(typeof r[k])
          ? String(r[k]).slice(0, n)
          : '';
      tables[key] = rows.slice(0, 100).map((r) => ({
        title: field(r, title, 320),
        body: field(r, body, 12000),
        category: field(r, category, 320)
      }));
      size += Buffer.byteLength(JSON.stringify(tables[key]));
      if (size > 4000000) throw Error('Feed snapshot too large.');
    }
  return tables;
}
export function refresher(build, ttl = 60000) {
  const snapshots = new WeakMap();
  return async function refresh(release, path) {
    let pages = snapshots.get(release);
    if (!pages) {
      pages = new Map();
      snapshots.set(release, pages);
    }
    let entry = pages.get(path);
    if (!entry || entry.expires <= Date.now()) {
      entry = { expires: Infinity };
      pages.set(path, entry);
      entry.pending = Promise.resolve()
        .then(() => build(release.document, path))
        .then((result) => result.files[path])
        .catch(() => null)
        .finally(() => {
          entry.expires = Date.now() + ttl;
        });
    }
    return entry.pending;
  };
}
