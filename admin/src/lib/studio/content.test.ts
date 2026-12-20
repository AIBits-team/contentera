// @vitest-environment jsdom
import { it, expect } from 'vitest';
import { marker, pack, plain, unpack } from './content.ts';

it('keeps legacy text literal', () => {
  const text = '<p>Not markup</p>\n\nNext paragraph';
  expect(unpack(text)).toEqual({ body: text, cover: null });
  expect(plain(text)).toBe(text);
});

it('round trips a cover and extracts readable text', () => {
  const cover = { src: 'data:image/png;base64,AAAA', alt: 'A & B', caption: '<garden>' };
  const html = '<h2>Visit</h2><p>Today</p>';
  const value = pack(html, cover);
  expect(unpack(value)).toEqual({ body: html, cover });
  expect(plain(value)).toBe('<garden> Visit Today');
});

it('drops active content, external images and unsafe links from stored markup', () => {
  const { body } = unpack(
    marker +
      '<script>alert(1)</script><img src="https://example.org/x"><a onclick="bad()" href="javascript:bad()">Read</a>'
  );
  expect(body).toContain('Read');
  expect(body).not.toMatch(/bad|alert|href|img|onclick/);
});
