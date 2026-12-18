import { describe, expect, it } from 'vitest';
import type { Collection, Field } from './api/types';
import {
  DEFAULT_MAX_ATTRIBUTES,
  MAX_ATTRIBUTES_LIMIT,
  canPromoteCollection,
  canPromoteField,
  flexPatch,
  flexSettingsOf,
  flexSummary,
  hasFlexPart,
  isEmptyPatch,
  isValidStorage,
  maxAttributesError,
  modeLabel,
  modeOf,
  newModeSettings,
  promoteCollectionPatch,
  promoteFieldPatch,
  storageLabel,
  storageOf,
  toModeInput,
  validateStorage,
  type StorageRow
} from './collection-mode';

const field = (name: string, storage?: 'typed' | 'flex'): Field => ({
  name,
  type: 'string',
  nullable: true,
  unique: false,
  default: null,
  ...(storage ? { storage } : {})
});

const row = (name: string, storage: 'typed' | 'flex' = 'typed'): StorageRow => ({ name, storage });

describe('mode helpers', () => {
  it('starts typed, without inference, at the server default limit', () => {
    expect(newModeSettings()).toEqual({
      mode: 'typed',
      infer_attributes: false,
      max_attributes: DEFAULT_MAX_ATTRIBUTES
    });
  });

  it('reads a missing mode as typed and labels every mode', () => {
    expect(modeOf({ mode: undefined })).toBe('typed');
    expect(modeLabel(undefined)).toBe('Typed');
    expect(modeLabel('flex')).toBe('Flex');
    expect(modeLabel('hybrid')).toBe('Hybrid');
  });

  it('knows which modes keep values in the flex database', () => {
    expect(hasFlexPart('typed')).toBe(false);
    expect(hasFlexPart(undefined)).toBe(false);
    expect(hasFlexPart('flex')).toBe(true);
    expect(hasFlexPart('hybrid')).toBe(true);
  });

  it('reads a missing storage as the table and labels both', () => {
    expect(storageOf(field('title'))).toBe('typed');
    expect(storageOf(field('extra', 'flex'))).toBe('flex');
    expect(storageLabel('typed')).toBe('Table column');
    expect(storageLabel('flex')).toBe('Flex part');
  });
});

describe('maxAttributesError', () => {
  it('accepts the whole range the server accepts', () => {
    expect(maxAttributesError(1)).toBeUndefined();
    expect(maxAttributesError(256)).toBeUndefined();
    expect(maxAttributesError(MAX_ATTRIBUTES_LIMIT)).toBeUndefined();
  });

  it('refuses zero, fractions, negatives and more than the limit', () => {
    for (const bad of [0, -1, 1.5, MAX_ATTRIBUTES_LIMIT + 1, Number.NaN]) {
      expect(maxAttributesError(bad)).toMatch(/whole number/);
    }
  });
});

describe('toModeInput', () => {
  it('sends nothing for a typed collection', () => {
    expect(toModeInput(newModeSettings())).toEqual({});
  });

  it('sends the mode and both settings for flex and hybrid', () => {
    expect(toModeInput({ mode: 'flex', infer_attributes: true, max_attributes: 40 })).toEqual({
      mode: 'flex',
      infer_attributes: true,
      max_attributes: 40
    });
    expect(toModeInput({ mode: 'hybrid', infer_attributes: false, max_attributes: 10 })).toEqual({
      mode: 'hybrid',
      infer_attributes: false,
      max_attributes: 10
    });
  });
});

describe('validateStorage', () => {
  it('accepts a hybrid collection with a typed and a flex field', () => {
    const errors = validateStorage([row('title'), row('extra', 'flex')], 'hybrid');
    expect(isValidStorage(errors)).toBe(true);
  });

  it('refuses a flex field in a typed collection and in a flex collection', () => {
    expect(validateStorage([row('extra', 'flex')], 'typed').rows[0]).toMatch(/hybrid/);
    expect(validateStorage([row('extra', 'flex')], 'flex').rows[0]).toMatch(/flex database/);
  });

  it('keeps the workflow fields and the keys of relations in the table', () => {
    const errors = validateStorage([row('status', 'flex'), row('author_id', 'flex')], 'hybrid', {
      workflow: true,
      relationKeys: ['author_id']
    });
    expect(errors.rows[0]).toMatch(/workflow/);
    expect(errors.rows[1]).toMatch(/key of a relation/);
    expect(isValidStorage(errors)).toBe(false);
  });

  it('bounds the flex part by max_attributes and the table by the typed limit', () => {
    const flex = validateStorage([row('a', 'flex'), row('b', 'flex')], 'hybrid', { max_attributes: 1 });
    expect(flex.flex).toMatch(/max_attributes 1 cannot declare 2 flex fields/);
    const typed = validateStorage(Array.from({ length: 257 }, (_, i) => row('f' + i)), 'hybrid');
    expect(typed.typed).toMatch(/at most 256 typed fields/);
    expect(isValidStorage(typed)).toBe(false);
  });
});

describe('flex settings of a collection', () => {
  it('falls back to the server defaults', () => {
    expect(flexSettingsOf({})).toEqual({ infer_attributes: false, max_attributes: DEFAULT_MAX_ATTRIBUTES });
  });

  it('patches only what changed', () => {
    const before: Collection = { name: 'events', mode: 'flex', infer_attributes: false, max_attributes: 256, fields: [] };
    expect(flexPatch(before, { infer_attributes: false, max_attributes: 256 })).toEqual({});
    expect(isEmptyPatch(flexPatch(before, { infer_attributes: false, max_attributes: 256 }))).toBe(true);
    expect(flexPatch(before, { infer_attributes: true, max_attributes: 256 })).toEqual({ infer_attributes: true });
    expect(flexPatch(before, { infer_attributes: false, max_attributes: 20 })).toEqual({ max_attributes: 20 });
  });

  it('summarises the flex part in one line', () => {
    expect(flexSummary({ infer_attributes: true, max_attributes: 40 })).toBe(
      'infers unknown fields, at most 40 attributes'
    );
    expect(flexSummary({})).toBe('rejects unknown fields, at most 256 attributes');
  });
});

describe('promotion', () => {
  it('promotes a flex collection only', () => {
    expect(canPromoteCollection({ mode: 'flex' })).toBe(true);
    expect(canPromoteCollection({ mode: 'hybrid' })).toBe(false);
    expect(canPromoteCollection({ mode: 'typed' })).toBe(false);
    expect(canPromoteCollection({})).toBe(false);
    expect(promoteCollectionPatch()).toEqual({ mode: 'typed' });
  });

  it('moves a flex field of a hybrid collection only', () => {
    const hybrid: Pick<Collection, 'mode' | 'workflow'> = { mode: 'hybrid' };
    expect(canPromoteField(hybrid, field('extra', 'flex'))).toBe(true);
    expect(canPromoteField(hybrid, field('title'))).toBe(false);
    expect(canPromoteField({ mode: 'flex' }, field('extra', 'flex'))).toBe(false);
    expect(canPromoteField({ mode: 'typed' }, field('extra', 'flex'))).toBe(false);
    expect(canPromoteField({ mode: 'hybrid', workflow: 'draft_publish' }, field('status', 'flex'))).toBe(false);
    expect(promoteFieldPatch()).toEqual({ storage: 'typed' });
  });
});
