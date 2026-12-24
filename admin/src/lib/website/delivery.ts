import type { Options } from './catalog';
import { ApiError, createClient, baseUrl, mockFetch, isMock } from '../api';
import { imageSource } from '../studio/content';
import { library } from '../studio/media';
import { answerRow, type FormSpec } from './form';
import { fontLibrary } from './fontset';
import { collection, parseSite } from './site';
import { isRich, plainWords } from './richtext';

// Never borrow an editor's bearer token when rendering public data.
export const guest = createClient({
  baseUrl: isMock ? 'http://mock.contentera.invalid' : baseUrl,
  fetch: mockFetch ?? ((input, init) => fetch(input, { ...init, credentials: 'omit', cache: 'no-store' }))
});
export async function publishedSite(id: string) {
  if (!/^[a-z0-9_-]+$/i.test(id)) throw new Error('Invalid site');
  const item = await guest.getItem(collection, id);
  if (item.status !== 'published') throw new Error('Not published');
  return parseSite(item.document);
}
export async function articles() {
  const { data } = await guest.listItems('articles', {
    limit: 3,
    sort: ['-created_at'],
    fields: ['title', 'summary'],
    totalCount: false
  });
  return data.map((row) => ({
    title: String(row.title ?? ''),
    summary: String(row.summary ?? '').slice(0, 320)
  }));
}
export async function picture(id: string): Promise<{ src: string; alt: string; srcset?: string }> {
  // An entry can hold its own picture.
  if (imageSource(id)) return { src: id, alt: '' };
  const item = await guest.getItem(library, id);
  if (!imageSource(item.picture)) throw new Error('Image unavailable');
  return { src: item.picture, alt: String(item.alt ?? '') };
}
export const fontItem = (id: string) => guest.getItem(fontLibrary, id);

export async function records(o: Options, offset: number, query: string, category: string) {
  const { source = 'articles', titleField = 'title', bodyField = 'summary', filterField, limit = 6 } = o;
  const fields = [...new Set([titleField, bodyField, filterField].filter((x): x is string => !!x))];
  if (!source || !titleField) throw Error('Choose a collection and title.');
  const filter: Record<string, unknown> = {};
  if (query) filter[titleField] = { _contains: query };
  if (category && filterField) {
    if (query && filterField === titleField && !category.includes(query)) return { more: false, items: [] };
    filter[filterField] = { _eq: category };
  }
  const { data } = await guest.listItems(source, {
    fields,
    sort: ['-created_at'],
    limit: limit + 1,
    offset,
    filter,
    totalCount: false
  });
  return {
    more: data.length > limit,
    items: data.slice(0, limit).map((r) => ({
      title: String(r[titleField] ?? ''),
      body: (isRich(r[bodyField]) ? plainWords(r[bodyField]) : String(r[bodyField] ?? '')).slice(0, 12000),
      category: filterField ? String(r[filterField] ?? '') : ''
    }))
  };
}
/** Published websites send answers to the website service. Pages shown by the admin app keep them here. */
export const formPost: (id: string) => string = () => '';
export const formLang = () => 'en';
export async function submitAnswers(spec: FormSpec, values: Record<string, string>) {
  if (!spec.source || [collection, library, fontLibrary].includes(spec.source)) throw Error('Choose where answers go.');
  await guest.createItem(spec.source, answerRow(spec, values));
}

/** Whether a visitor may read these fields. A missing item or collection answers 'missing'. */
export async function visitorAccess(
  source: string,
  fields: string[],
  id?: string
): Promise<'open' | 'private' | 'missing'> {
  try {
    if (id) await guest.getItem(source, id);
    else await guest.listItems(source, { fields, limit: 1, sort: ['-created_at'], totalCount: false });
    return 'open';
  } catch (e) {
    if (e instanceof ApiError && [401, 403].includes(e.status)) return 'private';
    if (e instanceof ApiError && [400, 404, 422].includes(e.status)) return 'missing';
    throw e;
  }
}
