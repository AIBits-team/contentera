/** Where the answers of a form are kept: the collection, and what visitors may do with it. */
import { api, PUBLIC_ROLE_ID, type Collection, type CreateCollectionInput, type FieldInput, type Item, type Permission } from '../api';
import { consentField, fieldsOf, formSpec, stateField } from './form';
import { forms } from './catalog';
import type { Question } from './questions';
import type { Block, Site } from './site';

export type AnswerState = 'new' | 'read' | 'spam';
const states: AnswerState[] = ['new', 'read', 'spam'];

/** A question as a field name: "Bạn muốn gì?" becomes ban_muon_gi. */
export function fieldName(label: string, taken: string[]) {
  let name = label
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .replace(/[đĐ]/g, 'd')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^[^a-z]+/, '')
    .slice(0, 40)
    .replace(/_+$/, '');
  // Single words can be reserved by the database, such as "order" or "from".
  if (!name.includes('_') && !['name', 'email', 'phone', 'message', 'subject', 'company'].includes(name))
    name = name ? name + '_answer' : 'answer';
  if (/^(current|session|created|updated|published)_/.test(name)) name = 'visitor_' + name;
  let free = name;
  for (let n = 2; taken.includes(free); n++) free = name + '_' + n;
  return free;
}
const fieldFor = (q: Question): FieldInput => ({
  name: q.field!,
  type: q.kind === 'long' ? 'text' : 'string',
  nullable: true,
  description: q.label
});
/** Every question gets a field. Fields that are set already stay. */
function mapped(questions: Question[], reserved: string[]) {
  const taken = [...reserved, consentField, stateField, ...questions.map((q) => q.field ?? '')];
  return questions.map((q) => {
    if (q.field) return q;
    const field = fieldName(q.label, taken);
    taken.push(field);
    return { ...q, field };
  });
}
const extra: FieldInput[] = [
  { name: consentField, type: 'boolean', nullable: true, description: 'The visitor ticked the consent box' },
  { name: stateField, type: 'string', nullable: true, description: 'new, read or spam' }
];

/** Visitors can add an entry with these fields. Returns what was allowed before, to undo it. */
export async function letVisitorsSend(source: string, fields: string[], tracked: boolean) {
  const all = await api.getPermissions(PUBLIC_ROLE_ID);
  const before = all.find((p) => p.collection === source && p.action === 'create') ?? null;
  const next: Permission = before
    ? { ...before, fields: before.fields && [...new Set([...before.fields, ...fields])] }
    : {
        collection: source,
        action: 'create',
        fields,
        filter: null,
        validation: tracked ? { [stateField]: { _in: ['new', 'spam'] } } : null,
        presets: null
      };
  await api.setPermissions(PUBLIC_ROLE_ID, [...all.filter((p) => p !== before), next]);
  return before;
}
/** Create a collection for one form. The result goes into the settings of the form. */
export async function createStore(block: Block) {
  const { collections } = await api.getSchema();
  const base = block.kind.toLowerCase() + '_answers';
  let n = 1;
  const nameOf = () => (n > 1 ? base + '_' + n : base);
  while (collections.some((c) => c.name === nameOf())) n++;
  const questions = mapped(formSpec(block).questions.map((q) => ({ ...q, field: undefined })), []);
  const input: CreateCollectionInput = {
    name: nameOf(),
    display_name: block.kind + ' answers' + (n > 1 ? ' ' + n : ''),
    description: 'Answers that visitors sent with a website form. Website Studio shows them under Answers.',
    fields: [...questions.map(fieldFor), ...extra]
  };
  await api.createCollection(input);
  const settings = { ...block.settings, source: input.name, questions, tracked: true };
  await letVisitorsSend(input.name, [...questions.map((q) => q.field!), consentField, stateField], true);
  return settings;
}
/** Add a field for each question that was written after the collection was made. */
export async function completeStore(block: Block) {
  const { source, questions: all, tracked } = formSpec(block);
  const known = (await api.getSchema()).collections.find((c) => c.name === source);
  if (!known) throw Error('The collection for these answers does not exist any more. Set up answers again.');
  const questions = mapped(all, known.fields.map((f) => f.name));
  for (const q of questions) if (!known.fields.some((f) => f.name === q.field)) await api.addField(source, fieldFor(q));
  const settings = { ...block.settings, questions };
  await letVisitorsSend(source, fieldsOf(formSpec({ ...block, settings })), tracked);
  return settings;
}
/** Fields of an existing collection that can hold the answer to a question. */
export const fitting = (c: Collection | undefined) =>
  (c?.fields ?? []).filter((f) => ['string', 'text'].includes(f.type) && !['status', stateField].includes(f.name)).map((f) => f.name);

/** Every form of a website whose answers are kept somewhere. Forms that share a collection appear once. */
export function answerForms(site: Site) {
  const list: { source: string; name: string; block: Block }[] = [];
  for (const page of site.pages)
    for (const block of page.blocks) {
      const source = forms.includes(block.kind) ? block.settings?.source : '';
      if (source && !list.some((f) => f.source === source)) list.push({ source, name: block.kind + ' on ' + page.name, block });
    }
  return list;
}
export const hasForms = (site: Site) => site.pages.some((p) => p.blocks.some((b) => forms.includes(b.kind)));

const pageSize = 50;
export async function answersOf(source: string, tracked: boolean, show: 'all' | 'new' | 'spam', offset = 0) {
  const filter = tracked ? { [stateField]: show === 'all' ? { _neq: 'spam' } : { _eq: show } } : {};
  const { data } = await api.listItems(source, { filter, sort: ['-created_at'], limit: pageSize + 1, offset, totalCount: false });
  return { items: data.slice(0, pageSize), more: data.length > pageSize };
}
export function stateOf(item: Item): AnswerState {
  return states.find((s) => s === item[stateField]) ?? 'read';
}
export const mark = (source: string, item: Item, state: AnswerState) => api.updateItem(source, item.id, { [stateField]: state });

const cell = (value: unknown) => {
  const text = value === null || value === undefined ? '' : String(value);
  // A spreadsheet would run text that starts like a formula.
  const safe = /^[=+\-@\t\r]/.test(text) && !/^\+[\d\s().-]+$/.test(text) ? "'" + text : text;
  return /[",\r\n]/.test(safe) ? '"' + safe.replaceAll('"', '""') + '"' : safe;
};
export function csv(questions: Question[], items: Item[]) {
  const rows = [
    ['Sent', ...questions.map((q) => q.label)],
    ...items.map((item) => [item.created_at, ...questions.map((q) => item[q.field ?? ''])])
  ];
  // The mark at the start tells Excel that Vietnamese letters follow.
  return '\ufeff' + rows.map((row) => row.map(cell).join(',')).join('\r\n') + '\r\n';
}
export async function everyAnswer(source: string, tracked: boolean, show: 'all' | 'new' | 'spam') {
  const items: Item[] = [];
  for (let more = true; more && items.length < 20000; ) {
    const next = await answersOf(source, tracked, show, items.length);
    items.push(...next.items);
    more = next.more;
  }
  return items;
}
