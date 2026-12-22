import { expect, it } from 'vitest';
import { credential, defaults, payload, responsePath } from './integrations';

it('keeps typed media and fixed strings in nested previews and builds whole placeholders', () => {
  const rows = defaults();
  rows[0].key = 'article.title';
  rows.push({ key: 'article.source', source: 'literal', literal: '"CMS"' });
  expect(payload(rows)).toEqual({
    article: { title: '{{post.title}}', source: '"CMS"' },
    content: '{{post.body}}',
    images: '{{post.media}}'
  });
  expect(payload(rows, true)).toMatchObject({
    article: { title: 'A morning in Hội An', source: '"CMS"' },
    images: [expect.objectContaining({ url: expect.any(String) })]
  });
});

it.each(['content', 'content.title', 'a..b', '__proto__.bad', 'x.constructor', 'a.'.repeat(16)+'b'])(
  'rejects conflicting or unsafe destinations like %s', (key) => {
    const rows = defaults();
    rows[0].key = key;
    expect(() => payload(rows)).toThrow();
  }
);

it('rejects partial templates and invalid response paths', () => {
  expect(() => payload([{key:'a', source:'literal', literal:'prefix {{post.body}}'}])).toThrow();
  expect(responsePath('items.0.id')).toBe('$.items.0.id');
  expect(responsePath('$.id')).toBe('$.id');
  expect(() => responsePath('data[*].id')).toThrow();
});

it('sends a stored secret by name and refuses anything that is not a name', () => {
  expect(credential(' abc ', false)).toBe('abc');
  expect(credential(' integrations/news ', true)).toEqual({ secret_ref: 'integrations/news' });
  for (const bad of ['', 'news', 'Integrations/news', 'a/b/c']) {
    expect(() => credential(bad, true)).toThrow();
  }
});
