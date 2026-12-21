/** Flex and hybrid mode in the collection builder (ADR-008, ADR-018, ADR-023). */
import {
  DEFAULT_MAX_ATTRIBUTES,
  MAX_ATTRIBUTES_LIMIT,
  MAX_TYPED_FIELDS,
  isWorkflowField,
  type Collection,
  type CollectionMode,
  type CollectionPatch,
  type CreateCollectionInput,
  type Field,
  type FieldPatch,
  type FieldStorage
} from './api/types';

// The limits the server enforces; re-exported so the builder screens and the mock share one source.
export { DEFAULT_MAX_ATTRIBUTES, MAX_ATTRIBUTES_LIMIT, MAX_TYPED_FIELDS };

export interface ModeSettings {
  mode: CollectionMode;
  infer_attributes: boolean;
  max_attributes: number;
}

export function newModeSettings(): ModeSettings {
  return { mode: 'typed', infer_attributes: false, max_attributes: DEFAULT_MAX_ATTRIBUTES };
}

export function modeOf(c: Pick<Collection, 'mode'>): CollectionMode {
  return c.mode ?? 'typed';
}

/** True for the modes that keep values in the flex database. */
export function hasFlexPart(mode: CollectionMode | undefined): boolean {
  return mode === 'flex' || mode === 'hybrid';
}

export function storageOf(f: Pick<Field, 'storage'>): FieldStorage {
  return f.storage === 'flex' ? 'flex' : 'typed';
}

export const MODE_LABELS: Record<CollectionMode, string> = {
  typed: 'Typed',
  flex: 'Flex',
  hybrid: 'Hybrid'
};

export function modeLabel(mode: CollectionMode | undefined): string {
  return MODE_LABELS[modeOf({ mode })];
}

export const MODE_HINTS: Record<CollectionMode, string> = {
  typed: 'One table per collection: every field is a column, and relations are available.',
  flex: 'Schema-free: items live in the flex database and fields are attributes. No relations.',
  hybrid: 'A table for the core fields plus a flex part for the rest. No relations.'
};

export function modeHint(mode: CollectionMode): string {
  return MODE_HINTS[mode];
}

export function storageLabel(storage: FieldStorage): string {
  return storage === 'flex' ? 'Flex part' : 'Table column';
}

/** `max_attributes` as the server validates it. */
export function maxAttributesError(value: number): string | undefined {
  if (!Number.isInteger(value) || value < 1 || value > MAX_ATTRIBUTES_LIMIT) {
    return 'Most attributes must be a whole number between 1 and ' + MAX_ATTRIBUTES_LIMIT;
  }
  return undefined;
}

/** The mode part of a create request: nothing at all for a typed collection. */
export function toModeInput(
  settings: ModeSettings
): Pick<CreateCollectionInput, 'mode' | 'infer_attributes' | 'max_attributes'> {
  if (!hasFlexPart(settings.mode)) return {};
  return {
    mode: settings.mode,
    infer_attributes: settings.infer_attributes,
    max_attributes: settings.max_attributes
  };
}

/** A row of the create form, as far as storage is concerned. */
export interface StorageRow {
  name: string;
  storage: FieldStorage;
}

export interface StorageContext {
  /** The draft / publish workflow is on: its managed fields stay in the table. */
  workflow?: boolean;
  /** Fields that are the key of a relation: they stay in the table. */
  relationKeys?: readonly string[];
  /** The limit of the flex part; the server default when omitted. */
  max_attributes?: number;
}

export interface StorageErrors {
  /** Per row, by index. */
  rows: Record<number, string>;
  /** The flex part declares more fields than `max_attributes`. */
  flex?: string;
  /** The table part declares more fields than a table may hold. */
  typed?: string;
}

/**
 * Where the fields of a new collection may live (ADR-023): `storage: flex` exists in hybrid
 * collections only, the workflow fields and the keys of relations stay in the table, the flex
 * part is bounded by `max_attributes` and the table by the typed field limit.
 */
export function validateStorage(
  rows: readonly StorageRow[],
  mode: CollectionMode,
  ctx: StorageContext = {}
): StorageErrors {
  const errors: StorageErrors = { rows: {} };
  const max = ctx.max_attributes ?? DEFAULT_MAX_ATTRIBUTES;
  const keys = new Set(ctx.relationKeys ?? []);
  let flex = 0;
  rows.forEach((row, i) => {
    if (row.storage !== 'flex') return;
    flex += 1;
    if (mode === 'typed') {
      errors.rows[i] = 'Storage flex is for hybrid collections: a typed collection stores every field in its table';
      return;
    }
    if (mode === 'flex') {
      errors.rows[i] = 'A flex collection stores every field in the flex database';
      return;
    }
    if (ctx.workflow && isWorkflowField(row.name)) {
      errors.rows[i] = row.name + ' is managed by the workflow and stays in the table';
      return;
    }
    if (keys.has(row.name)) {
      errors.rows[i] = row.name + ' is the key of a relation and stays in the table';
    }
  });
  if (mode === 'hybrid') {
    if (flex > max) {
      errors.flex = 'A hybrid collection with max_attributes ' + max + ' cannot declare ' + flex + ' flex fields';
    }
    if (rows.length - flex > MAX_TYPED_FIELDS) {
      errors.typed = 'A collection can have at most ' + MAX_TYPED_FIELDS + ' typed fields';
    }
  }
  return errors;
}

export function isValidStorage(errors: StorageErrors): boolean {
  return !errors.flex && !errors.typed && Object.keys(errors.rows).length === 0;
}

/** The flex settings of a collection as the settings form shows them. */
export function flexSettingsOf(c: Pick<Collection, 'infer_attributes' | 'max_attributes'>): {
  infer_attributes: boolean;
  max_attributes: number;
} {
  return {
    infer_attributes: c.infer_attributes === true,
    max_attributes: typeof c.max_attributes === 'number' ? c.max_attributes : DEFAULT_MAX_ATTRIBUTES
  };
}

/** Only the settings that changed, so a patch never carries a key the server would call a change. */
export function flexPatch(
  before: Pick<Collection, 'infer_attributes' | 'max_attributes'>,
  after: { infer_attributes: boolean; max_attributes: number }
): CollectionPatch {
  const now = flexSettingsOf(before);
  const patch: CollectionPatch = {};
  if (after.infer_attributes !== now.infer_attributes) patch.infer_attributes = after.infer_attributes;
  if (after.max_attributes !== now.max_attributes) patch.max_attributes = after.max_attributes;
  return patch;
}

export function isEmptyPatch(patch: CollectionPatch | FieldPatch): boolean {
  return Object.keys(patch).length === 0;
}

/** Only a flex collection can be promoted to typed, and only on its own (a rewrite). */
export function canPromoteCollection(c: Pick<Collection, 'mode'>): boolean {
  return modeOf(c) === 'flex';
}

/** Only a flex field of a hybrid collection can move into the table, and only on its own (a rewrite). */
export function canPromoteField(
  c: Pick<Collection, 'mode' | 'workflow'>,
  f: Pick<Field, 'name' | 'storage'>
): boolean {
  if (modeOf(c) !== 'hybrid' || storageOf(f) !== 'flex') return false;
  return !(c.workflow === 'draft_publish' && isWorkflowField(f.name));
}

/** The two promotion requests: nothing else may travel with them. */
export function promoteCollectionPatch(): CollectionPatch {
  return { mode: 'typed' };
}

export function promoteFieldPatch(): FieldPatch {
  return { storage: 'typed' };
}

/** One line about the flex part of a collection, for the data model page. */
export function flexSummary(c: Pick<Collection, 'infer_attributes' | 'max_attributes'>): string {
  const { infer_attributes, max_attributes } = flexSettingsOf(c);
  const unknown = infer_attributes ? 'infers unknown fields' : 'rejects unknown fields';
  return unknown + ', at most ' + max_attributes + ' attributes';
}
