import { describe, it, expect } from 'vitest';
import { parseSite, starter, section } from './site';
import { sections, insertSection, pageTemplates, templatePage } from './templates';
import { diagnose } from './checks';
describe('Studio tools', () => {
  it('round trips every template, preserving column distribution and independent copies', () => {
    const s = starter();
    for (const t of pageTemplates) {
      const p = templatePage(t, t.name, '/page-' + s.pages.length, s.pages.length, 'Kyoto');
      s.pages.push(p);
      expect(p.grids.every((g) => g.counts.every((n) => n === 1))).toBe(true);
    }
    const home = s.pages[0];
    for (const t of sections) insertSection(home, t, 1, 1);
    home.blocks[1].heading = 'Changed';
    expect(sections.at(-1)?.blocks[0].heading).not.toBe('Changed');
    expect(parseSite(s).pages).toEqual(s.pages);
  });
  it('locates SEO, accessibility and narrow mobile issues', () => {
    const s = starter(),
      p = s.pages[0];
    p.name = s.pages[1].name;
    p.blocks[0].responsive = { Phone: { ink: p.blocks[0].color, size: 11 } };
    p.links = [];
    p.blocks[0].image = 'cover';
    p.blocks[1] = section('Button');
    const issues = diagnose(s);
    expect(issues.some((i) => i.type === 'Responsive' && i.device === 'Phone')).toBe(true);
    expect(issues.some((i) => i.type === 'Accessibility' && i.part === 1)).toBe(true);
    expect(issues.some((i) => i.type === 'SEO' && i.page === 1)).toBe(true);
    expect(issues.some((i) => i.detail.includes('contrast'))).toBe(true);
  });
});
