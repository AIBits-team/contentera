import { describe, expect, it, vi } from 'vitest';
vi.hoisted(() => vi.stubGlobal('location', { hostname: 'localhost', port: '8081' }));
import {
  addressOf,
  changes,
  cleanAddress,
  dropWidgets,
  framed,
  leaving,
  needs,
  pagesNote,
  projectFor,
  readable,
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
