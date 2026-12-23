/**
 * The collection being set up: what a person fills in on the setup screens, how it is checked and
 * what is sent to the server.
 */
import { displayNameOf, generatedName } from '#lib/collection-name.ts';
import {
  isWorkflowField,
  type Collection,
  type CreateCollectionInput,
  type FieldType,
  type RelationInput
} from '../api/types';
import { newRow, toRequest } from '../collection-form';
import { MAX_RELATION_NAME, defaultOnDelete } from '../collection-relations';

/** The answer types offered here. The advanced editor has the rest. */
export const ANSWER_TYPES: readonly { type: FieldType; label: string }[] = [
  { type: 'string', label: 'Short text' },
  { type: 'text', label: 'Long text' },
  { type: 'decimal', label: 'Number' },
  { type: 'integer', label: 'Whole number' },
  { type: 'timestamp', label: 'Date & time' },
  { type: 'boolean', label: 'Yes / no' }
];
export const typeLabel = (type: FieldType) => ANSWER_TYPES.find((t) => t.type === type)?.label ?? type;

export const SUGGESTIONS: readonly { label: string; type: FieldType }[] = [
  { label: 'Tags', type: 'string' },
  { label: 'Publish date', type: 'timestamp' },
  { label: 'Author', type: 'string' },
  { label: 'Link', type: 'string' }
];

export interface Question {
  key: number;
  label: string;
  /** The field name in the database and the APIs. */
  alias: string;
  /** The alias was typed by hand, so it no longer follows the label. */
  custom: boolean;
  type: FieldType;
  required: boolean;
  /** Example answer for the preview. */
  sample: string;
}

export const LINK_KINDS = {
  many_to_one: 'Many to one',
  one_to_many: 'One to many',
  one_to_one: 'One to one',
  many_to_many: 'Many to many'
} as const;
export type LinkKind = keyof typeof LINK_KINDS;

/** A connection between the new collection and one that exists. */
export interface Link {
  key: number;
  /** The existing collection. */
  other: string;
  /** Drawn from the new collection to the other one; `kind` reads in the same direction. */
  outgoing: boolean;
  kind: LinkKind;
  label: string;
}

export interface Draft {
  name: string;
  questions: readonly Question[];
  links: readonly Link[];
  /** Keep entries private until someone publishes them. */
  drafts: boolean;
}

const MAX_COLLECTION = 61;
const MAX_FIELD = 63;
const SYSTEM = ['id', 'created_at', 'updated_at'];

let nextKey = 1;

/** "Tiêu đề chính" becomes "tieu_de_chinh". */
export function aliasOf(label: string): string {
  return label
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .replaceAll('đ', 'd')
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '');
}

/** "event_name" becomes "Event name". */
export const pretty = generatedName;

export function newQuestion(partial: Partial<Omit<Question, 'key'>> = {}): Question {
  const label = partial.label ?? '';
  return {
    key: nextKey++,
    label,
    alias: aliasOf(label),
    custom: false,
    type: 'string',
    required: false,
    sample: '',
    ...partial
  };
}

/** Either way it is drawn, a new connection starts as a choice on the new collection's own form. */
export function newLink(other: string, outgoing: boolean): Link {
  return { key: nextKey++, other, outgoing, kind: outgoing ? 'many_to_one' : 'one_to_many', label: pretty(other) };
}

/**
 * Which side stores the connection. The key of a one-to-many lives on the "many" side (ADR-019), so
 * "one new entry has many of theirs" adds a question to the other collection.
 */
export function storedOnOther(link: Pick<Link, 'kind' | 'outgoing'>): boolean {
  return link.outgoing ? link.kind === 'one_to_many' : link.kind === 'many_to_one';
}

/** Can an entry of the new collection choose several of the other's? */
export const choosesMany = (link: Pick<Link, 'kind'>) => link.kind === 'many_to_many';

export interface Problems {
  name?: string;
  fields?: string;
  labels: Record<number, string>;
  aliases: Record<number, string>;
  links: Record<number, string>;
}

export function checkDraft(draft: Draft, collections: readonly Collection[]): Problems {
  const problems: Problems = { labels: {}, aliases: {}, links: {} };
  const id = aliasOf(draft.name);
  if (!draft.name.trim()) problems.name = 'Give your collection a name.';
  else if (!/^[a-z]/.test(id)) problems.name = 'Start the name with a letter from A to Z.';
  else if (id.length > MAX_COLLECTION) problems.name = 'Use a shorter name.';
  else if (collections.some((c) => c.name === id)) problems.name = `You already have a collection called ${displayNameOf(id, collections)}.`;

  if (!draft.questions.length) problems.fields = 'Add at least one question.';
  const used = new Set<string>();
  for (const q of draft.questions) {
    if (!q.label.trim()) problems.labels[q.key] = 'Give every question a name.';
    else if (!/^[a-z][a-z0-9_]*$/.test(q.alias)) problems.aliases[q.key] = 'Start each alias with a letter from a to z.';
    else if (q.alias.length > MAX_FIELD) problems.aliases[q.key] = `Keep each alias under ${MAX_FIELD + 1} characters.`;
    else if (SYSTEM.includes(q.alias)) problems.aliases[q.key] = `Contentera already uses "${q.alias}". Choose another alias.`;
    else if (draft.drafts && isWorkflowField(q.alias)) problems.aliases[q.key] = `Drafts already use "${q.alias}". Choose another alias.`;
    else if (used.has(q.alias)) problems.aliases[q.key] = 'Each alias must be different.';
    used.add(q.alias);
  }

  for (const link of draft.links) {
    const alias = aliasOf(link.label);
    if (!/^[a-z]/.test(alias)) problems.links[link.key] = 'Start the label with a letter from A to Z.';
    else if (alias.length > MAX_RELATION_NAME) problems.links[link.key] = 'Use a shorter label.';
    else if (used.has(alias) || used.has(alias + '_id') || SYSTEM.includes(alias)) {
      problems.links[link.key] = `"${link.label.trim()}" is already used on this form. Choose another label.`;
    }
    used.add(alias);
  }
  return problems;
}

/** The first problem in reading order, or undefined when the draft is ready. */
export function firstProblem(p: Problems): string | undefined {
  return p.name ?? p.fields ?? Object.values(p.labels)[0] ?? Object.values(p.aliases)[0] ?? Object.values(p.links)[0];
}

/** Keep the wording when the stored name cannot give it back. */
const wording = (label: string, name: string) =>
  pretty(name).toLowerCase() === label.trim().toLowerCase() ? '' : label.trim();

/** A name for the question added to the other collection that nothing there uses yet. */
function freeName(base: string, other: string, collections: readonly Collection[]): string {
  const target = collections.find((c) => c.name === other);
  const taken = new Set([
    ...SYSTEM,
    ...(target?.fields ?? []).map((f) => f.name),
    ...(target?.relations ?? []).map((r) => r.name),
    ...collections.flatMap((c) => (c.relations ?? []).filter((r) => r.target === other).map((r) => r.inverse ?? ''))
  ]);
  const root = base.slice(0, MAX_RELATION_NAME - 3);
  let name = root;
  for (let n = 2; taken.has(name) || taken.has(name + '_id'); n++) name = `${root}_${n}`;
  return name;
}

export interface SetupRequest {
  create: Omit<CreateCollectionInput, 'confirm'>;
  /** Added to existing collections once the new one exists. */
  after: { collection: string; relation: RelationInput }[];
}

export function buildRequest(draft: Draft, collections: readonly Collection[]): SetupRequest {
  const id = aliasOf(draft.name);
  const rows = draft.questions.map((q) =>
    newRow({ name: q.alias, type: q.type, nullable: !q.required, description: wording(q.label, q.alias) })
  );
  const relations: RelationInput[] = [];
  const after: SetupRequest['after'] = [];
  for (const link of draft.links) {
    const name = aliasOf(link.label);
    const described = wording(link.label, name);
    if (storedOnOther(link)) {
      after.push({
        collection: link.other,
        relation: {
          name: freeName(id, link.other, collections),
          kind: 'many_to_one',
          target: id,
          on_delete: defaultOnDelete('many_to_one'),
          inverse: name
        }
      });
      continue;
    }
    const kind = link.kind === 'many_to_many' ? 'many_to_many' : 'many_to_one';
    // A one-to-one is a many-to-one whose key is unique: the relation adopts the declared field.
    if (link.kind === 'one_to_one') rows.push(newRow({ name: name + '_id', type: 'uuid', nullable: true, unique: true }));
    relations.push({
      name,
      kind,
      target: link.other,
      on_delete: defaultOnDelete(kind),
      ...(described ? { description: described } : {})
    });
  }
  const create = toRequest(id, rows, undefined, draft.drafts);
  create.display_name = draft.name.trim();
  if (relations.length) create.relations = relations;
  return { create, after };
}
