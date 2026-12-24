/** Content pages: one design for every entry of a collection, with lists, categories and an RSS feed. */
import { remove, row } from './grid';
import { isRich, picturesIn, plainWords, richHtml, type Shot } from './richtext';
import type { Block, Site, WebPage } from './site';

/** The setup of a content page. Its path ends with a word that stands for the address of each entry. */
export type Entries = {
  source: string;
  /** Names of fields in the collection. */
  slug: string;
  title: string;
  summary?: string;
  cover?: string;
  topic?: string;
  order: 'newest' | 'title';
  /** The page that lists all entries, and how many stand on each page of it. */
  list?: string;
  per: number;
  /** A list for each category. */
  topics?: true;
  feed?: true;
  /** Entries that get no page, by their IDs. */
  without?: string[];
};
/** Text or a picture that comes from the entry. Without a field the place stays empty. */
export type Bound = { field: string; other?: string };
export const parts = ['heading', 'text', 'image'] as const;
export type Fields = Partial<Record<(typeof parts)[number], Bound>>;
/** One entry of a collection, with only the values that the website shows. */
export type Entry = {
  id: string;
  at: string;
  edited: string;
  slug: string;
  title: string;
  summary: string;
  topic: string;
  /** A library picture or one that `Shots` knows. */
  cover: string;
  words: Record<string, string>;
  html: Record<string, string>;
};
/** What an entry list shows. Not saved. */
export type Listing = {
  items: { title: string; text: string; href: string; image: string }[];
  topics: { label: string; href: string; current: boolean }[];
  /** The addresses of the pages of this list. */
  pages: string[];
  at: number;
  /** The page with all entries, for a short list on another page. */
  all?: { label: string; href: string };
  name: string;
};
/** The most entries of one website that get a page. */
export const most = 2000;
export const hidden = ['studio_sites', 'studio_media', 'studio_fonts'];

function check(ok: unknown, message: string): asserts ok {
  if (!ok) throw Error(message);
}
const word = /^[a-z][a-z0-9_]{0,63}$/i;
function field(value: unknown, needed = false) {
  if (!needed && (value === undefined || value === '')) return undefined;
  check(typeof value === 'string' && word.test(value), 'Choose a field for the content pages.');
  return value;
}
const object = (raw: unknown, message: string) => {
  check(raw && typeof raw === 'object' && !Array.isArray(raw), message);
  return raw as Record<string, unknown>;
};
export function parseEntries(raw: unknown): Entries | undefined {
  if (raw === undefined) return;
  const d = object(raw, 'Invalid content pages.');
  check(
    typeof d.source === 'string' && word.test(d.source) && !hidden.includes(d.source),
    'Choose a collection for the content pages.'
  );
  check(
    Number.isInteger(d.per) && (d.per as number) >= 1 && (d.per as number) <= 48,
    'Show 1 to 48 entries on each page of the list.'
  );
  const summary = field(d.summary);
  const cover = field(d.cover);
  const topic = field(d.topic);
  const without = Array.isArray(d.without)
    ? [...new Set(d.without.filter((v): v is string => typeof v === 'string' && /^[a-z0-9_-]{1,80}$/i.test(v)))]
    : [];
  check(without.length <= 500, 'Too many entries are left out.');
  return {
    source: d.source,
    slug: field(d.slug, true)!,
    title: field(d.title, true)!,
    ...(summary ? { summary } : {}),
    ...(cover ? { cover } : {}),
    ...(topic ? { topic } : {}),
    order: d.order === 'title' ? 'title' : 'newest',
    ...(typeof d.list === 'string' ? { list: d.list } : {}),
    per: d.per as number,
    ...(d.topics === true && topic ? { topics: true } : {}),
    ...(d.feed === true ? { feed: true } : {}),
    ...(without.length ? { without } : {})
  };
}
export function parseFields(raw: unknown): Fields | undefined {
  if (raw === undefined) return;
  const d = object(raw, 'Invalid field.');
  const found: Fields = {};
  for (const part of parts) {
    if (d[part] === undefined) continue;
    const { field, other } = object(d[part], 'Invalid field.');
    check(typeof field === 'string' && (!field || word.test(field)), 'Choose a field of the entry.');
    check(other === undefined || (typeof other === 'string' && other.length <= 2000), 'Use up to 2,000 characters.');
    found[part] = { field, ...(field && other ? { other } : {}) };
  }
  return Object.keys(found).length ? found : undefined;
}

/** Turns words into a part of an address: "Đà Nẵng, by night" becomes da-nang-by-night. */
export const slugOf = (text: string) =>
  text
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replace(/đ/g, 'd')
    .replace(/ß/g, 'ss')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '')
    .slice(0, 90)
    .replace(/-$/, '');
/** The part of the address that all entries share, such as /stories. Empty for entries right after the domain. */
export const baseOf = (page: Pick<WebPage, 'path'>) => page.path.slice(0, page.path.lastIndexOf('/'));
const join = (base: string, ...more: (string | number)[]) => [base === '/' ? '' : base, ...more].join('/');
export const feedOf = (page: WebPage) => baseOf(page) + '/rss.xml';
export const contentPages = (site: Pick<Site, 'pages'>) => site.pages.filter((p) => p.entries);

/** The fields that a content page reads. */
export function fieldsFor(page: WebPage) {
  const e = page.entries!;
  return [
    ...new Set(
      [e.slug, e.title, e.summary, e.cover, e.topic, ...page.blocks.flatMap((b) => parts.map((k) => b.fields?.[k]?.field))].filter(
        (v): v is string => !!v
      )
    )
  ];
}
/** The sorting of the CMS. Entries of the same moment keep one order, so no page of them is read twice. */
export const sorting = (e: Entries) => [e.order === 'title' ? e.title : '-created_at', 'id'];

/** A picture of the media library stands in a field by its ID. */
const libraryId = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const text = (value: unknown) => (['string', 'number', 'boolean'].includes(typeof value) ? String(value) : '');
function shown(value: unknown, lang: string) {
  const words = text(value);
  if (!/^\d{4}-\d\d-\d\dT\d\d:\d\d/.test(words) || !Number.isFinite(Date.parse(words))) return words;
  return new Intl.DateTimeFormat(lang, { dateStyle: 'long', timeZone: 'UTC' }).format(new Date(words));
}
/** Where pictures inside entries are: `file` for one in a text, `cover` for the name of a cover picture. */
export type Shots = { file: (src: string) => Shot | undefined; cover: (src: string, alt: string) => string };
const inPage: Shots = { file: (src) => ({ src }), cover: (src) => src };
/** The pictures of an entry that are stored in it. The cover is the first one with `cover`. */
export function shotsOf(raw: Record<string, unknown>, e: Entries) {
  const own = e.cover ? text(raw[e.cover]) : '';
  return [
    ...(own.startsWith('data:image/') ? [{ src: own, alt: '', cover: true }] : []),
    ...Object.values(raw).flatMap((v) => (isRich(v) ? picturesIn(v) : []))
  ];
}
export function toEntry(raw: Record<string, unknown>, page: WebPage, lang = 'en', shots = inPage): Entry {
  const e = page.entries!;
  const words: Entry['words'] = {};
  const html: Entry['html'] = {};
  for (const name of fieldsFor(page)) {
    const value = raw[name];
    if (isRich(value)) {
      html[name] = richHtml(value, shots.file);
      words[name] = plainWords(value);
    } else words[name] = shown(value, lang);
  }
  const id = text(raw.id);
  const title = words[e.title].trim().slice(0, 240) || slugOf(words[e.slug]) || id;
  const own = e.cover ? text(raw[e.cover]) : '';
  const inside = shotsOf(raw, e).find((s) => s.cover);
  return {
    id,
    at: text(raw.created_at),
    edited: text(raw.updated_at),
    slug: slugOf(text(raw[e.slug])) || slugOf(title) || slugOf(id),
    title,
    summary: (e.summary ? words[e.summary] : '').trim(),
    topic: (e.topic ? words[e.topic] : '').trim().slice(0, 80),
    cover: inside ? shots.cover(inside.src, inside.alt) : libraryId.test(own) ? own : '',
    words,
    html
  };
}

/** The entries of each content page, by the ID of that page. */
export type Stock = Record<string, Entry[]>;
export const used = (page: WebPage, stock: Stock) =>
  (stock[page.id] ?? []).filter((e) => !page.entries!.without?.includes(e.id));
function topicsOf(page: WebPage, entries: Entry[]) {
  const found = new Map<string, { label: string; entries: Entry[] }>();
  if (page.entries!.topics)
    for (const e of entries) {
      const key = slugOf(e.topic);
      if (!key) continue;
      if (!found.has(key)) found.set(key, { label: e.topic, entries: [] });
      found.get(key)!.entries.push(e);
    }
  return [...found].sort(([, a], [, b]) => a.label.localeCompare(b.label));
}
/** The addresses of one list, a page for each `per` entries. */
const numbered = (path: string, count: number, per: number) =>
  Array.from({ length: Math.max(1, Math.ceil(count / per)) }, (_, i) => (i ? join(path, 'page', i + 1) : path));
/** Every list of a content page: all entries first, then one for each category. */
function listsOf(site: Pick<Site, 'pages'>, page: WebPage, stock: Stock) {
  const { list, per, topic } = page.entries!;
  const home = site.pages.find((p) => p.id === list);
  if (!home) return [];
  const entries = used(page, stock);
  const all = { key: '', label: home.name, entries, pages: numbered(home.path, entries.length, per) };
  return [
    all,
    ...topicsOf(page, entries).map(([key, t]) => ({
      key,
      label: t.label,
      entries: t.entries,
      pages: numbered(join(home.path, slugOf(topic!), key), t.entries.length, per)
    }))
  ];
}
/** `page` is the content page. `fixed` says that another page of the website has the address already. */
export type Clash = { page: string; path: string; entries: Entry[]; fixed: boolean };
/** Counts the pages of a website and finds addresses that are used twice. */
export function survey(site: Pick<Site, 'pages'>, stock: Stock) {
  const taken = new Map<string, Entry[]>();
  for (const p of site.pages) if (!p.entries) taken.set(p.path, []);
  const clashes = new Map<string, Clash>();
  const counts = contentPages(site).map((page) => {
    const lists = listsOf(site, page, stock);
    for (const path of lists.flatMap((l, i) => (i ? l.pages : l.pages.slice(1)))) taken.set(path, []);
    return { page, entries: used(page, stock).length, lists: lists[0]?.pages.length ?? 0, topics: Math.max(0, lists.length - 1), topicPages: lists.slice(1).reduce((n, l) => n + l.pages.length, 0) };
  });
  for (const { page } of counts)
    for (const e of used(page, stock)) {
      const path = join(baseOf(page), e.slug);
      const others = taken.get(path);
      if (others) {
        const clash = clashes.get(path) ?? { page: page.id, path, entries: others, fixed: !others.length };
        clash.entries = [...others, e];
        clashes.set(path, clash);
        taken.set(path, clash.entries);
      } else taken.set(path, [e]);
    }
  return { counts, clashes: [...clashes.values()], paths: [...taken.keys()], total: taken.size };
}

const wantsList = (b: Block) => b.kind === 'Entry list';
function listing(site: Pick<Site, 'pages'>, page: WebPage, stock: Stock, limit: number, key?: string, at = 0): Listing {
  const lists = listsOf(site, page, stock);
  const list = lists.find((l) => l.key === (key ?? ''));
  const whole = key !== undefined && !!list;
  const entries = list?.entries ?? used(page, stock);
  const from = whole ? at * page.entries!.per : 0;
  return {
    name: list?.label ?? page.name,
    items: entries.slice(from, from + (whole ? page.entries!.per : limit)).map((e) => ({
      title: e.title,
      text: e.summary.length > 220 ? e.summary.slice(0, 217).trimEnd() + '…' : e.summary,
      href: join(baseOf(page), e.slug),
      image: e.cover
    })),
    topics:
      whole && lists.length > 1 ? lists.map((l) => ({ label: l.label, href: l.pages[0], current: l.key === key })) : [],
    pages: whole ? list.pages : [],
    at,
    ...(!whole && list ? { all: { label: list.label, href: list.pages[0] } } : {})
  };
}
/** Fills the entry lists of a page. `key` and `at` choose a category and a page of the page that lists everything. */
export function withLists(site: Pick<Site, 'pages'>, page: WebPage, stock: Stock, key = '', at = 0): WebPage {
  if (!page.blocks.some(wantsList)) return page;
  return {
    ...page,
    blocks: page.blocks.map((b) => {
      const of = wantsList(b) && site.pages.find((p) => p.id === b.settings?.of && p.entries);
      if (!of || !stock[of.id]) return b;
      const own = of.entries!.list === page.id;
      const shown = listing(site, of, stock, b.settings?.limit ?? 6, own ? key : undefined, at);
      return { ...b, ...(own && key ? { heading: shown.name } : {}), listing: shown };
    })
  };
}
/** The page of one entry. `editing` keeps empty parts in place, because the editor counts them. */
export function fill(page: WebPage, entry: Entry, editing = false): WebPage {
  const next: WebPage = { ...page, grids: JSON.parse(JSON.stringify(page.grids)), blocks: [...page.blocks] };
  for (let i = page.blocks.length - 1; i >= 0; i--) {
    const block = page.blocks[i];
    if (!block.fields) continue;
    const { heading, text, image } = block.fields;
    const b = { ...block, settings: { ...block.settings } };
    const value = ({ field, other = '' }: Bound) => (field && entry.words[field]?.trim()) || other;
    if (heading) b.heading = value(heading);
    if (text) {
      b.text = value(text);
      if (text.field && entry.html[text.field] && entry.words[text.field]) b.html = entry.html[text.field];
      // A text with nothing but pictures counts too.
      else if (text.field && /<img /.test(entry.html[text.field] ?? '')) b.html = entry.html[text.field];
    }
    if (image) {
      const own = image.field ? (entry.words[image.field] ?? '') : '';
      b.image = image.field && image.field === page.entries!.cover ? entry.cover : libraryId.test(own) ? own : '';
      if (!b.image) b.bare = true;
    }
    next.blocks[i] = b;
    const empty =
      b.kind === 'Heading' || b.kind === 'Badge' || b.kind === 'Caption'
        ? !b.heading
        : b.kind === 'Image'
          ? !b.image
          : !b.heading && !b.text && !b.html && !b.image;
    if (empty && !editing && next.blocks.length > 1) remove(next, i);
  }
  return next;
}
/** A page of the finished website. `of` is the page of the document it was made from. */
export type Made = WebPage & { of?: string };
/** Every page of the website. A content page becomes one page for each entry, and its list as many as it needs. */
export function expand(site: Site, stock: Stock): Made[] {
  const { clashes } = survey(site, stock);
  check(!clashes.length, clashes.length + ' addresses are used twice, such as ' + clashes[0]?.path + '. Change them before you publish.');
  return site.pages.flatMap((page): Made[] => {
    if (page.entries)
      return used(page, stock).map((e) => ({
        ...fill(page, e),
        id: page.id + '--' + e.slug,
        of: page.id,
        name: e.title,
        path: join(baseOf(page), e.slug),
        seo: {
          ...(page.seo?.hidden ? { hidden: true as const } : {}),
          description: (e.summary || page.seo?.description || '').slice(0, 320) || undefined,
          image: e.cover || page.seo?.image
        }
      }));
    const lists = contentPages(site).filter((p) => p.entries!.list === page.id).slice(0, 1).flatMap((p) => listsOf(site, p, stock));
    if (!lists.length) return [withLists(site, page, stock)];
    return lists.flatMap((l) =>
      l.pages.map((path, at): Made => {
        const next = withLists(site, page, stock, l.key, at);
        if (!l.key && !at) return next;
        const name = (l.key ? l.label + ' · ' + page.name : page.name) + (at ? ' · ' + (at + 1) : '');
        return { ...next, id: page.id + '--' + slugOf(path), of: page.id, name, path, seo: { ...page.seo, title: undefined } };
      })
    );
  });
}
/** Where links to a page lead. A content page has no address of its own, so its list or newest entry takes them. */
export function pathsOf(site: Site, stock?: Stock) {
  return Object.fromEntries(
    site.pages.map((p) => {
      if (!p.entries || !stock) return [p.id, p.path];
      const list = site.pages.find((q) => q.id === p.entries!.list);
      const [first] = used(p, stock);
      return [p.id, list?.path ?? (first ? join(baseOf(p), first.slug) : '/')];
    })
  );
}
const xml = (s: string) =>
  // Characters that XML does not allow would make the whole feed unreadable.
  s.replace(/[^\t\n\r\u0020-\ud7ff\ue000-\ufffd\u{10000}-\u{10ffff}]/gu, '').replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
/** The RSS feeds. They need the web address of the website, because reading apps open them from elsewhere. */
export function feedsOf(site: Site, stock: Stock) {
  const { url, name, lang = 'en' } = site.seo ?? {};
  if (!url) return [];
  return contentPages(site)
    .filter((p) => p.entries!.feed && !p.seo?.hidden)
    .map((page) => {
      const list = site.pages.find((p) => p.id === page.entries!.list);
      const title = [list?.name ?? page.name, name].filter(Boolean).join(' · ');
      const newest = [...used(page, stock)].sort((a, b) => b.at.localeCompare(a.at)).slice(0, 50);
      const items = newest.map((e) => {
        const link = url + join(baseOf(page), e.slug);
        return (
          '<item><title>' + xml(e.title) + '</title><link>' + link + '</link><guid isPermaLink="false">' + xml(e.id) + '</guid>' +
          (Number.isFinite(Date.parse(e.at)) ? '<pubDate>' + new Date(e.at).toUTCString() + '</pubDate>' : '') +
          (e.summary ? '<description>' + xml(e.summary) + '</description>' : '') +
          (e.topic ? '<category>' + xml(e.topic) + '</category>' : '') +
          '</item>\n'
        );
      });
      return {
        path: feedOf(page),
        title,
        xml:
          '<?xml version="1.0" encoding="UTF-8"?>\n<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom"><channel>\n<title>' +
          xml(title) + '</title><link>' + url + (list?.path ?? '/') + '</link><description>' + xml(title) + '</description><language>' + lang +
          '</language><atom:link href="' + url + feedOf(page) + '" rel="self" type="application/rss+xml"/>\n' + items.join('') + '</channel></rss>\n'
      };
    });
}

/** What the CMS says about a field, as much as the setup needs. */
type Known = { name: string; type: string };
const words = ['string', 'text'];
/** A first setup for a collection, from the names of its fields. */
export function suggest(source: string, fields: Known[]) {
  const pick = (names: string[], types = words) =>
    names.map((n) => fields.find((f) => f.name === n && types.includes(f.type))).find(Boolean)?.name;
  const title = pick(['title', 'name', 'headline', 'label']) ?? fields.find((f) => f.type === 'string')?.name ?? '';
  const topic = pick(['topic', 'category', 'section', 'tag', 'type']);
  const body = pick(['body', 'content', 'text', 'article', 'details']);
  return {
    source,
    title,
    slug: pick(['slug', 'path', 'handle']) ?? title,
    summary: pick(['summary', 'excerpt', 'description', 'intro', 'teaser', 'subtitle']),
    cover: pick(
      ['cover', 'image', 'picture', 'photo', 'cover_id', 'image_id', 'picture_id', 'photo_id'],
      [...words, 'uuid']
      // Writing Studio keeps the cover inside the text.
    ) ?? body,
    topic,
    body
  };
}
const single = (name: string) =>
  /ies$/i.test(name) ? name.slice(0, -3) + 'y' : /(ss|us|is|news)$/i.test(name) || !/s$/i.test(name) ? name + ' page' : name.slice(0, -1);
const plainBlock = (kind: Block['kind'], heading: string): Block => ({ kind, heading, text: '', color: '#ffffff', image: '' });
const listOf = (id: string, name: string): Block => ({ ...plainBlock('Entry list', name.slice(0, 240)), settings: { of: id, limit: 6 } });
export type Setup = Omit<Entries, 'list'> & { base: string; body?: string; list: boolean };
/** Adds a content page and, when wanted, the page that lists its entries. Returns the index of the first new page. */
export function addContent(
  site: Site,
  from: number,
  { name, base, body, list, ...setup }: Setup & { name: string }
) {
  const [home] = site.pages;
  const bar = (kind: string) =>
    home.blocks.filter((b) => b.kind === kind).slice(0, 1).map((b) => ({ ...JSON.parse(JSON.stringify(b)), nodeId: undefined }) as Block);
  const x = Math.max(...site.pages.map((p) => p.x)) + 410;
  const page = (id: string, title: string, path: string, blocks: Block[], n: number): WebPage => {
    const all = [...bar('Header'), ...blocks, ...bar('Footer')];
    return { id, name: title.slice(0, 64), path, x: x + n * 410, y: site.pages[from].y, links: [], blocks: all, grids: all.map(() => row([12], 1)) };
  };
  const first = site.pages.length;
  const entryId = crypto.randomUUID() as string;
  const listId = crypto.randomUUID() as string;
  if (list) {
    site.pages.push(page(listId, name, base, [listOf(entryId, name)], 0));
    site.pages[from].links.push({ label: name.slice(0, 60), to: listId });
  }
  const hero = plainBlock('Hero', 'Title');
  hero.settings = { variant: 'center' };
  hero.buttons = [];
  hero.fields = {
    heading: { field: setup.title },
    text: { field: setup.summary ?? '' },
    image: { field: setup.cover ?? '' }
  };
  const story = plainBlock('Text', 'Text');
  story.text = 'The text of each entry stands here.';
  story.fields = { heading: { field: '' }, text: { field: body ?? '' } };
  const one = single(name);
  const taken = site.pages.some((p) => p.name === one);
  const content = page(entryId, taken ? 'Each ' + one.toLowerCase() : one, base + '/' + slugOf(setup.slug === setup.title ? 'title' : 'slug'), body ? [hero, story] : [hero], list ? 1 : 0);
  content.entries = { ...setup, ...(list ? { list: listId } : {}) };
  site.pages.push(content);
  if (!list) site.pages[from].links.push({ label: name.slice(0, 60), to: entryId });
  // The same menu as on the home page.
  const menu = [{ label: home.name, to: home.id }, ...home.links];
  for (const p of site.pages.slice(first)) p.links = menu.filter((l) => l.to !== p.id).slice(0, 12).map((l) => ({ ...l }));
  site.engine = 'astro';
  return first;
}

/** Changes the setup of a content page. Parts that showed a field of the old setup show the one that replaces it. */
export function changeContent(site: Site, id: string, { base, body, list, ...setup }: Setup) {
  const page = site.pages.find((p) => p.id === id)!;
  const old = page.entries!;
  const before = baseOf(page);
  const home = site.pages.find((p) => p.id === old.list);
  const swap = new Map<string, string>();
  for (const key of ['slug', 'topic', 'cover', 'summary', 'title'] as const) if (old[key]) swap.set(old[key], setup[key] ?? '');
  for (const b of page.blocks)
    for (const part of parts) {
      const bound = b.fields?.[part];
      if (!bound?.field) continue;
      // Writing Studio keeps the cover inside the text, so one field can have two jobs.
      const written = part === 'text' && bound.field === old.cover && b.kind !== 'Hero';
      if (swap.has(bound.field) && !written) bound.field = swap.get(bound.field)!;
      else if (setup.source !== old.source) bound.field = body ?? '';
    }
  page.path = base + page.path.slice(page.path.lastIndexOf('/'));
  if (home?.path === before) home.path = base;
  page.entries = { ...setup, ...(old.without && setup.source === old.source ? { without: old.without } : {}) };
  if (!list) return;
  if (home) {
    page.entries.list = home.id;
    return;
  }
  const next: WebPage = {
    ...JSON.parse(JSON.stringify(page)),
    id: crypto.randomUUID(),
    name: page.name + ' list',
    path: base,
    x: page.x - 410,
    blocks: [],
    grids: []
  };
  delete next.entries;
  delete next.seo;
  next.blocks = [...page.blocks.filter((b) => b.kind === 'Header'), listOf(id, page.name), ...page.blocks.filter((b) => b.kind === 'Footer')].map((b) => ({
    ...JSON.parse(JSON.stringify(b)),
    nodeId: undefined
  }));
  next.grids = next.blocks.map(() => row([12], 1));
  site.pages.push(next);
  page.entries.list = next.id;
}
