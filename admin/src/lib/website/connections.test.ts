import { describe, expect, it } from 'vitest';
import {
  asks,
  doubled,
  parseBanner,
  parseConnections,
  readCode,
  signature,
  withoutOutside,
  wording
} from './connections';
import { defaults } from './catalog';
import { editableSite, parseSite, starter, summary } from './site';

describe('connections', () => {
  it('reads what people paste and says what is wrong', () => {
    expect(readCode('gtm', ' gtm-abc1234 ')).toBe('GTM-ABC1234');
    expect(readCode('search', '<meta name="google-site-verification" content="' + 'aB_-'.repeat(10) + '" />')).toBe(
      'aB_-'.repeat(10)
    );
    expect(() => readCode('gtm', 'G-ABC1234567')).toThrow('This is a Google Analytics ID. A container ID starts with GTM-.');
    expect(() => readCode('meta', '12345')).toThrow('A Pixel ID has only digits.');
  });
  it('never keeps code or unknown services', () => {
    expect(() => parseConnections({ gtm: 'GTM-ABC1234"><script>' })).toThrow();
    expect(() => parseConnections({ script: 'alert(1)' })).toThrow('Unknown service.');
    expect(parseConnections({ gtm: '' })).toBeUndefined();
  });
  it('is saved as version 16, only when it is used', () => {
    const site = parseSite(starter());
    expect(site.version).toBeLessThan(16);
    const next = editableSite({ ...site, connections: { ga: 'G-ABC1234567' }, banner: { corner: true } });
    expect(next.version).toBe(16);
    expect(parseSite(JSON.parse(JSON.stringify(next)))).toEqual(next);
    expect(summary(site, next)).toEqual(expect.arrayContaining(['Update connections', 'Update cookie banner']));
    expect(editableSite({ ...next, connections: {}, banner: {} }).version).toBe(7);
  });
  it('drops the privacy link with its page', () => {
    expect(parseBanner({ privacy: 'gone', title: ' ' }, new Set(['home']))).toBeUndefined();
    expect(parseBanner({ privacy: 'home' }, new Set(['home']))).toEqual({ privacy: 'home' });
    expect(() => parseBanner({ title: 'x'.repeat(81) }, new Set())).toThrow('Use up to 80 characters');
  });
  it('asks only for what the connected services need, in the language of the website', () => {
    const ga = { connections: { ga: 'G-ABC1234567', search: 'a'.repeat(43) } };
    expect(asks(ga)).toEqual(['statistics']);
    expect(asks({ connections: { search: 'a'.repeat(43) } })).toEqual([]);
    expect(asks({ connections: { gtm: 'GTM-ABC1234' } })).toEqual(['statistics', 'marketing']);
    expect(wording(ga).text).toBe('We would like to count visits. You decide.');
    expect(wording({ ...ga, seo: { lang: 'vi' }, banner: { refuse: 'Không' } })).toMatchObject({
      accept: 'Chấp nhận tất cả',
      refuse: 'Không'
    });
  });
  it('takes outside code off and keeps the proof of ownership', () => {
    const search = 'a'.repeat(43);
    const site = { ...parseSite(starter()), connections: { meta: '1234567890', gtm: 'GTM-ABC1234', search }, banner: {} };
    expect(signature(site)).toEqual(['gtm:GTM-ABC1234', 'meta:1234567890']);
    expect(doubled(site.connections)).toEqual(['meta']);
    const bare = parseSite(withoutOutside(site));
    expect(signature(bare)).toEqual([]);
    expect(bare.connections).toEqual({ search });
  });
  it('is kept next to fonts and forms, which have higher versions', () => {
    const site = { ...parseSite(starter()), connections: { meta: '1234567890' }, banner: { refuse: 'No' } };
    const styled = parseSite({ ...site, theme: { ...defaults, text: { title: { weight: 300 } } } });
    const asking = parseSite({ ...styled, forms: { email: 'hi@example.com' } });
    expect([styled.version, asking.version]).toEqual([17, 18]);
    expect(parseSite(asking)).toMatchObject({ connections: site.connections, banner: site.banner });
  });
});
