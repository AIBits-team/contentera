/**
 * Relation rows of the collection builder (ADR-019): what a person fills in, how the browser
 * validates it and what is sent to the server.
 */
import {
  ON_DELETE_RULES,
  RELATION_KINDS,
  type Collection,
  type CollectionMode,
  type OnDeleteRule,
  type Relation,
  type RelationInput,
  type RelationKind,
  type RelationPatch
} from './api/types';
import { identifierError } from './collection-form';

/** A relation as edited in a form. */
export interface RelationRow {
  /** Stable key for keyed {#each}; not sent to the server. */
  key: number;
  name: string;
  kind: RelationKind;
  target: string;
  on_delete: OnDeleteRule;
  /** Many-to-one only: the key is NOT NULL. */
  required: boolean;
  inverse: string;
  description: string;
  agent_hint: string;
}

/** Longest relation or inverse name the server accepts (ADR-019). */
export const MAX_RELATION_NAME = 60;

const SYSTEM_COLUMNS = ['id', 'created_at', 'updated_at'];

let nextKey = 1;

export function newRelationRow(partial: Partial<Omit<RelationRow, 'key'>> = {}): RelationRow {
  return {
    key: nextKey++,
    name: '',
    kind: 'many_to_one',
    target: '',
    on_delete: 'restrict',
    required: false,
    inverse: '',
    description: '',
    agent_hint: '',
    ...partial
  };
}

/** ADR-019 defaults: `restrict` for a many-to-one, `cascade` for a many-to-many. */
export function defaultOnDelete(kind: RelationKind): OnDeleteRule {
  return kind === 'many_to_one' ? 'restrict' : 'cascade';
}

/** A relation of the schema as a row of the form. */
export function relationToRow(r: Relation): RelationRow {
  return newRelationRow({
    name: r.name,
    kind: r.kind,
    target: r.target,
    on_delete: r.on_delete ?? defaultOnDelete(r.kind),
    required: r.required === true,
    inverse: r.inverse ?? '',
    description: r.description ?? '',
    agent_hint: r.agent_hint ?? ''
  });
}

/** The field a relation's value is written under, or null when it has no column. */
export function keyFieldName(row: Pick<RelationRow, 'name' | 'kind'>): string | null {
  return row.kind === 'many_to_one' ? row.name.trim() + '_id' : null;
}

export function relationKindLabel(kind: RelationKind): string {
  return kind === 'many_to_one' ? 'many-to-one' : 'many-to-many';
}

/** Collections a relation may target: the typed ones, the source itself included. */
export function relationTargets(collections: readonly Collection[], source?: string): string[] {
  const names = collections.filter((c) => (c.mode ?? 'typed') === 'typed').map((c) => c.name);
  if (source && !names.includes(source)) names.push(source);
  return names.sort();
}

export interface RelationContext {
  /** Name of the collection the relations belong to; empty while a new one is being named. */
  source: string;
  /** How the source is stored: relations need a typed collection. */
  mode?: CollectionMode;
  /** Fields declared on the source: a name clash, or a key field that would be adopted. */
  fields?: readonly { name: string; type?: string; default?: unknown }[];
  /** The whole schema, to check the targets. */
  collections?: readonly Collection[];
  /** Names of the relations already saved on the source. */
  existing?: readonly string[];
}

function nameError(value: string, what: string): string | undefined {
  const base = identifierError(value, what);
  if (base) return base;
  if (value.length > MAX_RELATION_NAME) return what + ' must be at most ' + MAX_RELATION_NAME + ' characters';
  if (SYSTEM_COLUMNS.includes(value)) return '"' + value + '" is a system column';
  return undefined;
}

/** One row's problem, or undefined when it is fine. */
export function validateRelationRow(row: RelationRow, ctx: RelationContext): string | undefined {
  if ((ctx.mode ?? 'typed') !== 'typed') return 'Relations need a typed collection';
  const name = row.name.trim();
  const named = nameError(name, 'Relation name');
  if (named) return named;
  const fields = ctx.fields ?? [];
  if (fields.some((f) => f.name === name)) return 'A field is already named "' + name + '"';
  if ((ctx.existing ?? []).includes(name)) return 'A relation named "' + name + '" already exists';
  if (!(RELATION_KINDS as readonly string[]).includes(row.kind)) return 'Unknown kind "' + row.kind + '"';
  const target = row.target.trim();
  if (!target) return 'Choose a target collection';
  const known = ctx.collections?.find((c) => c.name === target);
  if (ctx.collections && !known && target !== ctx.source) return 'Unknown target collection "' + target + '"';
  if (known && (known.mode ?? 'typed') !== 'typed') return '"' + target + '" is not a typed collection';
  if (!(ON_DELETE_RULES as readonly string[]).includes(row.on_delete)) return 'Unknown on delete rule "' + row.on_delete + '"';
  if (row.kind === 'many_to_many') {
    if (row.required) return 'A many-to-many cannot be required';
    if (row.on_delete === 'set_null') return 'A many-to-many cannot use set_null';
  } else if (row.required && row.on_delete === 'set_null') {
    return 'A required relation cannot use set_null';
  }
  const key = keyFieldName(row);
  if (key) {
    const clash = fields.find((f) => f.name === key);
    if (clash && (clash.type !== 'uuid' || (clash.default !== null && clash.default !== undefined))) {
      return 'The key field "' + key + '" exists but is not a uuid without a default';
    }
  }
  const inverse = row.inverse.trim();
  if (inverse) {
    const bad = nameError(inverse, 'Inverse name');
    if (bad) return bad;
    if (known?.fields.some((f) => f.name === inverse)) return '"' + inverse + '" is already a field of ' + target;
    if (known?.relations?.some((r) => r.name === inverse)) return '"' + inverse + '" is already a relation of ' + target;
  }
  return undefined;
}

/** Problems by row key. */
export function validateRelations(rows: readonly RelationRow[], ctx: RelationContext): Record<number, string> {
  const errors: Record<number, string> = {};
  const seen = new Set<string>();
  for (const row of rows) {
    const name = row.name.trim();
    const problem =
      validateRelationRow(row, ctx) ?? (seen.has(name) ? 'Duplicate relation name "' + name + '"' : undefined);
    if (problem) errors[row.key] = problem;
    seen.add(name);
  }
  return errors;
}

export function isValidRelations(errors: Record<number, string>): boolean {
  return Object.keys(errors).length === 0;
}

/** A row as the server takes it: only what is set, trimmed. */
export function toRelationInput(row: RelationRow): RelationInput {
  const input: RelationInput = {
    name: row.name.trim(),
    kind: row.kind,
    target: row.target.trim(),
    on_delete: row.on_delete
  };
  if (row.kind === 'many_to_one' && row.required) input.required = true;
  if (row.inverse.trim()) input.inverse = row.inverse.trim();
  if (row.description.trim()) input.description = row.description.trim();
  if (row.agent_hint.trim()) input.agent_hint = row.agent_hint.trim();
  return input;
}

export function toRelationInputs(rows: readonly RelationRow[]): RelationInput[] {
  return rows.map(toRelationInput);
}

const text = (value: string | undefined): string | null => {
  const trimmed = (value ?? '').trim();
  return trimmed === '' ? null : trimmed;
};

/** What changed against the saved relation, for PATCH; `null` clears a text. */
export function relationPatch(before: Relation, after: RelationRow): RelationPatch {
  const patch: RelationPatch = {};
  if (after.on_delete !== (before.on_delete ?? defaultOnDelete(before.kind))) patch.on_delete = after.on_delete;
  const required = after.kind === 'many_to_one' && after.required;
  if (required !== (before.required === true)) patch.required = required;
  if (text(after.inverse) !== text(before.inverse)) patch.inverse = text(after.inverse);
  if (text(after.description) !== text(before.description)) patch.description = text(after.description);
  if (text(after.agent_hint) !== text(before.agent_hint)) patch.agent_hint = text(after.agent_hint);
  return patch;
}

export function isEmptyPatch(patch: RelationPatch): boolean {
  return Object.keys(patch).length === 0;
}

/** One line for a table: "many-to-one -> authors". */
export function relationSummary(r: Pick<Relation, 'kind' | 'target'>): string {
  return relationKindLabel(r.kind) + ' -> ' + r.target;
}
