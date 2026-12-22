/** Adding a field to an existing collection, or changing one (pure). */
import type { Collection, Field, FieldInput, FieldPatch, FieldStorage, FieldType } from './api/types';
import { isWorkflowField, managedKeyFields } from './api/types';
import { MAX_ANNOTATION, identifierError } from './collection-form';
import { buildFormFields, convertValue, toRaw } from './items/form';

/** Names people see for the field types. */
export const FIELD_TYPE_LABELS: Record<FieldType, string> = {
  string: 'Short text',
  text: 'Long text',
  integer: 'Whole number',
  bigint: 'Large whole number',
  decimal: 'Decimal number',
  boolean: 'Yes or no',
  timestamp: 'Date and time',
  uuid: 'Identifier',
  json: 'Structured data'
};

export interface FieldDraft {
  name: string;
  type: FieldType;
  required: boolean;
  unique: boolean;
  /** The default as typed; blank means none. */
  default: string;
  description: string;
  agent_hint: string;
  /** New fields of a hybrid collection only. */
  storage: FieldStorage;
}

const formField = (type: FieldType, nullable: boolean) =>
  buildFormFields({ name: '', fields: [{ name: '', type, nullable, unique: false, default: null }] })[0];

export function newFieldDraft(field?: Field): FieldDraft {
  return {
    name: field?.name ?? '',
    type: field?.type ?? 'string',
    required: field ? !field.nullable : false,
    unique: field?.unique ?? false,
    default: field?.default == null ? '' : String(toRaw(formField(field.type, true), field.default)),
    description: field?.description ?? '',
    agent_hint: field?.agent_hint ?? '',
    storage: 'typed'
  };
}

/** Fields the server keeps for a relation or the publishing workflow: they change with those. */
export function isManagedField(collection: Collection, name: string): boolean {
  return (
    managedKeyFields(collection).has(name) || (collection.workflow === 'draft_publish' && isWorkflowField(name))
  );
}

function defaultOf(draft: FieldDraft): ReturnType<typeof convertValue> {
  if (!draft.default.trim()) return { ok: true, value: null };
  return convertValue(formField(draft.type, !draft.required), draft.default);
}

export interface FieldDraftErrors {
  name?: string;
  default?: string;
  notes?: string;
}

/** `original` is the current name of the field being changed. */
export function checkFieldDraft(draft: FieldDraft, collection: Collection, original?: string): FieldDraftErrors {
  const errors: FieldDraftErrors = {};
  const name = draft.name.trim();
  const taken = [...collection.fields, ...(collection.relations ?? [])].some(
    (other) => other.name === name && other.name !== original
  );
  const nameError = identifierError(name, 'Field name') ?? (taken ? `"${name}" is already used here` : undefined);
  if (nameError) errors.name = nameError;
  const value = defaultOf(draft);
  if (!value.ok) errors.default = value.error;
  if ([draft.description, draft.agent_hint].some((text) => [...text.trim()].length > MAX_ANNOTATION)) {
    errors.notes = `Descriptions and hints can have at most ${MAX_ANNOTATION} characters`;
  }
  return errors;
}

/** The request for a new field. Assumes `checkFieldDraft` found nothing. */
export function toFieldInput(draft: FieldDraft, collection: Collection): FieldInput {
  const input: FieldInput = {
    name: draft.name.trim(),
    type: draft.type,
    nullable: !draft.required,
    unique: draft.unique
  };
  const value = defaultOf(draft);
  if (value.ok && value.value !== null) input.default = value.value;
  if (draft.description.trim()) input.description = draft.description.trim();
  if (draft.agent_hint.trim()) input.agent_hint = draft.agent_hint.trim();
  if (collection.mode === 'hybrid' && draft.storage === 'flex') input.storage = 'flex';
  return input;
}

/** Only what differs from the saved field; empty when nothing does. */
export function toFieldPatch(field: Field, draft: FieldDraft): FieldPatch {
  const before = newFieldDraft(field);
  const patch: FieldPatch = {};
  if (draft.name.trim() !== field.name) patch.name = draft.name.trim();
  if (draft.type !== field.type) patch.type = draft.type;
  if (draft.required !== before.required) patch.nullable = !draft.required;
  if (draft.unique !== field.unique) patch.unique = draft.unique;
  // A default has to match the type, so a new type sends it again in that type.
  if (draft.default !== before.default || (patch.type && before.default)) {
    const value = defaultOf(draft);
    if (value.ok) patch.default = value.value;
  }
  if (draft.description.trim() !== before.description) patch.description = draft.description.trim() || null;
  if (draft.agent_hint.trim() !== before.agent_hint) patch.agent_hint = draft.agent_hint.trim() || null;
  return patch;
}

/** What to do about existing items that do not fit a change. The server rolled it back; other messages stay as they are. */
export function explainMigrationError(message: string): string {
  if (!message.startsWith('migration failed')) return message;
  if (/contains null values/.test(message)) {
    return 'Nothing was changed: some items have no value for this field. Fill them in first, or leave the field optional.';
  }
  if (/could not create unique index|duplicate key/.test(message)) {
    return 'Nothing was changed: two or more items have the same value. Make the values different first.';
  }
  const value = /invalid input syntax for type [^:]+: "(.*)"/.exec(message)?.[1];
  if (value !== undefined) {
    return `Nothing was changed: the value "${value}" of an existing item does not fit the new type. Correct it first.`;
  }
  return message;
}
