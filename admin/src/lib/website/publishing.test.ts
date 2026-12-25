import { describe, expect, it, vi } from 'vitest';
vi.hoisted(() => vi.stubGlobal('location', { hostname: 'localhost', port: '8081' }));
import {
  addressOf,
  changes,
  cleanAddress,
  dropWidgets,
  folded,
  framed,
  leaving,
  needs,
  newsNote,
  nextNote,
  pagesNote,
  projectFor,
  readable,
  rhythmNote,
  serverFor,
  versions,
  type Target
} from './publishing';
import { parseSite, starter } from './site';

const site = () => parseSite(starter());

describe('publishing', () => {
  it('reads pasted web addresses and suggests one for the server', () => {
    expect(cleanAddress(' https://WWW.Example.com/ ')).toBe('www.example.com');
    expect(serverFor('https://www.example.com')).toBe('deploy.example.com');
    expect(serverFor('shop.example.com')).toBe('deploy.shop.example.com');
    expect(serverFor('exam')).toBe('');
  });
  it('suggests a project name and shows the own address only once it works', () => {
    expect(projectFor('2 Kyoto Walks & Tea!')).toBe('kyoto-walks-tea');
    expect(projectFor('京都')).toBe('');
    const target = (live: boolean) =>
      ({ domain: 'a.pages.dev', address: { domain: 'www.example.com', live, records: [] } }) as unknown as Target;
    expect(addressOf(target(false))).toBe('a.pages.dev');
    expect(addressOf(target(true))).toBe('www.example.com');
  });
  it('asks only about places where a website can be online', () => {
    const target = (name: string, more: object) => ({ name, events: [{}], ...more }) as unknown as Target;
    const { asked, fixed } = leaving([
      target('server', { server: 'deploy.example.com' }),
      target('cloud', { owner: '' }),
      target('settings', {}),
      target('unused', { owner: 'Me', events: [] })
    ]);
    expect([asked, fixed].map((l) => l.map((t) => t.name))).toEqual([['server', 'cloud'], ['settings']]);
  });
  it('lists what visitors must be able to read, with only the fields in use', () => {
    const s = site();
    s.pages[0].blocks[0].image = 'photo';
    s.seo = { image: 'photo', icon: 'mark' };
    const list = s.pages[4].blocks[0];
    list.kind = 'Collection list';
    list.settings = {
      ...list.settings,
      source: 'tours',
      titleField: 'label',
      bodyField: 'details',
      filterField: 'town'
    };
    const { reads, problems } = needs(s);
    expect(problems).toEqual([]);
    expect(reads.find((r) => r.source === 'tours')?.fields).toEqual(['label', 'details', 'town']);
    expect(reads.find((r) => r.source === 'articles')?.fields).toEqual(['title', 'summary']);
    expect(reads.find((r) => r.source === 'studio_media')).toMatchObject({
      fields: ['picture', 'alt'],
      items: ['photo', 'mark']
    });
  });
  it('reports widgets that cannot be published', () => {
    const s = site();
    s.pages[4].blocks[0].kind = 'Contact';
    s.pages[3].blocks[0].kind = 'Collection list';
    s.pages[3].blocks[0].settings = {
      source: 'studio_sites',
      titleField: 'name'
    };
    expect(needs(s).problems.map((p) => [p.reason, p.places[0].page])).toEqual([
      ['setup', s.pages[3].name],
      ['form', s.pages[4].name]
    ]);
  });
  it('removes several widgets of one page and keeps the layout valid', () => {
    const s = site();
    const page = s.pages[0];
    const kept = page.blocks[1].kind;
    dropWidgets(s, [
      { page: page.name, kind: '', id: page.id, block: 0 },
      { page: page.name, kind: '', id: page.id, block: 2 }
    ]);
    expect(page.blocks[0].kind).toBe(kept);
    expect(() => parseSite(s)).not.toThrow();
  });
  it('describes changes that visitors notice', () => {
    const before = site(),
      after = structuredClone(before);
    after.pages[0].x += 40;
    expect(changes(before, after)).toEqual([]);
    after.pages[0].blocks[0].heading = 'New words';
    after.pages[1].name = 'Trails';
    const gone = after.pages.pop()!;
    expect(changes(before, after)).toEqual([
      { title: after.pages[0].name, note: 'Changed: content.', tag: 'Edited' },
      { title: 'Trails', note: 'Changed: name or address.', tag: 'Edited' },
      {
        title: gone.name,
        note: 'Visitors can no longer open this page.',
        tag: 'Removed'
      }
    ]);
    expect(readable({ version: 99 })).toBeNull();
  });
  it('shows a restored version once, with its first date', () => {
    const row = (id: string, number: number, at: string) => ({
      id,
      number,
      at
    });
    expect(versions([row('c', 1, '3'), row('b', 2, '2'), row('a', 1, '1')])).toEqual([
      row('b', 2, '2'),
      row('c', 1, '1')
    ]);
  });
  it('folds automatic versions in a row and keeps the live one apart', () => {
    const row = (number: number, auto = true) => ({ id: String(number), number, at: '', ...(auto && { auto: [] }) });
    const rows = [row(7), row(6), row(5), row(4, false), row(3), row(2, false)];
    expect(folded(rows, 7).map((g) => g.map((r) => r.number))).toEqual([[7], [6, 5], [4], [3], [2]]);
    expect(folded(rows, 4).map((g) => g.length)).toEqual([3, 1, 1, 1]);
    expect(folded([])).toEqual([]);
  });
  it('says what an automatic update changed, what it costs and when the next one goes out', () => {
    const news = { name: 'Stories', added: 2, edited: 1, gone: 0 };
    expect(newsNote([news])).toBe('2 new and 1 changed in Stories.');
    expect(newsNote([news, { name: 'Tips', added: 0, edited: 0, gone: 3 }])).toBe('2 new and 1 changed in Stories and 3 removed in Tips.');
    expect(newsNote([])).toBe('Newest content.');
    expect(rhythmNote('day', 'netlify', 'Netlify', 9)).toMatchObject({ warn: true });
    expect(rhythmNote('week', 'netlify', 'Netlify', 9)).toMatchObject({ warn: false });
    expect(rhythmNote('soon', 'pages', 'Cloudflare Pages', 280)).toEqual({
      warn: false,
      text: 'Goes to Cloudflare Pages, where the website is live now. A build of 280 pages takes a few seconds.'
    });
    expect(nextNote({ on: true, when: 'soon' })).toBe('Next: about 2 minutes after a change.');
    expect(nextNote({ on: true, when: 'soon', waiting: { since: 0, count: 1 } })).toBe('1 change goes out in a few minutes.');
    expect(nextNote({ on: true, when: 'week' })).toBe('Next: on Monday at 06:00, if something changed.');
  });
  it('names pages that no link reaches', () => {
    const s = site();
    expect(pagesNote(s).ok).toBe(true);
    for (const p of s.pages) p.links = [];
    for (const p of s.pages) for (const b of p.blocks) delete b.buttons;
    expect(pagesNote(s)).toMatchObject({ ok: false });
  });
  it('puts pictures inside a sandboxed page and asks for nothing else', () => {
    const name = 'img-0123456789abcdef.webp';
    const html = framed(
      {
        files: {
          '/': `<link rel="icon" href="/icon.svg"><img src="/${name}" srcset="/${name} 480w">`
        },
        assets: { [name]: 'AAAA' }
      },
      '/'
    );
    expect(html).toContain('src="data:image/webp;base64,AAAA"');
    expect(html).not.toMatch(/srcset|icon\.svg/);
    const [css, font] = ['site-0123456789abcdef.css', 'font-0123456789abcdef.woff2'];
    const styled = framed(
      {
        files: { '/': `<link rel="stylesheet" href="/${css}"><p>` },
        assets: { [css]: btoa(`@font-face{src:url('/${font}')}`), [font]: 'BBBB' }
      },
      '/'
    );
    expect(styled).toContain("<style>@font-face{src:url('data:font/woff2;base64,BBBB')}</style><p>");
  });
});
