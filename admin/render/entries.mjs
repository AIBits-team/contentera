import { contentPages, fieldsFor, most, shotsOf, sorting, survey, toEntry } from '../build-render/compiler.js';
import { responsive } from './images.mjs';
import { keyOf } from './content.mjs';

/** A sample is enough to look at a design. */
const some = 24;
/** Texts can hold pictures, so the rows come in small parts. */
const part = 50;
const libraryId = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const picture = /^data:image\/(webp|png|jpeg);base64,[a-zA-Z0-9+/]+=*$/;
/** The most bytes of pictures and fonts on one website, as base64. */
export const heaviest = 128000000;

/**
 * Reads the entries of every content page as a visitor may see them. Pictures inside them become files right
 * away, so only the finished sizes stay in memory. `images` has the pictures by the ID that a page knows.
 */
export async function loadEntries(site, get, fail, few = false) {
  const stock = Object.create(null);
  const images = Object.create(null);
  const files = Object.create(null);
  let size = 0;
  const keep = async (src) => {
    const { files: made, ...shot } = await responsive(src, true);
    for (const [name, data] of Object.entries(made)) {
      if (files[name]) continue;
      files[name] = data;
      size += data.length;
    }
    if (size > heaviest) fail(422, 'The pictures of the entries exceed 96 MB. Use fewer or smaller ones, or leave entries out.');
    return shot;
  };
  for (const page of contentPages(site)) {
    const e = page.entries;
    const pictured = [e.cover, ...page.blocks.map((b) => b.fields?.image?.field)].filter(Boolean);
    const list = (stock[page.id] = []);
    const fields = [...new Set(['id', 'created_at', 'updated_at', ...fieldsFor(page)])].join(',');
    const end = few ? some : most + 1;
    for (let offset = 0; offset < end; offset += part) {
      const limit = Math.min(part, end - offset);
      const rows = await get(
        '/items/' + e.source + '?' + new URLSearchParams({ limit, offset, sort: sorting(e).join(','), fields })
      );
      const shots = new Map();
      const wanted = new Set(rows.flatMap((r) => shotsOf(r, e).map((s) => s.src)).filter((src) => picture.test(src)));
      await Promise.all([...wanted].map(async (src) => shots.set(src, await keep(src))));
      const library = new Set(
        rows.flatMap((r) => pictured.map((f) => String(r[f] ?? ''))).filter((id) => libraryId.test(id) && !images[id])
      );
      const lost = new Set();
      await Promise.all(
        [...library].map(async (id) => {
          let item;
          try {
            item = await get('/items/studio_media/' + id);
          } catch (error) {
            // The picture was deleted from the library. Any other reason is worth knowing.
            if (error.answer !== 404) throw error;
          }
          if (item && picture.test(item.picture)) images[id] = { ...(await keep(item.picture)), alt: String(item.alt ?? '') };
          else lost.add(id);
        })
      );
      for (const row of rows) {
        for (const f of pictured) if (lost.has(row[f])) row[f] = '';
        list.push(
          toEntry(row, page, site.seo?.lang, {
            file: (src) => shots.get(src),
            cover(src, alt) {
              const shot = shots.get(src);
              if (!shot) return '';
              const id = 'entry-' + keyOf([shot.src, alt]).slice(0, 24);
              images[id] = { ...shot, alt };
              return id;
            }
          })
        );
      }
      if (rows.length < limit) break;
    }
    if (!few && list.length > most)
      fail(422, 'The collection ' + e.source + ' has more than ' + most.toLocaleString('en') + ' public entries. A website can show up to that many.');
  }
  const { clashes } = survey(site, stock);
  if (clashes.length && !few)
    fail(
      422,
      clashes.length === 1 ? 'Two pages have the address ' + clashes[0].path + '. Change one of them.' : clashes.length + ' addresses are used twice, such as ' + clashes[0].path + '. Change them first.',
      { clash: { ...clashes[0], more: clashes.length - 1 } }
    );
  // A sample shows the first of them.
  for (const { entries, fixed } of clashes)
    for (const id of Object.keys(stock)) stock[id] = stock[id].filter((e) => !entries.includes(e) || (!fixed && e === entries[0]));
  return { stock, images, files };
}
