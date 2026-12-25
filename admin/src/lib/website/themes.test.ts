import { describe, expect, it } from 'vitest';
import { defaults } from './catalog';
import { row } from './grid';
import { asks, codes, signature, uses as outsideUses, withoutOutside } from './connections';
import { parseSite, section, starter, summary, type Site } from './site';
import { upgrade } from './upgrade';
import { themes } from './visual';
import {
  allowScripts, borrowed, drawnBy, lostIn, newer, onlyIn, ownSection, parseManifest, parsePackage, useStandard, useTheme, withoutHidden, type Keep, type PackFonts, type ThemeManifest, type ThemeScript
} from './themes';

const json = {
  id: 'field-notes',
  name: 'Field Notes',
  version: '1.2.0',
  author: 'Contentera',
  license: 'Apache-2.0',
  description: 'Calm and ruled.',
  colors: { main: '#1f5f8b', paper: '#fbfcfd', text: '#17232d' },
  fonts: { headings: { name: 'Newsreader', kind: 'serif', files: [{ file: 'assets/n.woff2', weight: '200 800' }] }, text: 'Inter' },
  sections: {
    Hero: {
      replaces: 'Hero',
      fields: {
        kicker: { type: 'text', label: 'Small line above', default: 'Note' },
        picture: { type: 'choice', label: 'Picture', options: ['Right', 'Left', 'None'] }
      }
    },
    Itinerary: { label: 'Itinerary', parts: ['heading', 'entries'], start: { heading: 'The day', entries: [{ label: '9:00', detail: 'Tea' }] } }
  }
};
const manifest = parseManifest(json) as ThemeManifest;
const fonts: PackFonts = {
  headings: 'Newsreader',
  text: 'Inter',
  list: [{ name: 'Newsreader', kind: 'serif', files: [{ id: 'theme--field-notes--0123456789ab', weight: '200 800' }] }],
  items: {}
};
const site = () => upgrade(starter(), 'Kyoto');
const use = (input: Site, manifest: ThemeManifest, fonts: PackFonts, keep?: Keep, scripts: ThemeScript[] = []) => useTheme(input, { manifest, fonts, scripts }, keep);
const drawing = (manifest: ThemeManifest) => ({ manifest, scripts: [], uses: {} });
const links = { href: (id: string) => '/' + id, picture: (id: string) => ({ src: '/media/' + id, alt: 'Library' }) };

describe('theme.json', () => {
  it('may say what is new and bring shapes', () => {
    const read = parseManifest({ ...json, changes: ['Larger pictures'], shapes: { corners: 0, shadow: 12 } });
    expect(read).toMatchObject({ changes: ['Larger pictures'], shapes: { corners: 0, shadow: 12 } });
    expect(manifest).toMatchObject({ changes: [], shapes: {} });
  });
  it('may bring dark colors and settings for the whole website', () => {
    const dark = { main: '#7fb4d8', paper: '#0f171d', text: '#edf2f5' };
    const settings = { lines: { type: 'choice', label: 'Lines', options: ['Thin', 'None'] } };
    const rich = parseManifest({ ...json, colors: { ...json.colors, dark }, settings });
    const used = use({ ...site(), theme: { ...site().theme!, mode: 'switch' } }, rich, fonts);
    expect(used.theme).toMatchObject({ mode: 'switch', dark: { accent: '#7fb4d8', paper: '#0f171d', ink: '#edf2f5' } });
    expect(useStandard(used).theme).toMatchObject({ mode: 'switch' });
    expect(useStandard(used).theme!.dark).toBeUndefined();
    used.package!.settings = { lines: 'None' };
    used.theme!.buttons = { style: 'outlined' };
    const doc = parseSite(used);
    expect(doc.version).toBe(25);
    expect(drawnBy(drawing(rich), doc.pages[0], { ...links, site: doc })[0].props).toMatchObject({ settings: { lines: 'None' }, buttonStyle: 'outlined' });
    expect(lostIn(doc, rich, manifest)).toEqual([{ setting: 'Lines', pages: [] }]);
    expect(use(doc, { ...rich, version: '1.3.0' }, fonts).package!.settings).toEqual({ lines: 'None' });
    expect(() => parseManifest({ ...json, colors: { ...json.colors, dark: { ...dark, text: 'white' } } })).toThrow(/color text in the dark colors/);
    expect(() => parseManifest({ ...json, settings: { Lines: settings.lines } })).toThrow(/small letter/);
  });
  it('names what is wrong for the author', () => {
    const wrong = (change: object, message: RegExp) => expect(() => parseManifest({ ...json, ...change })).toThrow(message);
    wrong({ id: 'Field Notes' }, /small letters/);
    wrong({ version: '1.2' }, /three numbers/);
    wrong({ shapes: { corners: 41 } }, /shape corners must be a number from 0 to 40/);
    wrong({ shapes: { round: 1 } }, /cannot have "round"/);
    wrong({ changes: 'New' }, /list of up to 12 texts/);
    wrong({ changes: ['x'.repeat(161)] }, /up to 160/);
    wrong({ colour: 1 }, /cannot have "colour"/);
    wrong({ colors: { ...json.colors, main: 'blue' } }, /color main/);
    wrong({ fonts: { text: 'Comic Sans' } }, /font that websites do not have/);
    wrong({ sections: Object.fromEntries(Array.from({ length: 41 }, (_, i) => ['A' + i, {}])) }, /up to 40 sections/);
    wrong({ sections: { hero: {} } }, /capital letter/);
    wrong({ sections: { A: { replaces: 'Contact' } } }, /cannot draw/);
    wrong({ sections: { A: { replaces: 'Hero' }, B: { replaces: 'Hero' } } }, /Two sections replace/);
    wrong({ sections: { A: { fields: { x: { type: 'choice', label: 'X', options: ['One'] } } } } }, /2 to 12 options/);
    wrong({ sections: { A: { fields: { x: { type: 'color', label: 'X' } } } } }, /needs the type/);
    wrong({ sections: { A: { fields: { __proto__x: { type: 'text', label: 'X' } } } } }, /small letter/);
  });
});
describe('a website with a theme', () => {
  it('changes only colors and fonts, and gets them back', () => {
    const before = site();
    before.theme = { ...before.theme!, accent: '#aa0000', font: 'Lora' };
    const used = parseSite(use(before, manifest, fonts));
    expect(used).toMatchObject({ version: 24, engine: 'astro', package: { id: 'field-notes', version: '1.2.0', name: 'Field Notes' } });
    expect(used.theme).toMatchObject({ accent: '#1f5f8b', font: 'Newsreader', body: 'Inter', width: defaults.width });
    expect(used.pages).toEqual(parseSite(before).pages);
    used.pages[0].blocks[1].typography = { heading: { font: 'Newsreader' } };
    const back = parseSite(useStandard(used));
    expect(back.package).toBeUndefined();
    expect(back.theme).toEqual(parseSite(before).theme);
    expect(back.pages[0].blocks[1].typography?.heading?.font).toBe('Lora');
  });
  it('keeps the colors of the owner when only the version changes', () => {
    const used = use(site(), manifest, fonts);
    used.theme!.accent = '#00aa00';
    const next = use(used, { ...manifest, version: '1.3.0' }, fonts);
    expect(next.theme!.accent).toBe('#00aa00');
    expect(next.package).toMatchObject({ version: '1.3.0', before: { accent: defaults.accent } });
  });
  it('keeps colors, fonts and shapes that the owner wants to keep', () => {
    const before = site();
    before.theme = { ...before.theme!, accent: '#aa0000', font: 'Lora', radius: 21 };
    const square = { ...manifest, shapes: { corners: 0 } };
    expect(use(before, square, fonts).theme).toMatchObject({ accent: '#1f5f8b', font: 'Newsreader', radius: 0, space: before.theme.space });
    const used = parseSite(use(before, square, fonts, { colors: true, fonts: true, shapes: true }));
    expect(used.theme).toMatchObject({ accent: '#aa0000', font: 'Lora', radius: 21 });
    expect([borrowed(used.theme), borrowed(use(before, square, fonts).theme)]).toEqual([false, true]);
    used.theme!.accent = '#00aa00';
    expect(useStandard(used, { colors: true }).theme).toMatchObject({ accent: '#00aa00', font: 'Lora', radius: 21 });
    // The font belongs to the theme, so it cannot stay.
    expect(useStandard(use(before, square, fonts), { fonts: true }).theme!.font).toBe('Lora');
  });
  it('gives the standard design another look and leaves sizes alone', () => {
    const before = site();
    before.theme = { ...before.theme!, width: 1300, accent: '#aa0000' };
    const { Indigo } = themes;
    const next = parseSite(useStandard(use(before, manifest, fonts), {}, Indigo));
    expect(next.package).toBeUndefined();
    expect(next.theme).toMatchObject({ accent: Indigo.accent, paper: Indigo.paper, font: Indigo.font, radius: Indigo.radius, width: 1300 });
    expect(useStandard(before, { colors: true }, Indigo).theme).toMatchObject({ accent: '#aa0000', radius: Indigo.radius });
  });
  it('knows the version before an update, and forgets it on the way back', () => {
    expect([newer('1.10.0', '1.9.9'), newer('1.2.0', '1.2.0'), newer('1.2.0', '2.0.0')]).toEqual([true, false, false]);
    const used = use(site(), manifest, fonts);
    const updated = parseSite(use(used, { ...manifest, version: '1.3.0' }, fonts));
    expect(updated.package!.from).toMatchObject({ version: '1.2.0', on: expect.stringMatching(/^\d{4}-\d\d-\d\d$/) });
    expect(parseSite(use(updated, manifest, fonts))).toEqual(parseSite(used));
    expect(() => parseSite({ ...updated, package: { ...updated.package!, from: { version: 'x', on: 'y' } } })).toThrow(/Invalid update/);
  });
  it('replaces a font that the next version no longer brings', () => {
    const used = use(site(), manifest, fonts);
    const next = parseSite(use(used, { ...manifest, version: '1.3.0' }, { headings: 'Lora', text: 'Inter', list: [], items: {} }));
    expect(next.theme!.font).toBe('Lora');
    expect(next.theme!.fonts).toBeUndefined();
  });
  it('names settings and sections that the next version drops, only when somebody used them', () => {
    const used = use(site(), manifest, fonts);
    const { Hero } = manifest.sections;
    const next = { ...manifest, version: '2.0.0', sections: { Hero: { ...Hero, fields: { picture: Hero.fields.picture } } } };
    expect(lostIn(used, manifest, next)).toEqual([]);
    const [home] = used.pages;
    home.blocks.find((b) => b.kind === 'Hero')!.themed = { 'field-notes': { kicker: 'No. 12' } };
    home.blocks.push(ownSection(manifest, 'Itinerary'));
    home.grids.push(row([12], 1));
    expect(lostIn(used, manifest, next)).toEqual([
      { section: 'Hero', setting: 'Small line above', pages: ['Home'] },
      { section: 'Itinerary', pages: ['Home'] }
    ]);
    expect(lostIn(used, manifest, manifest)).toEqual([]);
  });
  it('gives each section its words and settings', () => {
    const page = use(site(), manifest, fonts).pages[0];
    const hero = page.blocks.findIndex((b) => b.kind === 'Hero');
    page.blocks[hero] = { ...page.blocks[hero], image: 'pic', themed: { 'field-notes': { kicker: 'No. 12', picture: 'Up' }, other: { a: 'b' } } };
    const [{ i, name, props }] = drawnBy(drawing(manifest), page, { ...links, site: {} });
    expect([i, name]).toEqual([hero, 'Hero']);
    // A choice that the theme no longer has goes back to its first option.
    expect(props).toMatchObject({ level: 1, heading: 'Kyoto, slowly.', image: { src: '/media/pic' }, fields: { kicker: 'No. 12', picture: 'Right' } });
    expect(props.buttons[0]).toMatchObject({ label: 'Explore guides', href: '/' + page.links[0].to });
  });
  it('hides sections of another theme from visitors and keeps them in the draft', () => {
    const used = use(site(), manifest, fonts);
    const [home] = used.pages;
    home.blocks.push(ownSection(manifest, 'Itinerary'));
    home.grids.push(row([12], 1));
    const doc = parseSite(used);
    expect(doc.pages[0].blocks.at(-1)).toMatchObject({ kind: 'Theme section', heading: 'The day', own: { theme: 'field-notes', name: 'Itinerary' } });
    expect(withoutHidden(doc, doc.pages[0], manifest)).toBe(doc.pages[0]);
    const back = parseSite(useStandard(doc));
    expect(onlyIn(back, 'field-notes')).toHaveLength(1);
    const seen = withoutHidden(back, back.pages[0]);
    expect(seen.blocks).toHaveLength(back.pages[0].blocks.length - 1);
    expect(seen.grids).toHaveLength(back.pages[0].grids.length - 1);
    // The theme of another version may have dropped the section.
    const sections = Object.fromEntries(Object.entries(manifest.sections).filter(([name]) => name !== 'Itinerary'));
    expect(withoutHidden(doc, doc.pages[0], { ...manifest, sections }).blocks).toHaveLength(seen.blocks.length);
  });
  it('refuses a theme without what it needs', () => {
    const used: Site = use(site(), manifest, fonts);
    expect(() => parseSite({ ...used, engine: undefined })).toThrow(/Astro/);
    expect(() => parsePackage({ id: '../x', version: '1.0.0', name: 'x' }, (t) => t as never)).toThrow(/installed theme/);
    expect(() => parseSite({ ...used, pages: [{ ...used.pages[0], links: [], blocks: [{ ...section('Hero'), themed: { a: { b: 5 } } }], grids: [row([12], 1)] }] })).toThrow();
  });
});

describe('scripts of a theme', () => {
  const about = { 'parts/Viewer.astro': { label: 'Picture viewer', does: 'Opens a picture large' }, 'parts/Planner.svelte': { label: 'Day planner', does: 'Ticks off stops' } };
  const rich = parseManifest({ ...json, scripts: about });
  const scripts: ThemeScript[] = Object.entries(about).map(([file, words], i) => ({ file, ...words, code: 'x', size: 1, digest: String(i).repeat(64) }));
  const uses = { Hero: ['parts/Viewer.astro'], Itinerary: ['parts/Viewer.astro', 'parts/Planner.svelte'] };
  const changed = scripts.map((s) => (s.label === 'Day planner' ? { ...s, digest: 'f'.repeat(64) } : s));
  it('have a name and a sentence in theme.json', () => {
    expect(rich.scripts).toEqual(about);
    expect(manifest.scripts).toEqual({});
    for (const [wrong, says] of [
      [{ 'parts/A.astro': { label: 'A' } }, /What parts\/A\.astro does/],
      [{ 'parts/A.ts': { label: 'A', does: 'B' } }, /must be an \.astro or \.svelte file/],
      [{ '../A.astro': { label: 'A', does: 'B' } }, /must be an/],
      [{ 'parts/A.astro': { label: 'A', does: 'B', safe: true } }, /cannot have "safe"/]
    ] as const)
      expect(() => parseManifest({ ...json, scripts: wrong })).toThrow(says);
  });
  it('are off until somebody allows them, and publishing names each one', () => {
    const used = parseSite(use(site(), rich, fonts, {}, scripts));
    expect(used.package!.scripts).toBeUndefined();
    expect(codes(used)).toEqual([]);
    const on = parseSite(allowScripts(used, scripts));
    expect([used.version, on.version]).toEqual([24, 26]);
    expect(codes(on)[1]).toMatchObject({ name: 'Day planner', needs: [], theme: { name: 'Field Notes', version: '1.2.0', file: 'parts/Planner.svelte' } });
    expect(signature(on)).toEqual(scripts.map((s) => 'theme:field-notes:' + s.file + ':' + s.digest));
    // They bring no other addresses, and visitors need not agree to anything.
    expect([outsideUses(on), asks(on)]).toEqual([['theme', 'theme'], []]);
    expect(summary(used, on)).toEqual(['Change which scripts of the theme run']);
    expect(parseSite(withoutOutside(on))).toEqual(used);
    expect(parseSite(allowScripts(on, []))).toEqual(used);
  });
  it('tell a section only when everything that it uses is allowed', () => {
    const runs = (allowed: ThemeScript[], now = scripts) => {
      const doc = allowScripts(use(site(), rich, fonts, {}, scripts), allowed);
      const page = { ...doc.pages[0], blocks: [...doc.pages[0].blocks, ownSection(rich, 'Itinerary')] };
      return drawnBy({ manifest: rich, scripts: now, uses }, page, { ...links, site: doc }).map((s) => s.props.scripts);
    };
    expect(runs([])).toEqual([false, false]);
    expect(runs(scripts.slice(0, 1))).toEqual([true, false]);
    expect(runs(scripts)).toEqual([true, true]);
    expect(runs(scripts, changed)).toEqual([true, false]);
  });
  it('stay allowed after an update only when their code is the same', () => {
    const on = allowScripts(use(site(), rich, fonts, {}, scripts), scripts);
    on.package!.scripts!['parts/Viewer.astro'].on = '2026-01-02';
    const next = use(on, { ...rich, version: '1.3.0' }, fonts, {}, changed);
    expect(next.package!.scripts).toEqual({ 'parts/Viewer.astro': { label: 'Picture viewer', digest: scripts[0].digest, on: '2026-01-02' } });
    expect(use(on, { ...rich, id: 'other' }, fonts, {}, scripts).package!.scripts).toBeUndefined();
    expect(useStandard(on).package).toBeUndefined();
  });
  it('are refused when the saved permission is damaged', () => {
    const on = allowScripts(use(site(), rich, fonts, {}, scripts), scripts);
    for (const bad of [{ '../x.astro': { label: 'A', digest: 'a'.repeat(64), on: '2026-01-02' } }, { 'parts/A.astro': { label: 'A', digest: 'a', on: '2026-01-02' } }, { 'parts/A.astro': { label: 'A', digest: 'a'.repeat(64), on: 'today' } }])
      expect(() => parseSite({ ...on, package: { ...on.package!, scripts: bad } })).toThrow(/Invalid scripts/);
  });
});
