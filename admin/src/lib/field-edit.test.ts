import { describe, expect, it } from 'vitest';
import type { Collection, Field } from './api/types';
import { checkFieldDraft, explainMigrationError, isManagedField, newFieldDraft, toFieldInput, toFieldPatch } from './field-edit';

const views: Field = { name: 'views', type: 'integer', nullable: false, unique: false, default: 0, description: 'Reads' };
const posts: Collection = {
  name: 'posts',
  workflow: 'draft_publish',
  fields: [
    views,
    { name: 'title', type: 'string', nullable: true, unique: false, default: null },
    { name: 'status', type: 'string', nullable: false, unique: false, default: 'draft' },
    { name: 'author_id', type: 'uuid', nullable: true, unique: false, default: null }
  ],
  relations: [{ name: 'author', kind: 'many_to_one', target: 'people' }]
};

describe('toFieldPatch', () => {
  it('is empty when nothing changed', () => {
    for (const f of posts.fields) expect(toFieldPatch(f, newFieldDraft(f))).toEqual({});
  });
  it('sends only what changed', () => {
    expect(toFieldPatch(views, { ...newFieldDraft(views), name: 'reads', required: false })).toEqual({
      name: 'reads',
      nullable: true
    });
  });
  it('clears the default and the description with null', () => {
    expect(toFieldPatch(views, { ...newFieldDraft(views), default: '', description: ' ' })).toEqual({
      default: null,
      description: null
    });
  });
  it('converts the default along with the type', () => {
    expect(toFieldPatch(views, { ...newFieldDraft(views), type: 'string' })).toEqual({ type: 'string', default: '0' });
  });
});

describe('checkFieldDraft', () => {
  const draft = newFieldDraft(views);
  it('accepts the current name and refuses one used by another field or relation', () => {
    expect(checkFieldDraft(draft, posts, 'views')).toEqual({});
    expect(checkFieldDraft({ ...draft, name: 'title' }, posts, 'views').name).toMatch(/already used/);
    expect(checkFieldDraft({ ...draft, name: 'author' }, posts, 'views').name).toMatch(/already used/);
  });
  it('checks the default against the chosen type', () => {
    expect(checkFieldDraft({ ...draft, default: 'many' }, posts, 'views').default).toMatch(/whole number/);
  });
});

it('sends the storage of a new field to hybrid collections only', () => {
  const draft = { ...newFieldDraft(), name: 'extra', storage: 'flex' as const };
  expect(toFieldInput(draft, posts)).toEqual({ name: 'extra', type: 'string', nullable: true, unique: false });
  expect(toFieldInput(draft, { ...posts, mode: 'hybrid' }).storage).toBe('flex');
});

it('leaves relation keys and workflow fields to their owners', () => {
  expect(posts.fields.filter((f) => isManagedField(posts, f.name)).map((f) => f.name)).toEqual(['status', 'author_id']);
});

it('explains which existing items stop a change', () => {
  const failed = 'migration failed and was rolled back: error returned from database: ';
  expect(explainMigrationError(failed + 'column "summary" of relation "c_posts" contains null values')).toMatch(/no value/);
  expect(explainMigrationError(failed + 'could not create unique index "c_posts_title_key"')).toMatch(/same value/);
  expect(explainMigrationError(failed + 'invalid input syntax for type integer: "many" at line 617')).toMatch(/"many"/);
  expect(explainMigrationError('field is managed')).toBe('field is managed');
});
