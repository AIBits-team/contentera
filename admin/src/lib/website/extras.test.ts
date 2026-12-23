import { describe, expect, it } from 'vitest';
import { outside } from './behaviors';
import { added, options, defaults, grows } from './catalog';
import { menuParts } from './menu';
import { messageKey } from './message';
import { mapLink, parsePlace } from './places';
import { editableSite, parseSite, section, starter, type Kind } from './site';
import { vimeoVideo } from './video';

describe('addresses of other services', () => {
  it('reads Vimeo links, also unlisted ones', () => {
    expect(vimeoVideo('https://vimeo.com/76979871')).toEqual({ id: '76979871', secret: '' });
    expect(vimeoVideo('https://vimeo.com/76979871/8272103f6e')).toEqual({ id: '76979871', secret: '8272103f6e' });
    expect(vimeoVideo('https://player.vimeo.com/video/76979871?h=8272103f6e')?.secret).toBe('8272103f6e');
    expect(vimeoVideo('https://vimeo.com/channels/staffpicks/76979871')?.id).toBe('76979871');
    for (const bad of [undefined, 'https://vimeo.com/about', 'https://vimeo.com.example.org/76979871'])
      expect(vimeoVideo(bad)).toBeNull();
  });
  it('reads a place from coordinates and shared map links', () => {
    const kyoto = { lat: 35.0116, lon: 135.7681 };
    for (const text of [
      '35.0116, 135.7681',
      'https://www.google.com/maps/@35.0116,135.7681,15z',
      'https://www.google.com/maps/place/X/@34.9,135.1,15z/data=!4m6!3d35.0116!4d135.7681',
      'https://www.openstreetmap.org/#map=15/35.0116/135.7681',
      mapLink(kyoto)
    ])
      expect(parsePlace(text)).toEqual(kyoto);
    expect(parsePlace('-33.86,151.2')).toEqual({ lat: -33.86, lon: 151.2 });
    for (const bad of ['', 'Kyoto', '95, 10', '10, 200', 'https://example.org/@35.0,135.7', 'https://maps.app.goo.gl/x'])
      expect(parsePlace(bad)).toBeNull();
  });
  it('opens only known services', () => {
    expect(outside({ vimeo: '76979871', secret: 'abcdef' })).toBe(
      'https://player.vimeo.com/video/76979871?autoplay=1&dnt=1&h=abcdef'
    );
    expect(outside({ lat: '35.01', lon: '135.77' })).toMatch(
      /^https:\/\/www\.openstreetmap\.org\/export\/embed\.html\?bbox=135\.76200,35\.00600,135\.77800,35\.01400&/
    );
    expect(outside({ vimeo: '1/../../x' })).toBeUndefined();
    expect(outside({ lat: 'x', lon: '1' })).toBeUndefined();
    expect(outside({})).toBeUndefined();
  });
});

describe('page width', () => {
  it('grows unless the owner chose a width, and a saved choice needs document version 13', () => {
    expect(grows(defaults)).toBe(true);
    expect(grows({ ...defaults, width: 960 })).toBe(false);
    expect(grows({ ...defaults, width: 960, grow: true })).toBe(true);
    const site = { ...starter(), theme: { ...defaults, look: 2 as const } };
    expect(parseSite(site).version).toBe(8);
    const saved = parseSite({ ...site, theme: { ...site.theme, grow: false } });
    expect(saved.version).toBe(13);
    expect(parseSite(saved)).toEqual(saved);
    expect(() => parseSite({ ...site, theme: { ...site.theme, grow: 'yes' } })).toThrow();
  });
});

describe('next widgets', () => {
  const page = () => structuredClone(starter().pages[0]);
  it('start with valid content and need document version 12', () => {
    for (const kind of added as Kind[]) {
      const site = structuredClone(starter());
      site.pages[0].blocks[0] = section(kind);
      const saved = parseSite(site);
      expect(saved.version, kind).toBe(12);
      expect(parseSite(saved), kind).toEqual(saved);
    }
    const site = structuredClone(starter());
    expect(site.version).toBeLessThan(12);
    site.pages[0].blocks[0].settings = { marquee: true };
    expect(parseSite(site).version).toBe(12);
  });
  it('check their settings', () => {
    expect(options({ heads: ['A', 'B'], pick: 1, tag: 'Best', wait: 10, place: '35, 135', zoom: true })).toEqual({
      heads: ['A', 'B'],
      pick: 1,
      tag: 'Best',
      wait: 10,
      place: '35, 135',
      zoom: true
    });
    for (const bad of [{ heads: [] }, { heads: Array(6).fill('A') }, { wait: 0 }, { pick: -1 }, { place: 'here' }])
      expect(() => options(bad)).toThrow();
  });
  it('list the parts of a page in the section menu', () => {
    const site = editableSite(starter());
    const [home] = site.pages;
    expect(menuParts(home).map((b) => b.heading)).toEqual(['Notes from Kyoto', 'Letters from Kyoto']);
  });
  it('show a closed message again after it changed', () => {
    const popup = { ...section('Popup'), nodeId: 'p1' };
    expect(messageKey(popup, page())).toBe(messageKey({ ...popup }, page()));
    expect(messageKey({ ...popup, text: 'New' }, page())).not.toBe(messageKey(popup, page()));
  });
});
