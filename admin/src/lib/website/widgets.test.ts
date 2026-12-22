// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { banner, dismissed, phase, remaining, embed } from './behaviors';
import { options } from './catalog';
import { band } from './look';
import { row } from './grid';
import { parseSite, section, starter } from './site';
import { cover, youtubeVideo } from './video';

afterEach(() => {
  vi.useRealTimers();
  document.body.innerHTML = '';
  localStorage.clear();
  sessionStorage.clear();
});
const noon = Date.parse('2027-01-10T12:00:00Z');

describe('YouTube addresses', () => {
  it('reads every address that YouTube shares and refuses the rest', () => {
    const id = 'dQw4w9WgXcQ';
    for (const url of [
      'https://www.youtube.com/watch?v=' + id + '&list=x',
      'https://youtu.be/' + id + '?si=abc',
      'https://m.youtube.com/shorts/' + id,
      'https://www.youtube.com/live/' + id,
      'https://www.youtube-nocookie.com/embed/' + id
    ])
      expect(youtubeVideo(url), url).toEqual({ id, start: 0 });
    expect(youtubeVideo('https://youtu.be/' + id + '?t=1m30s')?.start).toBe(90);
    expect(youtubeVideo('https://youtu.be/' + id + '?t=42')?.start).toBe(42);
    for (const url of [
      undefined,
      '',
      'https://example.com/watch?v=' + id,
      'https://youtube.com.example.com/watch?v=' + id,
      'https://www.youtube.com/watch?v=short',
      'https://www.youtube.com/@channel'
    ])
      expect(youtubeVideo(url), url).toBeNull();
  });
  it('contacts YouTube only after a press on play', () => {
    document.body.innerHTML =
      '<div data-video="dQw4w9WgXcQ" data-start="5" data-title="Film"><a data-open href="https://www.youtube.com/">Play</a></div>';
    const node = document.querySelector('div')!;
    embed(node);
    expect(document.querySelector('iframe')).toBeNull();
    node.querySelector('a')!.click();
    const frame = document.querySelector('iframe')!;
    expect(frame.src).toBe('https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?autoplay=1&rel=0&start=5');
    expect(frame.title).toBe('Film');
    expect(node.querySelector('a')).toBeNull();
  });
  it('uses a medium file for a video cover', () => {
    expect(cover({ src: '/l.webp', srcset: '/s.webp 480w, /m.webp 960w, /l.webp 1920w' })).toBe('/m.webp');
    expect(cover({ src: '/l.webp' })).toBe('/l.webp');
  });
});

describe('flash banner rules', () => {
  const from = '2027-01-10T10:00:00Z',
    until = '2027-01-12T12:00:01Z';
  it('follows its dates and counts down', () => {
    expect(phase(from, until, Date.parse(from) - 1)).toBe('waiting');
    expect(phase(from, until, noon)).toBe('on');
    expect(phase(from, until, Date.parse(until))).toBe('over');
    expect(phase(undefined, undefined, noon)).toBe('on');
    expect(remaining(until, noon)).toBe('2d 00:00:01');
    expect(remaining(until, noon + 2 * 86400000)).toBe('00:00:01');
    expect(remaining(until, noon + 9 * 86400000)).toBe('00:00:00');
  });
  it('returns after the chosen number of days', () => {
    const closed = String(noon);
    expect(dismissed(null, 7, noon)).toBe(false);
    expect(dismissed(closed, 7, noon + 6 * 86400000)).toBe(true);
    expect(dismissed(closed, 7, noon + 7 * 86400000)).toBe(false);
    expect(dismissed(closed, 0, noon + 90 * 86400000)).toBe(true);
  });
  it('appears on time, remembers closing and leaves at the end', () => {
    vi.useFakeTimers({ now: Date.parse(from) - 2000 });
    const mount = () => {
      document.body.innerHTML =
        `<aside data-banner data-key="a" data-again="1" data-from="${from}" data-until="${until}">` +
        '<b data-clock></b><button data-close hidden></button></aside>';
      const node = document.querySelector('aside')!;
      return { node, ...banner(node) };
    };
    let shown = mount();
    expect(shown.node.hidden).toBe(true);
    vi.advanceTimersByTime(3000);
    expect(shown.node.hidden).toBe(false);
    expect(shown.node.querySelector('b')!.textContent).toBe('2d 02:00:00');
    shown.node.querySelector('button')!.click();
    expect(shown.node.dataset.closed).toBe('');
    shown.destroy();
    shown = mount();
    expect(shown.node.dataset.closed).toBe('');
    shown.destroy();
    vi.advanceTimersByTime(86400000);
    shown = mount();
    expect(shown.node.dataset.closed).toBeUndefined();
    vi.advanceTimersByTime(2 * 86400000);
    expect(shown.node.hidden).toBe(true);
    shown.destroy();
  });
});

describe('widget settings', () => {
  it('keeps valid choices and explains the others', () => {
    const chosen = {
      variant: 'cover',
      shade: 70,
      columns: 3,
      autoplay: true,
      every: 5,
      ratio: '9:16',
      again: 0,
      hide: ['Phone']
    };
    expect(options(chosen)).toEqual(chosen);
    expect(options({ autoplay: false, hide: [], from: '' })).toEqual({});
    for (const bad of [
      { variant: 'x' },
      { shade: 20 },
      { columns: 4 },
      { every: 1 },
      { again: 2 },
      { hide: ['Phone', 'Tablet', 'Desktop'] },
      { from: '2027-01-02', until: '2027-01-01' }
    ])
      expect(() => options(bad), JSON.stringify(bad)).toThrow();
  });
  it('marks documents that earlier editors would damage', () => {
    const site = starter();
    expect(parseSite(site).version).toBeLessThan(10);
    site.pages[0].blocks[0].settings = { variant: 'center' };
    expect(parseSite(site).version).toBe(10);
    delete site.pages[0].blocks[0].settings;
    site.pages[0].blocks[0] = section('Flash banner');
    expect(parseSite(site)).toMatchObject({ version: 10 });
  });
  it('gives a full-width hero and a flash banner fitting sections', () => {
    const hero = { ...section('Hero'), settings: { variant: 'cover' as const } };
    expect(band(row([12], 1), [hero])).toEqual({ tone: 'surface', space: 'none', full: true });
    expect(band(row([12], 1), [section('Flash banner')])).toEqual({ tone: 'accent', space: 'none' });
  });
});
