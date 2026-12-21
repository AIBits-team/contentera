/**
 * Relation fields of the item form (ADR-019).
 *
 * A many-to-one is written under its key field `<name>_id`, an ordinary uuid field the server
 * manages; a many-to-many is written under the relation name as the whole ordered id list. The
 * ids are plain data on the item, so the form keeps them as they are and never rewrites them.
 */
import { relationKey, type Collection, type Relation } from '../api/types';

/** `null` (or a missing entry) for a many-to-one with nothing linked, the id list for a many-to-many. */
export type RelationValue = string | null | string[];
export type RelationValues = Record<string, RelationValue>;

export interface RelationField {
  relation: Relation;
  /** Key the value is written under on the item. */
  key: string;
  /** True for a many-to-many (a list). */
  many: boolean;
  /** A many-to-one whose key is NOT NULL. */
  required: boolean;
}

/** Most ids one many-to-many value may carry (the server refuses more). */
export const MAX_RELATION_IDS = 1000;

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function relationFields(collection: Pick<Collection, 'relations'>): RelationField[] {
  return (collection.relations ?? []).map((relation) => ({
    relation,
    key: relationKey(relation),
    many: relation.kind === 'many_to_many',
    required: relation.kind === 'many_to_one' && relation.required === true
  }));
}

/** The ids a value holds: none, one, or the list. */
export function relationIds(value: RelationValue | undefined): string[] {
  if (value === null || value === undefined || value === '') return [];
  return Array.isArray(value) ? value : [value];
}

function sameIds(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((id, i) => id === b[i]);
}

/** Starting values from an item (empty when creating). */
export function initialRelationValues(
  fields: readonly RelationField[],
  item?: Record<string, unknown> | null
): RelationValues {
  const out: RelationValues = {};
  for (const f of fields) {
    const raw = item?.[f.key];
    if (f.many) out[f.relation.name] = Array.isArray(raw) ? raw.filter((id): id is string => typeof id === 'string') : [];
    else out[f.relation.name] = typeof raw === 'string' ? raw : null;
  }
  return out;
}

/** Client-side checks; the server answers `invalid_value` / `invalid_reference` / `missing_field` itself. */
export function validateRelationValues(fields: readonly RelationField[], values: RelationValues): Record<string, string> {
  const errors: Record<string, string> = {};
  for (const f of fields) {
    const name = f.relation.name;
    const value = values[name];
    if (f.many) {
      if (!Array.isArray(value)) {
        errors[name] = 'Choose items from the list';
      } else if (value.length > MAX_RELATION_IDS) {
        errors[name] = `At most ${MAX_RELATION_IDS} items`;
      } else if (value.some((id) => typeof id !== 'string' || !UUID.test(id))) {
        errors[name] = 'Every linked item must be a UUID';
      } else if (new Set(value).size !== value.length) {
        errors[name] = 'The same item is linked twice';
      }
      continue;
    }
    if (value === null || value === undefined || value === '') {
      if (f.required) errors[name] = 'This relation is required';
    } else if (typeof value !== 'string' || !UUID.test(value)) {
      errors[name] = 'Choose an item from the list';
    }
  }
  return errors;
}

/**
 * The relation part of the request body. Assumes `validateRelationValues` passed.
 *  - create: an empty many-to-one and an empty many-to-many are left out (no link).
 *  - update: only values that differ from `original` are sent; a cleared many-to-one becomes `null`,
 *    a many-to-many list replaces the whole list and its order.
 */
export function relationPayload(
  fields: readonly RelationField[],
  values: RelationValues,
  mode: 'create' | 'update',
  original?: Record<string, unknown> | null
): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const f of fields) {
    const value = values[f.relation.name];
    if (f.many) {
      const list = Array.isArray(value) ? value : [];
      if (mode === 'create') {
        if (list.length > 0) out[f.key] = list;
        continue;
      }
      const before = Array.isArray(original?.[f.key]) ? (original?.[f.key] as unknown[]).filter((id): id is string => typeof id === 'string') : [];
      if (!sameIds(before, list)) out[f.key] = list;
      continue;
    }
    const id = typeof value === 'string' && value !== '' ? value : null;
    if (mode === 'create') {
      if (id !== null) out[f.key] = id;
      continue;
    }
    const before = typeof original?.[f.key] === 'string' ? (original?.[f.key] as string) : null;
    if (before !== id) out[f.key] = id;
  }
  return out;
}

/** Has any relation changed compared to the initial values? */
export function relationsDirty(initial: RelationValues, current: RelationValues): boolean {
  return Object.keys(current).some((name) => !sameIds(relationIds(initial[name]), relationIds(current[name])));
}

/**
 * The server names the key of a relation in `details.field` (`author_id`, `tags`). Move those
 * messages from the scalar field errors to the relation they belong to.
 */
export function moveRelationErrors(
  fieldErrors: Record<string, string>,
  fields: readonly RelationField[]
): { fields: Record<string, string>; relations: Record<string, string> } {
  const keys = new Map(fields.map((f) => [f.key, f.relation.name]));
  const scalars: Record<string, string> = {};
  const relations: Record<string, string> = {};
  for (const [key, message] of Object.entries(fieldErrors)) {
    const name = keys.get(key);
    if (name) relations[name] = message;
    else scalars[key] = message;
  }
  return { fields: scalars, relations };
}
