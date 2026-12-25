import { describe, expect, it } from 'vitest';
import { contrast, defaults } from './catalog';
import { actionsFor, address, parseActions } from './buttons';
import { row } from './grid';
import { band, basics, darkColors, joined, paint, palette, parseBand, tones, versions } from './look';
import { darkParts, followTheme } from './darkcheck';
import { withDarkPicture, withSwitch } from './lookswitch';
import { own, ownRules } from './own';
import { editableSite, makePage, parseSite, section, starter } from './site';
import { upgrade } from './upgrade';
import { themes } from './visual';

describe('section styles', () => {
  it('keeps text and buttons readable on every theme and background', () => {
    for (const theme of [defaults, ...Object.values(themes)])
      for (const tone of tones) {
        const p = palette(theme, { tone, color: '#ffe08a' });
        const where = theme.accent + ' ' + tone;
        expect(contrast(p.grounds[0], p.text), where).toBeGreaterThanOrEqual(4.5);
        expect(contrast(p.grounds[0], p.muted), where).toBeGreaterThanOrEqual(4.5);
        expect(contrast(p.card, p.text), where).toBeGreaterThanOrEqual(4.5);
        expect(contrast(p.button, p.label), where).toBeGreaterThanOrEqual(4.5);
      }
  });
  it('uses white text on images and gradients only when it reads well', () => {
    expect(palette(defaults, { image: 'pic' }).text).toBe('#ffffff');
    const light = palette(defaults, { tone: 'custom', color: '#ffe08a', to: '#ff9f7a' });
    for (const bg of ['#ffe08a', '#ff9f7a']) expect(contrast(bg, light.text)).toBeGreaterThanOrEqual(4.5);
  });
  it('chooses defaults from the widgets and lets saved choices win', () => {
    const grid = row([12], 1);
    expect(band(grid, [section('Header')]).space).toBe('none');
    expect(band(grid, [section('Call to action')]).tone).toBe('accent');
    expect(band({ ...grid, band: { tone: 'ink' } }, [section('Hero')])).toEqual({
      tone: 'ink',
      space: 'medium'
    });
  });
  it('shares one gap only between plain sections of the same color', () => {
    const paper = { tone: 'paper', space: 'medium' } as const;
    expect(joined(paper, paper)).toBe(true);
    expect(joined(undefined, paper)).toBe(false);
    expect(joined({ ...paper, tone: 'accent' }, paper)).toBe(false);
    expect(joined({ ...paper, image: 'pic' }, paper)).toBe(false);
  });
  it('rejects unsafe values', () => {
    for (const bad of [
      { tone: 'red' },
      { color: 'url(x)' },
      { image: '../x' },
      { shade: 10 },
      { space: '9px' },
      []
    ])
      expect(() => parseBand(bad)).toThrow();
    expect(parseBand({})).toBeUndefined();
  });
});

describe('buttons', () => {
  it('accepts pages, sections, web, email and phone targets', () => {
    const list = parseActions([
      { label: 'Web', kind: 'web', to: 'https://example.org/a' },
      { label: 'Mail', kind: 'email', to: 'hi@example.org' },
      { label: 'Call', kind: 'phone', to: '+1 555 010 0000', outline: true }
    ])!;
    const href = (id: string) => '/' + id;
    expect(list.map((a) => address(a, href))).toEqual([
      'https://example.org/a',
      'mailto:hi@example.org',
      'tel:+15550100000'
    ]);
    expect(address({ label: 'x', kind: 'section', to: 'prices' }, href)).toBe('#prices');
  });
  it('rejects scripts, plain HTTP, mail headers and more than three buttons', () => {
    const one = (kind: string, to: string) => () => parseActions([{ label: 'x', kind, to }]);
    expect(one('web', 'javascript:alert(1)')).toThrow();
    expect(one('web', 'http://example.org')).toThrow();
    expect(one('email', 'a@b.co?bcc=x@y.co')).toThrow();
    expect(one('section', '"><script>')).toThrow();
    expect(() => parseActions(Array(4).fill({ label: 'x', kind: 'email', to: 'a@b.co' }))).toThrow();
  });
  it('falls back to page links until buttons are chosen', () => {
    const page = starter().pages[0];
    const [hero, , newsletter] = page.blocks;
    expect(actionsFor(hero, page).map((a) => a.label)).toEqual(['Explore guides']);
    expect(actionsFor(newsletter, page).map((a) => a.label)).toEqual(['Subscribe']);
    expect(actionsFor({ ...hero, buttons: [] }, page)).toEqual([]);
  });
  it('drops buttons whose page or section was removed', () => {
    const site = editableSite(upgrade(starter(), 'Kyoto'));
    const [home, guides] = site.pages;
    const hero = home.blocks[1];
    hero.buttons = [
      { label: 'Guides', kind: 'page', to: guides.id },
      { label: 'Below', kind: 'section', to: home.blocks[2].nodeId! },
      { label: 'Mail', kind: 'email', to: 'hi@example.org' }
    ];
    expect(editableSite(site).pages[0].blocks[1].buttons).toHaveLength(3);
    site.pages.splice(1, 1);
    for (const p of site.pages) p.links = p.links.filter((l) => l.to !== guides.id);
    home.blocks[2].nodeId = 'replaced';
    expect(editableSite(site).pages[0].blocks[1].buttons?.map((b) => b.label)).toEqual(['Mail']);
    // Documents that skip the editor are still checked.
    expect(() => parseSite(site)).toThrow('existing page');
  });
});

describe('upgrade', () => {
  it('leaves existing websites alone until asked', () => {
    const site = starter();
    expect(site.version).toBe(2);
    expect(site.theme).toBeUndefined();
    const themed = parseSite({ ...site, theme: themes.Indigo });
    expect(themed.version).toBe(4);
    expect(themed.theme).not.toHaveProperty('look');
  });
  it('adds shared navigation once and keeps the original content', () => {
    const site = starter();
    const next = upgrade(site, 'Kyoto');
    expect(next.version).toBe(8);
    expect(site.theme).toBeUndefined();
    next.pages.forEach((p, i) => {
      expect(p.blocks[0]).toMatchObject({ kind: 'Header', heading: 'Kyoto' });
      expect(p.blocks.at(-1)?.kind).toBe('Footer');
      expect(p.blocks.slice(1, -1)).toEqual(site.pages[i].blocks);
      expect(p.links).toEqual(site.pages[i].links);
    });
    expect(upgrade(next, 'Kyoto')).toEqual(next);
  });
  it('keeps navigation that is already there', () => {
    const page = makePage('Home', '/', 0);
    page.blocks.unshift(section('Menu'));
    page.grids.unshift(row([12], 1));
    const next = upgrade({ version: 4, pages: [page] }, 'Kyoto');
    expect(next.pages[0].blocks.map((b) => b.kind)).toEqual(['Menu', 'Hero']);
  });
});

describe('light and dark', () => {
  const look = 2 as const;
  it('makes dark colors that read well on every section', () => {
    const odd = { ...defaults, accent: '#ffee00', paper: '#8a8a8a', ink: '#000000' };
    const dusty = { ...defaults, paper: '#c8c8c8', ink: '#777777' };
    for (const theme of [defaults, odd, dusty, ...Object.values(themes)]) {
      const dark = { ...theme, ...darkColors(theme) };
      for (const tone of tones) {
        const p = palette(dark, { tone, color: '#ffe08a' }, true);
        const where = theme.accent + ' ' + tone;
        expect(contrast(p.grounds[0], p.text), where).toBeGreaterThanOrEqual(4.5);
        expect(contrast(p.grounds[0], p.muted), where).toBeGreaterThanOrEqual(4.5);
        expect(contrast(p.button, p.label), where).toBeGreaterThanOrEqual(4.5);
      }
      // A dark section stays dark.
      expect(contrast(palette(dark, { tone: 'ink' }, true).grounds[0], '#ffffff')).toBeGreaterThan(12);
    }
    // A website that is dark already stays as it is.
    expect(darkColors(themes.Midnight)).toMatchObject({ paper: themes.Midnight.paper });
  });
  it('changes nothing for websites with one look', () => {
    expect(paint({ ...defaults, look }, {})).not.toContain('light-dark');
    expect(versions({ ...defaults, mode: 'switch' })).toHaveLength(1);
    const dark = { accent: '#abcdef', paper: '#010203', ink: '#fefefe' };
    expect(basics({ ...defaults, look, mode: 'dark', dark })['--paper']).toBe('#010203');
  });
  it('gives old browsers the light version', () => {
    const name = own(paint({ ...defaults, look, mode: 'device' }, { tone: 'custom', color: '#ffe08a', to: '#ff9f7a' }))!;
    const css = ownRules([name]);
    const [light, both] = css.split('@supports');
    expect(light).not.toContain('light-dark');
    expect(light).toContain('linear-gradient(135deg, #ffe08a, #ff9f7a)');
    expect(both).toContain('light-dark(');
  });
  it('is part of the document, with a version that older editors do not open', () => {
    const doc = upgrade(starter(), 'Kyoto');
    expect(parseSite(doc).version).toBeLessThan(25);
    const theme = { ...doc.theme!, mode: 'switch' as const, buttons: { shape: 'pill' as const } };
    expect(parseSite({ ...doc, theme })).toMatchObject({ version: 25, theme: { mode: 'switch', buttons: { shape: 'pill' } } });
    for (const bad of [{ mode: 'dusk' }, { dark: { paper: '#000000' } }, { buttons: { shape: 'star' } }])
      expect(() => parseSite({ ...doc, theme: { ...doc.theme, ...bad } })).toThrow();
  });
  it('finds what does not change with the dark version', () => {
    const doc = upgrade(starter(), 'Kyoto');
    const [home] = doc.pages;
    home.blocks = [
      { ...section('Logo'), image: 'logo' },
      { ...section('Heading'), typography: { heading: { color: '#17232d', bold: true } } },
      { ...section('Text'), color: '#ffdf4a', settings: { override: true }, responsive: { Desktop: { ink: '#17232d' } } }
    ];
    home.grids = home.blocks.map(() => row([12], 1));
    doc.pages = [home];
    expect(darkParts(doc)).toEqual([]);
    doc.theme = { ...doc.theme!, mode: 'device' };
    const found = darkParts(doc);
    expect(found.map((f) => f.kind)).toEqual(['logo', 'words', 'ground']);
    const fixed = followTheme(doc, found[1]);
    expect(fixed.pages[0].blocks[1].typography).toEqual({ heading: { bold: true } });
    expect(darkParts(fixed).map((f) => f.kind)).toEqual(['logo', 'ground']);
  });
  it('adds the button and the dark logo to what a theme drew', () => {
    const place = '<nav></nav><theme-switch data-x=""></theme-switch>';
    expect(withSwitch(place, true, true)).toMatch(/^<nav><\/nav><button [^>]*data-look-switch/);
    expect(withSwitch(place, false, true)).toBe('<nav></nav>');
    expect(withSwitch('<nav></nav>', true, true)).toContain('theme-row');
    expect(withSwitch('<p></p>', true, false)).toBe('<p></p>');
    const two = withDarkPicture('<img class="a" src="/a.png" srcset="/a.png 1w" alt="A"><img src="/b.png">', '/a.png', { src: '/c.png' });
    expect(two).toBe('<img class="theme-light a" src="/a.png" srcset="/a.png 1w" alt="A"><img class="theme-dark a" src="/c.png" alt="A"><img src="/b.png">');
  });
});
