import { expect, it } from 'vitest';
import { exportTemplate, importTemplate, templateLimit } from './integration-templates';
import { payload, type Channel } from './integrations';

const config = {
  endpoint: 'https://private.example/posts',
  authentication: { type: 'bearer', credential: 'secret_reference' },
  payload: {
    article: { title: '{{post.title}}', photos: '{{post.media}}' },
    key: '{{delivery.idempotency_key}}', category: 'private fixed text'
  },
  response: { external_id: '$.items.0.id', url: '$.link' },
  credentials: { secret_reference: 'private token' }
} satisfies Channel['config'] & { credentials: Record<string, string> };

const file = exportTemplate(config);
const valid = JSON.parse(file);

it('round trips nested mappings without transmitting private values', () => {
  expect(file).not.toMatch(/private|secret_reference|credentials|endpoint/);
  const draft = importTemplate(file);
  expect(draft.bearer).toBe(true);
  expect(draft.idPath).toBe('$.items.0.id');
  expect(draft.urlPath).toBe('$.link');
  expect(payload(draft.rows)).toEqual({ ...config.payload, category: '' });
});

it('preserves anonymous authentication and optional receipt paths', () => {
  const text = exportTemplate({ ...config, authentication: {type:'none'}, response: { external_id: '$.id' } });
  expect(importTemplate(text)).toMatchObject({ bearer: false, idPath: '$.id', urlPath: '' });
});

it.each([
  { version: 2 }, { kind: 'other' }, { credentials: {} }, { endpoint: 'https://example.com' },
  { authentication: { type: 'bearer', token: 'secret' } }, { fields: [] },
  { fields: [{ key: 'a', source: 'literal', literal: 'hidden' }] },
  { fields: [{ key: 'a', source: 'toString' }] },
  { fields: [{ key: '__proto__.a', source: 'post.body' }] },
  { fields: [valid.fields[0], valid.fields[0]] },
  { response: { external_id: '$.items[*]' } }, { response: { external_id: '$.id', token: 'x' } }
])('rejects untrusted template changes %j', (patch) => {
  expect(() => importTemplate(JSON.stringify({ ...valid, ...patch }))).toThrow();
});

it('bounds the number of controls created by import', () => {
  const fields = Array.from({length: 513}, (_, i) => ({ key: 'field' + i, source: 'post.body' }));
  expect(() => importTemplate(JSON.stringify({ ...valid, fields }))).toThrow(/512 fields/);
});

it('rejects invalid JSON and limits encoded file size', () => {
  expect(() => importTemplate('{')).toThrow(/JSON/);
  expect(() => importTemplate('é'.repeat(templateLimit / 2 + 1))).toThrow(/256 KiB/);
});

it.each<Channel['config']['payload']>([{ 'a.b': 'value' }, { a: [] }, { a: {} }, { a: '{{unknown}}' }])(
  'refuses lossy exports of API mappings %j', (body) => {
    expect(() => exportTemplate({ ...config, payload: body })).toThrow();
  }
);
