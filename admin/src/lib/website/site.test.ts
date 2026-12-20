import { describe, it, expect } from 'vitest';
import { starter, parseSite, section, unreachable, summary } from './site';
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
  it('rejects destructive and malformed site proposals', async () => {
    const site = starter();
    await expect(propose(site, 'x', null, signal, reply({ version: 1, pages: [] }))).rejects.toThrow();
    await expect(
      propose(site, 'x', null, signal, reply({ action: 'link', from: '/', to: '/unknown', label: 'Go' }))
    ).rejects.toThrow();
  });
});
