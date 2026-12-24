import { describe, expect, it, vi } from 'vitest';
vi.hoisted(() => vi.stubGlobal('location', { hostname: 'localhost', port: '8081' }));
import { defaults } from './catalog';
import { nameFrom, weightFrom } from './fontfiles';
import {
  fontName,
  fontStack,
  inUse,
  replaceFont,
  resolved,
  textVariables,
  usedFonts,
  usualWeight,
  weightsOf,
  type SiteFont
} from './fontset';
import { needs } from './publishing';
import { parseSite, starter } from './site';
import { upgrade } from './upgrade';
import { repaint, themes } from './visual';

const tight: SiteFont = { name: 'Inter Tight', kind: 'sans-serif', files: [{ id: 'one', weight: '100 900' }] };
const brand: SiteFont = {
  name: 'Đất Việt',
  kind: 'serif',
  files: [
    { id: 'two', weight: '400' },
    { id: 'three', weight: '600' }
  ],
  fallback: 'Lora'
};
const make = (theme: object) => {
  const site = upgrade(starter(), 'Kyoto');
  return parseSite({ ...site, theme: { ...site.theme, ...theme } });
};

describe('fonts of a website', () => {
  it('keeps added fonts and text styles, and marks the document for older editors', () => {
    const text = { title: { font: 'Đất Việt', weight: 600, size: 64, phone: 36 }, body: { line: 170 } };
    const site = make({ font: 'Inter Tight', fonts: [tight, brand], text });
    expect(site.version).toBe(17);
    expect(site.theme).toMatchObject({ fonts: [tight, brand], text });
    expect(parseSite(site)).toEqual(site);
    expect(make({}).version).toBeLessThan(17);
    expect(make({ fonts: [], text: { title: {} } }).theme).not.toHaveProperty('text');
  });
  it('refuses fonts the website does not have and names that could leave a style rule', () => {
    expect(() => make({ font: 'Inter Tight' })).toThrow('supported font');
    expect(() => make({ text: { small: { font: 'Nope' } } })).toThrow('supported font');
    for (const name of ["a'b", 'a;b', '</style>', 'a"', '', 'x'.repeat(41), 'inter', 'Georgia'])
      expect(() => fontName(name)).toThrow();
    expect(() => make({ fonts: [tight, { ...tight, name: 'inter tight' }] })).toThrow('already added');
    expect(() => make({ fonts: [{ ...tight, files: [{ id: '../x', weight: '400' }] }] })).toThrow();
    expect(() => make({ fonts: [{ ...tight, files: [{ id: 'x', weight: '400;' }] }] })).toThrow();
    expect(() => make({ fonts: [{ ...tight, fallback: 'Nope' }] })).toThrow();
    const site = starter();
    site.pages[0].blocks[0].typography = { heading: { font: 'Inter Tight' } };
    expect(() => parseSite(site)).toThrow('supported font');
  });
  it('limits text styles and leaves heading and body fonts to the theme', () => {
    expect(() => make({ text: { heading: { font: 'Inter' } } })).toThrow();
    expect(() => make({ text: { title: { size: 900 } } })).toThrow('between 10 and 200');
    expect(() => make({ text: { title: { weight: '700' } } })).toThrow();
  });
  it('writes variables only for what the owner chose', () => {
    expect(textVariables(defaults)).toBeUndefined();
    const css = textVariables({
      font: 'Inter',
      fonts: [brand],
      text: { title: { font: 'Đất Việt', size: 64, phone: 36, spacing: -10 }, body: { size: 18, phone: 16 } }
    });
    expect(css).toContain("--title-font:'Đất Việt', 'Lora Variable', serif");
    expect(css).toContain('--title-weight:400');
    expect(css).toContain('--title-large:64px;--title-middle:50px;--title-compact:36px');
    expect(css).toContain('--title-spacing:-0.01em');
    expect(css).not.toContain('--title-line');
    expect(css).toContain('--copy:1em');
  });
  it('offers only thicknesses that a font has', () => {
    expect(weightsOf('Inter Tight', [tight])).toHaveLength(9);
    expect(weightsOf('Đất Việt', [brand])).toEqual([400, 600]);
    expect(usualWeight('Đất Việt', [brand])).toBe(400);
    expect([usualWeight('Georgia'), usualWeight('Lora'), usualWeight('Inter')]).toEqual([500, 500, 700]);
    // The title follows the heading, unless it has a font of its own.
    const text = { heading: { weight: 300 } };
    expect(resolved({ font: 'Inter', text }, 'title').weight).toBe(300);
    expect(resolved({ font: 'Inter', text: { ...text, title: { font: 'Lora' } } }, 'title').weight).toBe(500);
  });
  it('knows which fonts a page needs and what visitors must be able to read', () => {
    const theme = { font: 'Đất Việt', fonts: [tight, brand] };
    expect(usedFonts(theme)).toEqual(['Đất Việt', 'Lora']);
    const site = make(theme);
    expect(inUse(site, 'Inter Tight')).toBe(false);
    expect(needs(site).reads.find((r) => r.source === 'studio_fonts')?.items).toEqual(['two', 'three']);
    expect(fontStack('Inter Tight', true, [tight])).toBe("'Inter Tight', sans-serif");
  });
  it('replaces a removed font everywhere', () => {
    const site = make({ font: 'Inter Tight', fonts: [tight], text: { title: { font: 'Inter Tight', weight: 300 } } });
    site.pages[1].blocks[1].typography = { text: { font: 'Inter Tight' } };
    replaceFont(site, 'Inter Tight', 'Lexend');
    const next = parseSite(site);
    expect(JSON.stringify(next)).not.toContain('Inter Tight');
    expect(next.theme).toMatchObject({ font: 'Lexend', text: { title: { font: 'Lexend' } } });
  });
  it('keeps the fonts when a palette replaces the theme', () => {
    const { theme } = make({ font: 'Inter Tight', fonts: [tight], text: { body: { line: 170 } } });
    const next = repaint(theme, themes.Cobalt);
    expect(next).toMatchObject({ font: 'Manrope', look: 2, fonts: [tight], text: { body: { line: 170 } } });
    expect(repaint(undefined, themes.Cobalt)).toEqual(themes.Cobalt);
  });
  it('reads the name and thickness from a file name', () => {
    expect(nameFrom('BrandSans-SemiBold.woff2')).toBe('Brand Sans');
    expect(nameFrom('InterTight[wght].ttf')).toBe('Inter Tight');
    expect(
      ['A-Light.ttf', 'A-ExtraLight.ttf', 'A-SemiBold.otf', 'A-Bold.woff', 'A-Regular.woff2', 'a-500.woff2', 'A[wght].ttf', 'A-VariableFont.ttf'].map(weightFrom)
    ).toEqual(['300', '200', '600', '700', '400', '500', '100 900', '100 900']);
  });
});
