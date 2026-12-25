import { describe, expect, it, vi } from 'vitest';
vi.hoisted(() => vi.stubGlobal('location', { hostname: 'localhost', port: '8081' }));
import { appName, appWords, savable } from './app';
import { changes } from './publishing';
import { parseSite, starter } from './site';

const page = (id: string, path: string) => ({ ...starter().pages[4], id, name: id, path, links: [] });
const site = (app?: unknown) => parseSite({ version: 2, pages: [page('home', '/'), page('menu', '/menu')], ...(app ? { app } : {}) });

describe('app and offline', () => {
  it('raises the document version only for websites that are apps', () => {
    expect(site({ pages: ['home'] }).version).toBe(23);
    const plain = site();
    expect(plain.version).toBeLessThan(23);
    expect(plain.app).toBeUndefined();
  });
  it('keeps what was chosen and leaves out pages that are gone', () => {
    const app = { name: ' Cafe ', color: '#0b4f8a', letter: true, quiet: true, pages: ['menu', 'gone'] };
    expect(site(app).app).toEqual({ ...app, name: 'Cafe', pages: ['menu'] });
  });
  it('refuses settings that a phone or a style sheet cannot use', () => {
    expect(() => site({ name: 'Thirteen char', pages: [] })).toThrow('12 letters');
    expect(() => site({ color: 'red;}', pages: [] })).toThrow('valid color');
    expect(() => site({})).toThrow('offline');
  });
  it('shortens the name at a word, and counts letters and not bytes', () => {
    const named = (name: string) => appName({ ...site(), seo: { name } } as never);
    expect(named('Kyoto Notes')).toBe('Kyoto Notes');
    expect(named('Kyoto Travel Journal')).toBe('Kyoto Travel');
    expect(named('Donaudampfschiff')).toBe('Donaudampfsc');
    expect(site({ name: 'Cà phê Việt ', pages: [] }).app?.name).toBe('Cà phê Việt');
  });
  it('does not offer content pages, whose entries are saved when they are opened', () => {
    const pages = site().pages;
    expect(savable([pages[0], { ...pages[1], entries: {} as never }]).map((p) => p.id)).toEqual(['home']);
  });
  it('names the change, and speaks the language of the website', () => {
    expect(JSON.stringify(changes(site(), site({ pages: [] })))).toContain('app and offline');
    expect(appWords('vi-VN').install).toBe('Cài ứng dụng');
    expect(appWords('de').install).toBe('Install app');
  });
});
