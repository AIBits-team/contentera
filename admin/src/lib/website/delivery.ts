import { createClient, baseUrl, mockFetch, isMock } from '../api';
import { imageSource } from '../studio/content';
import { library } from '../studio/media';
import { collection, parseSite } from './site';

// Never borrow an editor's bearer token when rendering public data.
const guest = createClient({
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
  return data.map((row) => ({ title: String(row.title ?? ''), summary: String(row.summary ?? '').slice(0, 320) }));
}
export async function picture(id: string) {
  const item = await guest.getItem(library, id);
  if (!imageSource(item.picture)) throw new Error('Image unavailable');
  return { src: item.picture, alt: String(item.alt ?? '') };
}
