import { describe, expect, it } from 'vitest';
import type { Collection } from '../api/types';
import { itemLabel, pickLabelField } from './labels';

const field = (name: string, type: Collection['fields'][number]['type'], nullable = true) => ({
  name,
  type,
  nullable,
  unique: false,
  default: null
});
const collection = (fields: Collection['fields']): Collection => ({ name: 'c', fields });

describe('pickLabelField', () => {
  it('prefers a well-known name field', () => {
    expect(pickLabelField(collection([field('body', 'text'), field('title', 'string')]))).toBe('title');
    expect(pickLabelField(collection([field('label', 'string'), field('name', 'string')]))).toBe('name');
  });

  it('falls back to a required text field, then to any text field', () => {
    expect(pickLabelField(collection([field('note', 'string'), field('headline', 'string', false)]))).toBe('headline');
    expect(pickLabelField(collection([field('views', 'integer'), field('note', 'string')]))).toBe('note');
  });

  it('ignores workflow fields and collections without text', () => {
    expect(pickLabelField(collection([field('status', 'string', false), field('views', 'integer')]))).toBeNull();
    expect(pickLabelField(undefined)).toBeNull();
  });
});

describe('itemLabel', () => {
  it('uses the label field when it holds text, else the id', () => {
    expect(itemLabel({ id: 'a', name: ' News ' }, 'name')).toBe('News');
    expect(itemLabel({ id: 'a', name: '   ' }, 'name')).toBe('a');
    expect(itemLabel({ id: 'a', name: 42 }, 'name')).toBe('a');
    expect(itemLabel({ id: 'a', name: 'News' }, null)).toBe('a');
  });
});
