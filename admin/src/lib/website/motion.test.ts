import { describe as suite, expect, it } from 'vitest';
import { allowed, counted, frames } from './animate';
import { describe, describeRules, newMotion, parseMotions, parseRules, starts, type Motion } from './motion';
import { generated, parseSite, section, starter, summary } from './site';

const slide: Motion = { effect: 'slide', when: 'view', repeat: 'once', side: 'up' };
const winter = { on: ['Phone' as const], from: '2026-12-24T00:00:00Z', until: '2027-01-03T00:00:00Z' };

suite('animation settings', () => {
  it('keeps checked settings and drops everything else', () => {
    expect(parseMotions([{ ...slide, time: 800, script: 'alert(1)', rules: { on: ['Phone'], x: 1 } }])).toEqual([
      { ...slide, time: 800, rules: { on: ['Phone'] } }
    ]);
    expect(parseMotions(undefined)).toBeUndefined();
    expect(parseMotions([])).toBeUndefined();
  });
  it('refuses unknown effects, impossible starts and extreme values', () => {
    for (const bad of [
      { ...slide, effect: 'explode' },
      { ...slide, effect: 'constructor' },
      { ...slide, when: 'never' },
      { ...slide, repeat: 'forever' },
      { ...slide, side: 'inwards' },
      { ...slide, time: 90000 },
      { ...slide, distance: 1.5 },
      { effect: 'parallax', when: 'load' },
      { effect: 'count', when: 'scroll' }
    ])
      expect(() => parseMotions([bad])).toThrow();
    expect(() => parseMotions([slide, slide, slide, slide])).toThrow('up to 3');
    expect(starts('parallax')).toEqual(['scroll']);
  });
  it('checks conditions', () => {
    expect(parseRules({})).toBeUndefined();
    expect(parseRules({ on: ['Phone', 'Tablet', 'Desktop'] })).toBeUndefined();
    expect(parseRules({ campaign: ' winter-sale ' })).toEqual({ campaign: 'winter-sale' });
    for (const bad of [
      { on: [] },
      { campaign: '"><script>' },
      { visitor: 'admin' },
      { from: 'soon' },
      { from: winter.until, until: winter.from }
    ])
      expect(() => parseRules(bad)).toThrow();
  });
  it('raises the document version only for websites that use them', () => {
    const site = starter();
    expect(site.version).toBeLessThan(11);
    const moving = structuredClone(site);
    moving.pages[0].blocks[0].motions = [slide];
    expect(parseSite(moving).version).toBe(11);
    const shown = structuredClone(site);
    shown.pages[0].blocks[0].show = winter;
    expect(parseSite(shown).pages[0].blocks[0].show).toEqual(winter);
    expect(parseSite(shown).version).toBe(11);
    const visits = parseSite({ ...site, visits: true });
    expect(visits.version).toBe(11);
    expect(summary(site, visits)).toEqual(['Remember returning visitors']);
    expect(parseSite(visits)).toEqual(visits);
  });
  it('starts with a fitting animation', () => {
    expect(newMotion('Stats').effect).toBe('count');
    expect(parseMotions([newMotion('Text')])).toEqual([newMotion('Text')]);
    expect(generated({ kind: 'Text', motions: [slide] }).motions).toBeUndefined();
    expect(section('Text').motions).toBeUndefined();
  });
  it('reads as one sentence', () => {
    expect(describe({ ...slide, rules: { on: ['Phone'] } }, false)).toBe(
      'Slide in when it scrolls into view, only on phones.'
    );
    // Without the marker the condition has no effect, so the sentence leaves it out.
    expect(describeRules({ visitor: 'returning' }, false)).toBe('');
    expect(describeRules({ visitor: 'returning' }, true)).toBe('only for returning visitors');
  });
});

suite('conditions', () => {
  const now = Date.parse('2026-12-28T12:00:00Z');
  it('needs every condition to be true', () => {
    expect(allowed(undefined, {})).toBe(true);
    expect(allowed(winter, { screen: 'Phone', now })).toBe(true);
    expect(allowed(winter, { screen: 'Desktop', now })).toBe(false);
    expect(allowed(winter, { screen: 'Phone', now: Date.parse(winter.until) })).toBe(false);
    expect(allowed({ campaign: 'Sale' }, { campaign: 'sale', now })).toBe(true);
    expect(allowed({ campaign: 'Sale' }, { campaign: '', now })).toBe(false);
  });
  it('ignores the visitor condition while nobody may be remembered', () => {
    expect(allowed({ visitor: 'returning' }, { now })).toBe(true);
    expect(allowed({ visitor: 'returning' }, { now, visitor: 'first' })).toBe(false);
  });
});

suite('playing', () => {
  it('counts in the style of the original number', () => {
    const half = (s: string) => counted(s, 0.5);
    expect(half('120')).toBe('60');
    expect(half('1,200+')).toBe('600+');
    expect(half('4,000,000')).toBe('2,000,000');
    expect(half('2.400.000 ₫')).toBe('1.200.000 ₫');
    expect(half('1,234.50')).toBe('617.25');
    expect(half('4.9/5')).toBe('2.5/5');
    expect(half('$29 / month')).toBe('$15 / month');
    expect(half('No number')).toBe('No number');
    for (const text of ['120', '1,200+', '2.400.000 ₫', '1,234.50', '4.9/5', '007'])
      expect(counted(text, 1)).toBe(text === '007' ? '7' : text);
  });
  it('ends every effect at the normal position', () => {
    for (const effect of ['fade', 'slide', 'zoom', 'focus', 'flip', 'reveal'] as const)
      expect([frames({ ...slide, effect }).opacity].flat().at(-1)).toBe(1);
    expect(frames({ ...slide, side: 'left', distance: 80 }).translate).toEqual(['80px 0', '0 0']);
    expect(frames({ ...slide, side: 'down' }).translate).toEqual(['0 -40px', '0 0']);
  });
});
