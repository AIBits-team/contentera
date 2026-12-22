import { describe, expect, it } from 'vitest';
import { origin, preview } from './seo';
import { diagnose } from './checks';
import { parseSite, starter, summary } from './site';

describe('search and sharing', () => {
  it('saves details with a new document version and leaves other websites alone', () => {
    const site = starter();
    expect(parseSite(site).version).toBeLessThan(9);
    const before = parseSite(site);
    site.seo = { name: ' Kyoto walks ', url: 'https://Example.com/', lang: 'vi', image: '' };
    site.pages[1].seo = { title: 'Best guides', description: '', hidden: true };
    const saved = parseSite(site);
    expect(saved.version).toBe(9);
    expect(saved.seo).toEqual({ name: 'Kyoto walks', url: 'https://example.com', lang: 'vi' });
    expect(saved.pages[1].seo).toEqual({ title: 'Best guides', hidden: true });
    expect(parseSite(saved)).toEqual(saved);
    expect(summary(before, saved)).toEqual(
      expect.arrayContaining([
        'Update site search and sharing',
        'Update search and sharing for ' + saved.pages[1].name
      ])
    );
    saved.seo = {};
    saved.pages[1].seo = {};
    expect(parseSite(saved)).toEqual(before);
  });
  it('refuses addresses and values that would break the output', () => {
    for (const url of ['http://example.com', 'https://example.com/shop', 'https://a:b@example.com', 'example.com'])
      expect(() => origin(url)).toThrow(/web address/);
    const site = starter() as unknown as { seo: unknown };
    for (const seo of [{ lang: 'constructor' }, { icon: '../x' }, { name: 'a'.repeat(65) }, []]) {
      site.seo = seo;
      expect(() => parseSite(site)).toThrow();
    }
  });
  it('describes a page from its content until someone writes better text', () => {
    const site = starter();
    const [home, guides] = site.pages;
    home.blocks.find((b) => b.kind === 'Hero')!.image = 'cover';
    expect(preview(site, home)).toMatchObject({ title: home.name, image: 'cover', url: undefined });
    site.seo = { name: 'Kyoto', url: 'https://example.com', image: 'shared' };
    expect(preview(site, home).title).toBe(home.name);
    expect(preview(site, guides)).toMatchObject({
      title: guides.name + ' · Kyoto',
      image: 'shared',
      url: 'https://example.com/guides'
    });
    guides.seo = { title: 'Walks', description: 'Ten walks.', image: 'own' };
    expect(preview(site, guides)).toMatchObject({ title: 'Walks', description: 'Ten walks.', image: 'own' });
  });
  it('asks for a web address in the website checks', () => {
    const site = starter();
    expect(diagnose(site).some((f) => f.target === 'seo')).toBe(true);
    site.seo = { url: 'https://example.com' };
    expect(diagnose(site).some((f) => f.target === 'seo')).toBe(false);
  });
});
