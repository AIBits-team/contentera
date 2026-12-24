// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { addContent, baseOf, changeContent, contentPages, expand, feedsOf, fill, pathsOf, slugOf, suggest, survey, toEntry, type Stock } from './entries';
import { parseSite, starter, summary, unreachable, type Site } from './site';
import { clashes, contentNote, entryChanges, needs, type LiveVersion } from './publishing';
import { upgrade } from './upgrade';
import { isRich, picturesIn, plainWords, richHtml } from './richtext';

const setup = { source: 'stories', slug: 'slug', title: 'title', summary: 'summary', cover: 'body', topic: 'topic', order: 'newest', per: 2, topics: true, feed: true } as const;
const marked = '<!--contentera:studio-v1-->';
const png = 'data:image/png;base64,iVBORw0KGgo=';
function website() {
  const site = upgrade(starter(), 'Kyoto');
  addContent(site, 0, { ...setup, name: 'Stories', base: '/stories', body: 'body', list: true });
  site.seo = { url: 'https://example.org', name: 'Kyoto' };
  return parseSite(site);
}
const raw = (n: number, more = {}) => ({
  id: 'id-' + n, slug: 'walk-' + n, title: 'Walk ' + n, summary: 'Day ' + n, topic: n % 2 ? 'Temples' : 'Food & tea',
  body: marked + '<p>Hello ' + n + '</p>', created_at: '2026-01-0' + n + 'T10:00:00Z', updated_at: '2026-01-0' + n + 'T10:00:00Z', ...more
});
function stockOf(site: Site, rows: Record<string, unknown>[]): Stock {
  const [page] = contentPages(site);
  return { [page.id]: rows.map((r) => toEntry(r, page)) };
}

describe('content pages', () => {
  it('are saved as version 21 on the Astro engine, and other websites stay as they were', () => {
    const site = website();
    expect([site.version, site.engine]).toEqual([21, 'astro']);
    expect(parseSite(site)).toEqual(site);
    expect(parseSite(starter()).version).toBeLessThan(21);
    expect(() => parseSite({ ...site, engine: undefined })).toThrow('Astro');
    expect(unreachable(site).map((p) => p.name)).not.toContain('Story');
    const other = structuredClone(site);
    contentPages(other)[0].entries!.per = 12;
    expect(summary(site, other)).toContain('Change the setup of Story');
  });
  it('refuse the home page, private collections and unknown fields', () => {
    const site = website();
    const [page] = contentPages(site);
    const change = (more: object) => ({ ...site, pages: site.pages.map((p) => (p === page ? { ...p, entries: { ...p.entries, ...more } } : p)) });
    expect(() => parseSite(change({ source: 'studio_media' }))).toThrow('collection');
    expect(() => parseSite(change({ slug: 'a b' }))).toThrow('field');
    expect(() => parseSite(change({ per: 0 }))).toThrow('48');
    expect(() => parseSite({ ...site, pages: site.pages.map((p, i) => (i ? p : { ...p, entries: page.entries })) })).toThrow('home page');
  });
  it('forget a list that was deleted', () => {
    const site = website();
    const [page] = contentPages(site);
    const list = page.entries!.list!;
    const next = parseSite({ ...site, pages: site.pages.filter((p) => p.id !== list).map((p) => ({ ...p, links: p.links.filter((l) => l.to !== list) })) });
    expect(contentPages(next)[0].entries).not.toHaveProperty('list');
  });
  it('become one page for each entry, numbered lists and categories', () => {
    const site = website();
    const stock = stockOf(site, [1, 2, 3, 4, 5].map((n) => raw(n)));
    const made = expand(site, stock);
    const paths = made.map((p) => p.path);
    expect(paths).toEqual(expect.arrayContaining(['/stories', '/stories/page/2', '/stories/page/3', '/stories/topic/temples', '/stories/topic/temples/page/2', '/stories/topic/food-tea', '/stories/walk-1', '/stories/walk-5']));
    expect(new Set(paths).size).toBe(paths.length);
    expect(survey(site, stock)).toMatchObject({ total: paths.length, counts: [{ entries: 5, lists: 3, topics: 2, topicPages: 3 }], clashes: [] });
    expect([...survey(site, stock).paths].sort()).toEqual([...paths].sort());
    const story = made.find((p) => p.path === '/stories/walk-1')!;
    expect(story).toMatchObject({ name: 'Walk 1', of: contentPages(site)[0].id, seo: { description: 'Day 1' } });
    expect(story.blocks.map((b) => b.heading)).toContain('Walk 1');
    expect(story.blocks.find((b) => b.html)?.html).toBe('<p>Hello 1</p>');
    const last = made.find((p) => p.path === '/stories/page/3')!.blocks.find((b) => b.listing)!.listing!;
    expect([last.items.map((i) => i.href), last.at, last.pages.length]).toEqual([['/stories/walk-5'], 2, 3]);
    expect(pathsOf(site, stock)[contentPages(site)[0].id]).toBe('/stories');
  });
  it('report addresses that are used twice, and leave out an entry on request', () => {
    const site = website();
    const rows = [raw(1), raw(2, { slug: 'Walk 1' }), raw(3, { slug: 'page' })];
    const { clashes } = survey(site, stockOf(site, rows));
    expect(clashes).toMatchObject([{ path: '/stories/walk-1', fixed: false, entries: [{ id: 'id-1' }, { id: 'id-2' }] }]);
    expect(() => expand(site, stockOf(site, rows))).toThrow('/stories/walk-1');
    contentPages(site)[0].entries!.without = ['id-2'];
    expect(survey(site, stockOf(site, rows)).clashes).toEqual([]);
  });
  it('change their collection, address and list, and keep the design', () => {
    const site = website();
    const [page] = contentPages(site);
    const list = page.entries!.list!;
    const kept = { ...page.entries!, list: undefined };
    changeContent(site, page.id, { ...kept, base: '/walks', title: 'name', body: 'body', list: true });
    const next = parseSite(site);
    const [after] = contentPages(next);
    expect([baseOf(after), after.entries!.list, next.pages.find((p) => p.id === list)!.path]).toEqual(['/walks', list, '/walks']);
    expect(after.blocks.find((b) => b.kind === 'Hero')!.fields!.heading!.field).toBe('name');
    expect(after.blocks.find((b) => b.kind === 'Text')!.fields!.text!.field).toBe('body');
    changeContent(next, page.id, { ...kept, source: 'products', summary: undefined, base: '/walks', body: 'details', list: false });
    const [last] = contentPages(parseSite(next));
    expect(last.entries).toMatchObject({ source: 'products' });
    expect(last.entries).not.toHaveProperty('list');
    expect(last.blocks.find((b) => b.kind === 'Text')!.fields!.text!.field).toBe('details');
  });
  it('are checked before publishing, with what is new since the last version', () => {
    const site = website();
    const [page] = contentPages(site);
    expect(needs(site).reads.find((n) => n.places.some((p) => p.id === page.id && p.kind === 'Content pages'))).toMatchObject({
      source: 'stories', fields: expect.arrayContaining(['slug', 'title', 'summary', 'body', 'topic'])
    });
    const before = stockOf(site, [raw(1), raw(2), raw(3)]);
    const live = { document: JSON.parse(JSON.stringify(site)), at: '2026-01-05T00:00:00Z', paths: survey(site, before).paths } as unknown as LiveVersion;
    expect(entryChanges(site, before, live)).toEqual([]);
    const after = stockOf(site, [raw(1), raw(2, { updated_at: '2026-01-06T00:00:00Z' }), raw(4)]);
    expect(entryChanges(site, after, live)).toMatchObject([{ note: '1 new, 1 changed, 1 removed.' }]);
    expect(contentNote(site, after)[0]).toMatch(/: 3 entries, \d+ list pages and 2 categories\.$/);
    expect(clashes(site, stockOf(site, [raw(1), raw(2, { slug: 'walk-1' })]))).toMatchObject([{ reason: 'clash', clash: { path: '/stories/walk-1' } }]);
  });
  it('drop empty parts, or show other words there', () => {
    const site = website();
    const [page] = contentPages(site);
    const bare = toEntry(raw(1, { summary: null, body: null }), page);
    expect(fill(page, bare).blocks.length).toBe(page.blocks.length - 1);
    expect(fill(page, bare, true).blocks.length).toBe(page.blocks.length);
    expect(fill(page, bare, true).grids).toEqual(page.grids);
    page.blocks[1].fields!.text = { field: 'summary', other: 'Soon' };
    expect(fill(page, bare).blocks[1]).toMatchObject({ text: 'Soon', image: '', bare: true });
  });
  it('write a feed that readers accept', () => {
    const site = website();
    const [feed] = feedsOf(site, stockOf(site, [raw(1, { title: 'Tea & <cake>\u0001' })]));
    expect(feed.path).toBe('/stories/rss.xml');
    const doc = new DOMParser().parseFromString(feed.xml, 'text/xml');
    expect(doc.querySelector('parsererror')).toBeNull();
    expect(doc.querySelector('item title')!.textContent).toBe('Tea & <cake>');
    expect(doc.querySelector('item link')!.textContent).toBe('https://example.org/stories/walk-1');
    expect(feedsOf({ ...site, seo: undefined }, stockOf(site, [raw(1)]))).toEqual([]);
  });
  it('suggest fields and addresses', () => {
    expect(slugOf('Đà Nẵng, by night!')).toBe('da-nang-by-night');
    const fields = [['title', 'string'], ['slug', 'string'], ['body', 'text'], ['category', 'string'], ['price', 'decimal']].map(([name, type]) => ({ name, type }));
    expect(suggest('stories', fields)).toMatchObject({ title: 'title', slug: 'slug', body: 'body', cover: 'body', topic: 'category', summary: undefined });
  });
});
describe('formatted text', () => {
  it('keeps structure and drops everything that could run', () => {
    const html = richHtml(marked + '<h2 onclick="x()">A &amp; B</h2><script>alert(1)</script><p style="color:red">Hi <a href="javascript:x()">a</a><a href="https://a.org/?a=1&amp;b=2">b</a><img src=x onerror=alert(1)><iframe src="//x"></iframe><svg><script>1</script></svg>');
    expect(html).toBe('<h2>A &amp; B</h2><p>Hi <a>a</a><a href="https://a.org/?a=1&amp;b=2" rel="noopener noreferrer">b</a></p>');
  });
  it('cannot be tricked by broken tags', () => {
    for (const bad of ['<img src="x" onerror="alert(1)"', '<<script>alert(1)</script>', '<p title=">"><img src=x onerror=a>', '</p></div><b/onclick=x>', '&lt;script&gt;alert(1)&lt;/script&gt;', '<scr<script>x</script>ipt>alert(1)</script>', '<!--><img src=x onerror=a>-->']) {
      const box = document.createElement('div');
      box.innerHTML = richHtml(marked + bad);
      expect(box.querySelector('script,iframe,svg,[onerror],[onclick]'), bad).toBeNull();
    }
  });
  it('finds pictures, with the cover apart', () => {
    const value = marked + '<figure data-cover><img src="' + png + '" alt="Gate"></figure><p>One</p><img src="' + png + 'A" alt="">';
    expect(isRich(value)).toBe(true);
    expect(picturesIn(value).map((p) => [p.alt, p.cover])).toEqual([['Gate', true]]);
    expect(richHtml(value)).toBe('<p>One</p>');
    expect(plainWords(value)).toBe('One');
  });
});
