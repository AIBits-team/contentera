import { maxQuestions, questionKinds, type Question, type QuestionKind } from './questions';

const ask = (id: string, label: string, kind: QuestionKind): Question => ({ id, label, kind, required: true });
const starters: Record<string, Question[]> = {
  Contact: [ask('name', 'Name', 'short'), ask('email', 'Email', 'email'), ask('message', 'Message', 'long')],
  Signup: [ask('email', 'Email', 'email')],
  Registration: [ask('name', 'Name', 'short'), ask('email', 'Email', 'email')],
  Consent: [ask('email', 'Email', 'email')]
};
export const starterQuestions = (kind: string): Question[] => (starters[kind] ?? []).map((q) => ({ ...q }));

type Settings = { questions?: Question[]; source?: string; consent?: string; tracked?: boolean };
type FormBlock = { kind: string; nodeId?: string; settings?: Settings };
/** What is needed to check and keep the answers of one form. */
export type FormSpec = { source: string; questions: Question[]; consent: boolean; tracked: boolean };
/** Forms from before questions could be edited keep each answer in a field with the name of the question. */
export function formSpec({ kind, settings: o = {} }: FormBlock): FormSpec {
  return {
    source: o.source ?? '',
    questions: o.questions ?? starterQuestions(kind).map((q) => ({ ...q, field: q.id })),
    consent: !!o.consent || !o.questions,
    tracked: !!o.tracked
  };
}
/** The field that says whether an answer is new, read or spam. Only collections made for a form have it. */
export const stateField = 'inbox';
export const consentField = 'consent';
export function fieldsOf(spec: FormSpec) {
  return [
    ...new Set([
      ...spec.questions.map((q) => q.field ?? '').filter(Boolean),
      ...(spec.consent ? [consentField] : []),
      ...(spec.tracked ? [stateField] : [])
    ])
  ];
}
/** One answer as an entry of the collection. */
export function answerRow(spec: FormSpec, values: Record<string, string>, spam = false) {
  const row: Record<string, unknown> = {};
  for (const q of spec.questions) {
    const text = (values[q.id] ?? '').trim();
    if (q.field && text) row[q.field] = text;
  }
  if (spec.consent) row[consentField] = true;
  if (spec.tracked) row[stateField] = spam ? 'spam' : 'new';
  return row;
}

/** What the whole website needs for forms on a server away from Contentera. */
export type FormReach = {
  /** Where the website service answers on the internet */
  address?: string;
  /** Shown as a button in place of the forms, when there is no such address */
  email?: string;
};
function fail(message: string): never {
  throw Error(message);
}
export function parseReach(raw: unknown): FormReach | undefined {
  if (raw === undefined) return undefined;
  const { address, email } = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  if (typeof address === 'string' && address) {
    const url = URL.canParse(address) ? new URL(address) : null;
    if (url?.protocol !== 'https:' || url.origin !== address || address.length > 260)
      fail('Enter an address that starts with https://, without anything after the name.');
    return { address };
  }
  if (typeof email === 'string' && email) {
    if (email.length > 254 || !/^[\w.+-]+@[\w-]+(?:\.[\w-]+)+$/.test(email)) fail('Enter an email address, such as name@example.com.');
    return { email };
  }
  return undefined;
}

export function parseQuestions(raw: unknown): Question[] {
  if (!Array.isArray(raw) || !raw.length || raw.length > maxQuestions) fail('Use 1 to ' + maxQuestions + ' questions.');
  const ids = new Set<string>();
  const fields = new Set<string>();
  return raw.map((value) => {
    const { id, label, kind, required, choices, field } = (value ?? {}) as Record<string, unknown>;
    if (typeof id !== 'string' || !/^[a-z0-9_-]{1,60}$/i.test(id) || ids.has(id)) fail('Give each question its own identifier.');
    ids.add(id);
    if (typeof label !== 'string' || !label.trim() || label.length > 200) fail('Write a question of up to 200 characters.');
    if (typeof kind !== 'string' || !Object.hasOwn(questionKinds, kind)) fail('Choose a type for each question.');
    const q: Question = { id, label: label.trim(), kind: kind as QuestionKind };
    if (required === true) q.required = true;
    if (kind === 'choice') {
      const list = Array.isArray(choices) ? choices.map((c) => (typeof c === 'string' ? c.trim() : '')).filter(Boolean) : [];
      if (!list.length || list.length > 40 || list.some((c) => c.length > 120)) fail('Write 1 to 40 choices, one per line.');
      q.choices = [...new Set(list)];
    }
    if (field !== undefined && field !== '') {
      if (typeof field !== 'string' || !/^[a-z][a-z0-9_]{0,62}$/.test(field)) fail('Choose a field for each question.');
      if (fields.has(field)) fail('Two questions use the same field. Choose another field for one of them.');
      fields.add(field);
      q.field = field;
    }
    return q;
  });
}

/** The forms of a saved website by their identifier. */
export function formsIn(site: { pages: { blocks: FormBlock[] }[] }) {
  const found = new Map<string, FormSpec>();
  for (const block of site.pages.flatMap((p) => p.blocks))
    if (starters[block.kind] && block.nodeId) found.set(block.nodeId, formSpec(block));
  return found;
}
