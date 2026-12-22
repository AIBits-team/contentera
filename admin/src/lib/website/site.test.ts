import { describe, it, expect } from 'vitest';
import { editableSite, starter, parseSite, section, unreachable, summary } from './site';
import { design } from './visual';
import { upgrade } from './upgrade';
import { propose } from './assistant';
import type { ModelAdapter } from '../agent/runner';

const reply = (obj: unknown): ModelAdapter => ({ complete: async () => ({ text: JSON.stringify(obj) }) });
const signal = new AbortController().signal;
describe('Website Studio', () => {
  it('round trips the starter and follows cycles once', () => {
    const site = starter();
    site.pages[4].links.push({ label: 'Back', to: site.pages[0].id });
    expect(parseSite(site)).toEqual(site);
    expect(unreachable(site)).toEqual([]);
    site.pages[0].links.shift();
    expect(unreachable(site).map((p) => p.path)).toEqual(['/guides', '/story']);
  });
  it.each(['/', '/guides', '../hidden', '/a/b/../', 'javascript:alert(1)', '//other.example', '/a?x'])(
    'rejects invalid or duplicate paths %s',
    (path) => {
      const site = starter();
      site.pages[2].path = path;
      expect(() => parseSite(site)).toThrow();
    }
  );
  it('rejects dangling links, duplicate IDs and executable style values', () => {
    const site = starter();
    site.pages[0].links[0].to = 'unknown';
    expect(() => parseSite(site)).toThrow();
    const other = starter();
    other.pages[1].id = other.pages[0].id;
    expect(() => parseSite(other)).toThrow();
    const bad = starter();
    bad.pages[1].blocks[0].color = 'url(x)';
    expect(() => parseSite(bad)).toThrow();
  });
  it('does not import unknown properties or raw image URLs', () => {
    const site = starter();
    Object.assign(site.pages[0], { script: 'bad' });
    expect(parseSite(site).pages[0]).not.toHaveProperty('script');
    site.pages[0].blocks[0].image = 'https://example.org';
    expect(() => parseSite(site)).toThrow();
  });
  it('proposes a connected page without changing the original', async () => {
    const site = starter();
    const next = await propose(
      site,
      'about',
      null,
      signal,
      reply({
        action: 'add',
        name: 'About',
        path: '/about',
        from: '/',
        label: 'About',
        blocks: [section('Hero', 'Meet us')]
      })
    );
    expect(site.pages).toHaveLength(5);
    expect(next.pages).toHaveLength(6);
    expect(unreachable(next)).toEqual([]);
    expect(summary(site, next)).toContain('Add About at /about');
  });
  it('only sends the selected section and offers no tools', async () => {
    const site = starter(),
      p = site.pages[0],
      scope = { page: p.id, index: 0 };
    const next = await propose(site, 'shorten', scope, signal, {
      complete: async (input) => {
        expect(input.tools).toEqual([]);
        expect(JSON.stringify(input.messages)).not.toContain('Letters from Kyoto');
        return { text: JSON.stringify({ ...p.blocks[0], heading: 'Kyoto' }) };
      }
    });
    expect(next.pages[0].blocks[0].heading).toBe('Kyoto');
    expect(p.blocks[0].heading).not.toBe('Kyoto');
    await expect(propose(site, 'replace', scope, signal, reply(section('Text')))).rejects.toThrow();
  });
  it('changes one animation and adds pages with entries, header and footer', async () => {
    const site = upgrade(starter(), 'Kyoto');
    const home = site.pages[0];
    const scope = { page: home.id, index: 1 };
    const moved = await propose(site, 'x', scope, signal, reply({ motion: { effect: 'zoom', when: 'view' } }));
    expect(moved.pages[0].blocks[1].motions).toEqual([{ effect: 'zoom', when: 'view', repeat: 'once' }]);
    const still = await propose(moved, 'x', scope, signal, reply({ motion: 'none' }));
    expect(still.pages[0].blocks[1].motions).toBeUndefined();
    await expect(
      propose(site, 'x', scope, signal, reply({ motion: { effect: 'parallax', when: 'click' } }))
    ).rejects.toThrow();
    const entries = [{ label: '2019', detail: 'First walk' }];
    const next = await propose(
      site,
      'x',
      null,
      signal,
      reply({
        action: 'add',
        name: 'Story',
        path: '/our-story',
        from: '/',
        label: 'Story',
        blocks: [section('Hero', 'Our story'), { kind: 'Timeline', heading: 'Years', entries }]
      })
    );
    const added = next.pages.at(-1)!;
    expect(added.blocks.map((b) => b.kind)).toEqual(['Header', 'Hero', 'Timeline', 'Footer']);
    expect(added.blocks[2].settings?.entries?.[0].label).toBe('2019');
  });
  it('rejects destructive and malformed site proposals', async () => {
    const site = starter();
    await expect(propose(site, 'x', null, signal, reply({ version: 1, pages: [] }))).rejects.toThrow();
    await expect(
      propose(site, 'x', null, signal, reply({ action: 'link', from: '/', to: '/unknown', label: 'Go' }))
    ).rejects.toThrow();
  });
});

describe('responsive website documents', () => {
  it('round trips styles and grid overrides without changing other breakpoints', async () => {
    const site = starter();
    const page = site.pages[0];
    const block = page.blocks[0];
    block.responsive = { Phone: { size: 33, align: 'center', space: 12, ink: '#114522' } };
    page.grids[0].Tablet = [12];
    const saved = parseSite(JSON.parse(JSON.stringify(site)));
    expect(saved.version).toBe(5);
    expect(saved.pages[0]).toEqual(page);
    const next = await propose(
      saved,
      'shorten',
      { page: page.id, index: 0 },
      signal,
      reply({ ...block, heading: 'Kyoto', responsive: {} })
    );
    expect(next.pages[0].blocks[0].responsive).toEqual(block.responsive);
    expect(next.pages[0].grids).toEqual(page.grids);
  });
  it('accepts a partial AI rewrite without replacing media or layout', async () => {
    const site = starter();
    const page = site.pages[0];
    const block = page.blocks[0];
    block.image = 'local-image';
    const result = await propose(
      site,
      'change title',
      { page: page.id, index: 0 },
      signal,
      reply({ heading: 'Kyoto', image: 'other', action: 1 })
    );
    expect(result.pages[0].blocks[0]).toEqual({ ...block, heading: 'Kyoto' });
  });
  it('rejects invalid styles and mismatched grid overrides', () => {
    const p = starter();
    const b = p.pages[0].blocks[0];
    b.responsive = { Desktop: { ink: 'red;display:none' } };
    expect(() => parseSite(p)).toThrow();
    b.responsive = { Phone: { size: 1 } };
    expect(() => parseSite(p)).toThrow();
    delete b.responsive;
    p.pages[0].grids[0].Phone = [6, 6];
    expect(() => parseSite(p)).toThrow();
  });
});

it('preserves validated device styles and safely rejects invalid links and padding', () => {
  const s = starter(),
    b = s.pages[0].blocks[0];
  b.typography = { heading: { italic: true, href: 'https://example.org' } };
  b.responsive = { Phone: { padding: [0, 8, 16, 24], width: 75 } };
  expect(parseSite(s)).toEqual({ ...s, version: 6 });
  b.typography.heading!.href = 'javascript:alert(1)';
  expect(() => parseSite(s)).toThrow();
  delete b.typography;
  b.responsive.Phone!.padding = [-1, 2, 3, 4];
  expect(() => parseSite(s)).toThrow();
});
it.each(['Widget', 'Section', 'Page', 'Website'])('limits AI design edits to %s', async (target) => {
  const s = starter(),
    p = s.pages[0];
  const next = await design(
    s,
    'center',
    { page: p.id, index: 0 },
    target,
    'Phone',
    signal,
    reply({ align: 'center', palette: 'Indigo', heading: 'ignore' })
  );
  expect(next.pages[0].blocks[0].heading).toBe(p.blocks[0].heading);
  expect(next.pages[0].blocks[0].responsive?.Phone?.align).toBe('center');
  expect(next.pages[0].blocks[0].responsive?.Desktop).toBeUndefined();
  if (target === 'Widget') expect(next.pages[0].blocks.slice(1)).toEqual(p.blocks.slice(1));
  if (target !== 'Website') expect(next.pages.slice(1)).toEqual(s.pages.slice(1));
  else expect(next.theme?.accent).toBe('#5046ce');
});

it('keeps widget keys across edits and rekeys duplicates', () => {
  const site = editableSite(starter());
  const blocks = site.pages[0].blocks;
  const id = blocks[0].nodeId;
  blocks[0].heading = 'New heading';
  expect(editableSite(site).pages[0].blocks[0].nodeId).toBe(id);
  blocks[1] = { ...blocks[0] };
  const saved = editableSite(site);
  expect(saved.version).toBe(7);
  expect(saved.pages[0].blocks[1].nodeId).not.toBe(id);
});
