/** Reads the entries of content pages for Studio and for the checks before publishing. */
import { api, ApiError, describeError, type ContenteraClient } from '../api';
import { guest } from './delivery';
import { contentPages, fieldsFor, fill, most, sorting, toEntry, withLists, type Entries, type Entry, type Stock } from './entries';
import type { Site, WebPage } from './site';

type Client = Pick<ContenteraClient, 'listItems'>;
/** People who sign in can read drafts too. A website shows only what is published. */
async function published(source: string) {
  const { collections } = await api.getSchema();
  return collections.find((c) => c.name === source)?.workflow === 'draft_publish' ? { status: { _eq: 'published' } } : {};
}
async function rows(client: Client, e: Entries, fields: string[], end: number, filter: object = {}) {
  const found: Record<string, unknown>[] = [];
  while (found.length < end) {
    const limit = Math.min(1000, end - found.length);
    const { data } = await client.listItems(e.source, {
      fields: [...new Set(['id', 'created_at', 'updated_at', ...fields])],
      sort: sorting(e),
      limit,
      offset: found.length,
      totalCount: false,
      filter: filter as never
    });
    found.push(...data);
    if (data.length < limit) break;
  }
  return found;
}
/** What a list and the addresses need. Texts can hold pictures, so they stay on the server. */
const brief = (e: Entries) => [e.slug, e.title, e.summary, e.topic].filter((v): v is string => !!v && v !== e.cover);
export const briefKey = (e: Entries) => JSON.stringify([e.source, brief(e), sorting(e)]);
/** The entries of one content page, without their texts and pictures. One more than a website can show, to tell. */
export async function loadBrief(page: WebPage, asVisitor = false): Promise<Entry[]> {
  const e = page.entries!;
  const read = async (client: Client, filter?: object) => rows(client, e, brief(e), most + 1, filter);
  // Before visitors may read a collection, Studio shows what they will get.
  const found = await read(guest).catch(async (error) => {
    if (asVisitor || !(error instanceof ApiError && [401, 403].includes(error.status))) throw error;
    return read(api, await published(e.source));
  });
  return found.map((r) => toEntry(r, page));
}

/** The entries that Studio shows on the canvas. */
export class Shelf {
  stock = $state.raw<Stock>({});
  failed = $state.raw<Record<string, string>>({});
  /** Entries with their texts and pictures, by content page and ID. */
  private whole = $state.raw<Record<string, Record<string, Entry>>>({});
  /** The entry that each content page is shown with. */
  chosen = $state<Record<string, string>>({});
  private known: Record<string, string> = {};
  private asked: Record<string, boolean> = {};

  /** Loads what changed. `again` reads everything once more, because entries change in another window. */
  load(site: Site, again = false) {
    for (const page of contentPages(site)) {
      const key = briefKey(page.entries!);
      if (!again && this.known[page.id] === key) continue;
      this.known[page.id] = key;
      void loadBrief(page).then(
        (list) => {
          if (this.known[page.id] !== key) return;
          this.stock = { ...this.stock, [page.id]: list };
          this.failed = { ...this.failed, [page.id]: '' };
          if (again) this.asked = {};
        },
        (e) => {
          if (this.known[page.id] !== key) return;
          delete this.known[page.id];
          this.failed = { ...this.failed, [page.id]: describeError(e) };
        }
      );
    }
  }
  /** The first entries are on the list, and one is on the page. */
  detail(site: Site) {
    for (const page of contentPages(site)) {
      const list = this.stock[page.id];
      if (!list?.length) continue;
      const now = this.entry(page)!;
      const wanted = [now, ...list.slice(0, 12).filter((e) => e !== now)].map((e) => e.id);
      const fields = fieldsFor(page);
      const key = JSON.stringify([page.id, page.entries!.source, fields, wanted]);
      if (this.asked[key]) continue;
      this.asked[key] = true;
      void rows(api, page.entries!, fields, wanted.length, { id: { _in: wanted } }).then(
        (found) => {
          const made = Object.fromEntries(found.map((r) => [String(r.id), toEntry(r, page)]));
          this.whole = { ...this.whole, [page.id]: { ...this.whole[page.id], ...made } };
        },
        () => delete this.asked[key]
      );
    }
  }
  entry(page: WebPage) {
    const list = this.stock[page.id];
    return list?.find((e) => e.id === this.chosen[page.id]) ?? list?.[0];
  }
  step(page: WebPage, by: number) {
    const list = this.stock[page.id] ?? [];
    if (!list.length) return;
    const at = list.indexOf(this.entry(page)!);
    this.chosen[page.id] = list[(at + by + list.length) % list.length].id;
  }
  /** A page as visitors see it, with the parts of a document in their places. */
  show(site: Site, page: WebPage): WebPage {
    if (page.entries) {
      const entry = this.entry(page);
      return entry ? fill(page, this.whole[page.id]?.[entry.id] ?? entry, true) : page;
    }
    const stock = Object.fromEntries(
      Object.entries(this.stock).map(([id, list]) => [id, list.map((e) => this.whole[id]?.[e.id] ?? e)])
    );
    return withLists(site, page, stock);
  }
}
