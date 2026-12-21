import { describe, expect, it } from 'vitest';
import type { Collection, Relation } from './api/types';
import {
  defaultOnDelete,
  isEmptyPatch,
  isValidRelations,
  keyFieldName,
  newRelationRow,
  relationPatch,
  relationSummary,
  relationTargets,
  relationToRow,
  toRelationInput,
  validateRelationRow,
  validateRelations,
  type RelationContext
} from './collection-relations';

const authors: Collection = {
  name: 'authors',
  fields: [{ name: 'name', type: 'string', nullable: false, unique: false, default: null }]
};
const books: Collection = {
  name: 'books',
  fields: [{ name: 'title', type: 'string', nullable: false, unique: false, default: null }],
  relations: [{ name: 'author', kind: 'many_to_one', target: 'authors', on_delete: 'restrict', required: false }]
};
const events: Collection = { name: 'events', mode: 'flex', fields: [] };
const collections = [authors, books, events];

const ctx: RelationContext = { source: 'books', fields: books.fields, collections, existing: ['author'] };
const row = (partial: Partial<Omit<ReturnType<typeof newRelationRow>, 'key'>> = {}) =>
  newRelationRow({ name: 'tags', kind: 'many_to_many', target: 'authors', on_delete: 'cascade', ...partial });

describe('newRelationRow', () => {
  it('starts as an optional many-to-one with the ADR default rule', () => {
    expect(newRelationRow()).toMatchObject({
      name: '',
      kind: 'many_to_one',
      target: '',
      on_delete: 'restrict',
      required: false
    });
  });

  it('gives every row its own key', () => {
    expect(newRelationRow().key).not.toBe(newRelationRow().key);
  });
});

describe('defaults', () => {
  it('are restrict for a many-to-one and cascade for a many-to-many', () => {
    expect(defaultOnDelete('many_to_one')).toBe('restrict');
    expect(defaultOnDelete('many_to_many')).toBe('cascade');
  });

  it('fill a relation the server sent without a rule', () => {
    expect(relationToRow({ name: 'tags', kind: 'many_to_many', target: 'tags' }).on_delete).toBe('cascade');
  });
});

describe('relationTargets', () => {
  it('offers the typed collections and the source itself', () => {
    expect(relationTargets(collections, 'drafts')).toEqual(['authors', 'books', 'drafts']);
  });

  it('leaves flex collections out', () => {
    expect(relationTargets(collections)).toEqual(['authors', 'books']);
  });
});

describe('validateRelationRow', () => {
  it('accepts a valid row', () => {
    expect(validateRelationRow(row(), ctx)).toBeUndefined();
  });

  it.each(['', 'Tags', '1tag', 'a-b', 'x'.repeat(61), 'id'])('rejects the name %j', (name) => {
    expect(validateRelationRow(row({ name }), ctx)).toBeTypeOf('string');
  });

  it('rejects the name of a field or of a saved relation', () => {
    expect(validateRelationRow(row({ name: 'title' }), ctx)).toMatch(/field/);
    expect(validateRelationRow(row({ name: 'author' }), ctx)).toMatch(/already exists/);
  });

  it('needs a target that exists and is typed', () => {
    expect(validateRelationRow(row({ target: '' }), ctx)).toMatch(/target/);
    expect(validateRelationRow(row({ target: 'nope' }), ctx)).toMatch(/Unknown target/);
    expect(validateRelationRow(row({ target: 'events' }), ctx)).toMatch(/not a typed/);
  });

  it('allows the source itself as target', () => {
    expect(validateRelationRow(row({ target: 'books' }), ctx)).toBeUndefined();
  });

  it('refuses relations on a flex collection', () => {
    expect(validateRelationRow(row(), { ...ctx, mode: 'flex' })).toMatch(/typed collection/);
  });

  it('refuses the impossible rule combinations', () => {
    expect(validateRelationRow(row({ required: true }), ctx)).toMatch(/cannot be required/);
    expect(validateRelationRow(row({ on_delete: 'set_null' }), ctx)).toMatch(/set_null/);
    expect(validateRelationRow(row({ kind: 'many_to_one', required: true, on_delete: 'set_null' }), ctx)).toMatch(
      /required relation/
    );
    expect(validateRelationRow(row({ kind: 'many_to_one', required: true, on_delete: 'restrict' }), ctx)).toBeUndefined();
  });

  it('adopts a uuid key field but refuses any other', () => {
    const adoptable = [{ name: 'author_id', type: 'uuid', default: null }];
    const author = newRelationRow({ name: 'author', target: 'authors' });
    expect(validateRelationRow(author, { ...ctx, fields: adoptable, existing: [] })).toBeUndefined();
    const other = [{ name: 'author_id', type: 'string', default: null }];
    expect(validateRelationRow(author, { ...ctx, fields: other, existing: [] })).toMatch(/key field/);
  });

  it('checks the inverse name against the target', () => {
    expect(validateRelationRow(row({ inverse: 'Bad name' }), ctx)).toMatch(/Inverse name/);
    expect(validateRelationRow(row({ inverse: 'name' }), ctx)).toMatch(/field of authors/);
    expect(validateRelationRow(row({ target: 'books', inverse: 'author' }), ctx)).toMatch(/relation of books/);
    expect(validateRelationRow(row({ inverse: 'books' }), ctx)).toBeUndefined();
  });
});

describe('validateRelations', () => {
  it('flags the second row of a duplicate name', () => {
    const [first, second] = [row(), row()];
    const errors = validateRelations([first, second], ctx);
    expect(errors[first.key]).toBeUndefined();
    expect(errors[second.key]).toMatch(/Duplicate/);
    expect(isValidRelations(errors)).toBe(false);
  });

  it('is valid for an empty list', () => {
    expect(isValidRelations(validateRelations([], ctx))).toBe(true);
  });
});

describe('toRelationInput', () => {
  it('sends only what is set, trimmed', () => {
    const input = toRelationInput(
      newRelationRow({
        name: ' author ',
        kind: 'many_to_one',
        target: ' authors ',
        on_delete: 'set_null',
        inverse: '  ',
        description: ' Who wrote it ',
        agent_hint: ''
      })
    );
    expect(input).toEqual({
      name: 'author',
      kind: 'many_to_one',
      target: 'authors',
      on_delete: 'set_null',
      description: 'Who wrote it'
    });
  });

  it('sends required only for a many-to-one', () => {
    expect(toRelationInput(newRelationRow({ name: 'a', target: 'authors', required: true })).required).toBe(true);
    const many = newRelationRow({ name: 'a', kind: 'many_to_many', target: 'authors', on_delete: 'cascade', required: true });
    expect(toRelationInput(many).required).toBeUndefined();
  });
});

describe('relationPatch', () => {
  const saved: Relation = {
    name: 'author',
    kind: 'many_to_one',
    target: 'authors',
    on_delete: 'restrict',
    required: false,
    inverse: 'books',
    description: 'Who wrote it'
  };

  it('is empty when nothing changed', () => {
    expect(isEmptyPatch(relationPatch(saved, relationToRow(saved)))).toBe(true);
  });

  it('carries only the changed keys and clears a text with null', () => {
    const after = relationToRow(saved);
    after.on_delete = 'cascade';
    after.inverse = '';
    expect(relationPatch(saved, after)).toEqual({ on_delete: 'cascade', inverse: null });
  });

  it('sends required when it flips', () => {
    const after = relationToRow(saved);
    after.required = true;
    expect(relationPatch(saved, after)).toEqual({ required: true });
  });
});

describe('presentation', () => {
  it('names the kind and the target', () => {
    expect(relationSummary({ kind: 'many_to_one', target: 'authors' })).toBe('many-to-one -> authors');
  });

  it('knows the key field of a many-to-one only', () => {
    expect(keyFieldName({ name: ' author ', kind: 'many_to_one' })).toBe('author_id');
    expect(keyFieldName({ name: 'tags', kind: 'many_to_many' })).toBeNull();
  });
});
