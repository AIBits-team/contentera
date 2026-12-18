import { describe, expect, it } from 'vitest';
import type { Collection, Relation } from '../api/types';
import {
  MAX_RELATION_IDS,
  initialRelationValues,
  moveRelationErrors,
  relationFields,
  relationPayload,
  relationsDirty,
  validateRelationValues
} from './relations';

const author: Relation = { name: 'author', kind: 'many_to_one', target: 'person', on_delete: 'restrict', required: true };
const editor: Relation = { name: 'editor', kind: 'many_to_one', target: 'person', on_delete: 'set_null' };
const tags: Relation = { name: 'tags', kind: 'many_to_many', target: 'tag', on_delete: 'cascade', junction: 'j_article__tags' };

const collection = { name: 'article', fields: [], relations: [author, editor, tags] } as Collection;
const fields = relationFields(collection);

const A = '11111111-1111-4111-8111-111111111111';
const B = '22222222-2222-4222-8222-222222222222';
const C = '33333333-3333-4333-8333-333333333333';

describe('relationFields', () => {
  it('describes the key, the shape and whether a value is required', () => {
    expect(fields.map((f) => [f.relation.name, f.key, f.many, f.required])).toEqual([
      ['author', 'author_id', false, true],
      ['editor', 'editor_id', false, false],
      ['tags', 'tags', true, false]
    ]);
  });

  it('is empty for a collection without relations', () => {
    expect(relationFields({ relations: undefined })).toEqual([]);
  });
});

describe('initialRelationValues', () => {
  it('reads the key field of a many-to-one and the list of a many-to-many', () => {
    expect(initialRelationValues(fields, { author_id: A, editor_id: null, tags: [B, C] })).toEqual({
      author: A,
      editor: null,
      tags: [B, C]
    });
  });

  it('starts empty when creating or when the server sent nothing usable', () => {
    expect(initialRelationValues(fields, null)).toEqual({ author: null, editor: null, tags: [] });
    expect(initialRelationValues(fields, { tags: 'not-a-list' })).toEqual({ author: null, editor: null, tags: [] });
  });
});

describe('validateRelationValues', () => {
  it('accepts empty optional relations and a filled required one', () => {
    expect(validateRelationValues(fields, { author: A, editor: null, tags: [] })).toEqual({});
  });

  it('requires a required many-to-one', () => {
    expect(validateRelationValues(fields, { author: null, editor: null, tags: [] })).toEqual({
      author: 'This relation is required'
    });
  });

  it('refuses values that are not uuids', () => {
    expect(validateRelationValues(fields, { author: 'ada', editor: null, tags: ['x'] })).toEqual({
      author: 'Choose an item from the list',
      tags: 'Every linked item must be a UUID'
    });
  });

  it('refuses a duplicate, an over-long list and a non-list', () => {
    expect(validateRelationValues(fields, { author: A, editor: null, tags: [B, B] })).toEqual({
      tags: 'The same item is linked twice'
    });
    expect(validateRelationValues(fields, { author: A, editor: null, tags: Array.from({ length: MAX_RELATION_IDS + 1 }, () => B) })).toEqual({
      tags: `At most ${MAX_RELATION_IDS} items`
    });
    expect(validateRelationValues(fields, { author: A, editor: null, tags: null })).toEqual({
      tags: 'Choose items from the list'
    });
  });
});

describe('relationPayload', () => {
  it('creates: sends what is linked and leaves the rest out', () => {
    expect(relationPayload(fields, { author: A, editor: null, tags: [B, C] }, 'create')).toEqual({
      author_id: A,
      tags: [B, C]
    });
  });

  it('updates: sends only what changed, null clears a many-to-one, the list replaces the links', () => {
    const original = { author_id: A, editor_id: B, tags: [B, C] };
    expect(relationPayload(fields, { author: A, editor: null, tags: [C, B] }, 'update', original)).toEqual({
      editor_id: null,
      tags: [C, B]
    });
    expect(relationPayload(fields, { author: A, editor: B, tags: [B, C] }, 'update', original)).toEqual({});
    expect(relationPayload(fields, { author: A, editor: B, tags: [] }, 'update', original)).toEqual({ tags: [] });
  });

  it('updates: a many-to-one the item never had is not sent when it stays empty', () => {
    expect(relationPayload(fields, { author: A, editor: null, tags: [] }, 'update', { author_id: A })).toEqual({});
  });
});

describe('relationsDirty', () => {
  it('compares ids in order and ignores an untouched form', () => {
    const initial = { author: A, editor: null, tags: [B, C] };
    expect(relationsDirty(initial, { ...initial })).toBe(false);
    expect(relationsDirty(initial, { ...initial, tags: [C, B] })).toBe(true);
    expect(relationsDirty(initial, { ...initial, editor: B })).toBe(true);
    expect(relationsDirty(initial, { ...initial, author: null })).toBe(true);
  });
});

describe('moveRelationErrors', () => {
  it('moves the messages of relation keys to their relation', () => {
    expect(moveRelationErrors({ author_id: 'no such item', title: 'too long', tags: 'unknown id' }, fields)).toEqual({
      fields: { title: 'too long' },
      relations: { author: 'no such item', tags: 'unknown id' }
    });
  });
});
