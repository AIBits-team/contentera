import { it, expect } from 'vitest';
import { defaults, contrast, theme, options } from './catalog';
import { generated, starter, section, parseSite, kinds, parseBlock, summary } from './site';
it.each(kinds)('validates the %s defaults', (kind) =>
  expect(parseBlock(section(kind))).toEqual(section(kind))
);
it('upgrades only documents using the new features', () => {
  const before = starter(),
    s = parseSite(before);
  expect(s.version).toBe(2);
  s.theme = { ...defaults };
  s.pages[0].blocks[0] = section('Tabs');
  const next = parseSite(s);
  expect(next.version).toBe(4);
  expect(parseSite(next)).toEqual(next);
  expect(summary(before, next)).toContain('Update site theme');
});
it('bounds all style and data inputs', () => {
  expect(() => theme({ ...defaults, accent: 'url(x)' })).toThrow();
  expect(() => theme({ ...defaults, font: 'bad' })).toThrow();
  expect(() => theme({ ...defaults, width: 99999 })).toThrow();
  expect(() => options({ entries: [{ label: 'link', url: 'javascript:alert(1)' }] })).toThrow();
  expect(() => options({ source: '../secret' })).toThrow();
  expect(() => options({ entries: Array(25).fill({ label: 'x' }) })).toThrow();
  expect(options({ html: 'ignored', script: 'ignored' })).toEqual({});
  expect(contrast('#ffffff', '#000000')).toBeCloseTo(21);
});
it('detaches saved components', () => {
  const s = starter();
  s.widgets = [{ name: 'Global', block: { ...section('Header'), settings: { shared: 'x', revision: 2 } } }];
  expect(parseSite(s).widgets?.[0].block.settings).toEqual({});
});

it('limits code widgets to static formatting', () => {
  const b = section('HTML and CSS');
  expect(() => parseBlock({ ...b, text: '<script>bad()</script>' })).toThrow();
  expect(() => parseBlock({ ...b, text: '<div onclick="bad()">test</div>' })).toThrow();
  expect(() => parseBlock({ ...b, text: '<style>@import "remote";</style>' })).toThrow();
});
it('normalizes AI colors and keeps external destinations out of generated entries', () => {
  const b = generated({
    kind: 'features',
    color: 'blue',
    settings: { source: 'secret', entries: [{ label: 'Example', url: 'https://example.org' }] }
  });
  expect(b.color).toEqual('#ffffff');
  expect(b.settings?.source).toBeUndefined();
  expect(b.settings?.entries?.[0].url).toBe('');
  expect(generated({ kind: 'Card', color: '123abc' }).color).toBe('#123abc');
});
