import { describe, expect, it } from 'vitest';
import { defaults } from './catalog';
import { row } from './grid';
import { parseSite, section, starter, type Site } from './site';
import { upgrade } from './upgrade';
import {
  drawnBy, onlyIn, ownSection, parseManifest, parsePackage, useStandard, useTheme, withoutHidden, type PackFonts, type ThemeManifest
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
const links = { href: (id: string) => '/' + id, picture: (id: string) => ({ src: '/media/' + id, alt: 'Library' }) };

describe('theme.json', () => {
  it('names what is wrong for the author', () => {
    const wrong = (change: object, message: RegExp) => expect(() => parseManifest({ ...json, ...change })).toThrow(message);
    wrong({ id: 'Field Notes' }, /small letters/);
    wrong({ version: '1.2' }, /three numbers/);
    wrong({ colour: 1 }, /cannot have "colour"/);
    wrong({ colors: { ...json.colors, main: 'blue' } }, /color main/);
    wrong({ fonts: { text: 'Comic Sans' } }, /font that websites do not have/);
    wrong({ sections: {} }, /1 to 40 sections/);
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
    const used = parseSite(useTheme(before, manifest, fonts));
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
    const used = useTheme(site(), manifest, fonts);
    used.theme!.accent = '#00aa00';
    const next = useTheme(used, { ...manifest, version: '1.3.0' }, fonts);
    expect(next.theme!.accent).toBe('#00aa00');
    expect(next.package).toMatchObject({ version: '1.3.0', before: { accent: defaults.accent } });
  });
  it('gives each section its words and settings', () => {
    const page = useTheme(site(), manifest, fonts).pages[0];
    const hero = page.blocks.findIndex((b) => b.kind === 'Hero');
    page.blocks[hero] = { ...page.blocks[hero], image: 'pic', themed: { 'field-notes': { kicker: 'No. 12', picture: 'Up' }, other: { a: 'b' } } };
    const [{ i, name, props }] = drawnBy(manifest, page, links);
    expect([i, name]).toEqual([hero, 'Hero']);
    // A choice that the theme no longer has goes back to its first option.
    expect(props).toMatchObject({ level: 1, heading: 'Kyoto, slowly.', image: { src: '/media/pic' }, fields: { kicker: 'No. 12', picture: 'Right' } });
    expect(props.buttons[0]).toMatchObject({ label: 'Explore guides', href: '/' + page.links[0].to });
  });
  it('hides sections of another theme from visitors and keeps them in the draft', () => {
    const used = useTheme(site(), manifest, fonts);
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
    const used: Site = useTheme(site(), manifest, fonts);
    expect(() => parseSite({ ...used, engine: undefined })).toThrow(/Astro/);
    expect(() => parsePackage({ id: '../x', version: '1.0.0', name: 'x' }, (t) => t as never)).toThrow(/installed theme/);
    expect(() => parseSite({ ...used, pages: [{ ...used.pages[0], links: [], blocks: [{ ...section('Hero'), themed: { a: { b: 5 } } }], grids: [row([12], 1)] }] })).toThrow();
  });
});
