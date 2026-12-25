/**
 * A deterministic stand-in for a model. It reads the same conversation a model would and answers with
 * the same tool calls, so questions, plans, approvals and costs can be used and tested without one.
 * It knows two jobs: add a field to a collection, and create a small collection.
 */
import type { ModelAdapter, ModelMessage, ModelToolCall, ModelTurn } from './runner';

const TYPE_WORDS: Array<[RegExp, string]> = [
  [/\b(?:short text|string|single line)\b/i, 'string'],
  [/\b(?:long text|text|paragraph)\b/i, 'text'],
  [/\b(?:whole number|integer|number|count)\b/i, 'integer'],
  [/\b(?:yes\/no|yes or no|boolean|checkbox|flag)\b/i, 'boolean'],
  [/\b(?:decimal|price|amount)\b/i, 'decimal'],
  [/\b(?:date and time|timestamp|date)\b/i, 'timestamp']
];

const typeOf = (words: string): string => TYPE_WORDS.find(([re]) => re.test(words))?.[1] ?? 'text';

export interface AddFieldIntent {
  field: string;
  collection: string;
  type: string;
}

/**
 * Understands requests like "add a new text field called subtitle to articles", "Please add a yes/no field
 * named featured to the articles collection". Returns null for anything else.
 */
export function parseAddField(message: string): AddFieldIntent | null {
  const text = message.trim();
  const m =
    /\badd\b\s+(?:a|an|the|one)?\s*(?:new\s+)?(?<type>[a-z/ ]*?)\s*field\s+(?:called|named|with the name)?\s*["'`]?(?<field>[a-z][a-z0-9_]*)["'`]?\s+(?:to|on|in|for)\s+(?:the\s+)?["'`]?(?<collection>[a-z][a-z0-9_]*)["'`]?/i.exec(
      text
    );
  if (!m?.groups) return null;
  return {
    field: m.groups.field.toLowerCase(),
    collection: m.groups.collection.toLowerCase(),
    type: typeOf(m.groups.type ?? '')
  };
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const nameFrom = (words: string): string =>
  words.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^[_0-9]+|_+$/g, '').slice(0, 40);
const titled = (name: string): string => name[0].toUpperCase() + name.slice(1).replaceAll('_', ' ');

/** A job once everything it needs is known. */
interface Job {
  collection: string;
  op: Record<string, unknown>;
  title: string;
  /** What the change does, as in "I proposed adding ...". */
  doing: string;
  live: string;
  creates: boolean;
  /** The field to add, to see whether it is there already. */
  field?: string;
}

type Need = { questions: Record<string, unknown>[]; intro: string };

const EXTRA: Record<string, { name: string; type: string }> = {
  'Date and time': { name: 'starts_at', type: 'timestamp' },
  Place: { name: 'place', type: 'string' },
  Price: { name: 'price', type: 'decimal' },
  Speaker: { name: 'speaker', type: 'string' }
};

function understand(text: string, answers: string[] | null): Job | Need | null {
  let add = parseAddField(text);
  const vague = /\badd\b.*\bfield\b.*\b(?:to|on|in|for)\s+(?:the\s+)?["'`]?([a-z][a-z0-9_]*)/i.exec(text);
  if (!add && vague) {
    if (!answers) {
      return {
        intro: 'Happy to help. Two quick questions, so I add the right field.',
        questions: [
          {
            question: `What should the new field in ${vague[1]} hold?`,
            help: 'Choose one.',
            options: [
              { label: 'Short text', help: 'A name or one line.' },
              { label: 'Long text', help: 'A description or several lines.' },
              { label: 'Yes or no' },
              { label: 'Date and time' },
              { label: 'Whole number' }
            ]
          },
          {
            question: 'What should it be called?',
            help: 'You can write your own name below.',
            options: [{ label: 'subtitle' }, { label: 'summary' }, { label: 'featured' }]
          }
        ]
      };
    }
    add = { collection: vague[1].toLowerCase(), type: typeOf(answers[0] ?? ''), field: nameFrom(answers[1] ?? '') || 'subtitle' };
  }
  if (add) {
    return {
      collection: add.collection,
      field: add.field,
      creates: false,
      op: { kind: 'schema', action: 'add_field', collection: add.collection, field: { name: add.field, type: add.type } },
      title: `Add field "${add.field}" to "${add.collection}"`,
      doing: `adding the field "${add.field}" to "${add.collection}"`,
      live: `the field "${add.field}" is now part of "${add.collection}"`
    };
  }
  const wanted = /\b(?:show|manage|list|collect)\s+our\s+([a-z]+)|\bcollection\s+(?:called|named|for|of)\s+["'`]?([a-z][a-z0-9_]*)/i.exec(text);
  const collection = nameFrom(wanted?.[1] ?? wanted?.[2] ?? '');
  if (!collection) return null;
  if (!answers) {
    return {
      intro: 'Happy to help with that. Two quick questions, so I build the right thing.',
      questions: [
        {
          question: `What should each entry in ${titled(collection)} show?`,
          help: 'Choose as many as you like. Every entry also gets a title and a description.',
          multiple: true,
          options: Object.keys(EXTRA).map((label) => ({ label }))
        },
        {
          question: 'May two entries have the same title?',
          help: 'Choose one.',
          options: [
            { label: 'Yes', help: 'For example the same workshop on two dates.' },
            { label: 'No', help: 'Every title has to be different.' }
          ]
        }
      ]
    };
  }
  const extra = answers[0] ? Object.keys(EXTRA).filter((label) => answers[0].includes(label)) : ['Date and time', 'Place'];
  const fields = [
    { name: 'title', type: 'string', nullable: false, unique: answers[1] === 'No' },
    { name: 'description', type: 'text' },
    ...extra.map((label) => EXTRA[label])
  ];
  return {
    collection,
    creates: true,
    op: { kind: 'schema', action: 'create_collection', name: collection, fields },
    title: `Create the collection "${collection}"`,
    doing: `the collection "${collection}" with ${fields.length} fields`,
    live: `the collection "${collection}" is ready for your first entry`
  };
}

const plan = (job: Job) => ({
  title: job.creates ? `Create the collection ${titled(job.collection)}` : titled(job.doing.replace(/^adding/, 'add')).replaceAll('"', ''),
  steps: [
    { title: `Look at ${job.collection}`, detail: 'Reads only, changes nothing.', size: 'small' },
    { title: 'Prepare the change', detail: `Proposes ${job.doing.replace(/^adding /, '')}.`, size: 'medium' },
    { title: 'Approve the change', detail: 'Nothing goes live before this.', size: 'small', needs_approval: true },
    { title: 'Check the result', detail: 'Confirms what is live.', size: 'small' }
  ]
});

let calls = 0;
const call = (name: string, args: Record<string, unknown>): ModelToolCall => ({ id: `scripted-${++calls}`, name, arguments: args });

/** The next turn of the script, from the conversation alone. */
export function nextTurn(messages: ModelMessage[]): ModelTurn {
  const from = messages.findLastIndex((m) => m.role === 'user');
  const asked = messages[from];
  const text = asked?.role === 'user' ? asked.text : '';
  const results = new Map<string, Record<string, unknown>>();
  let request = text;
  let given: unknown;
  let another = false;
  for (const m of messages.slice(from + 1)) {
    if (m.role !== 'tool' || !isObj(m.result)) continue;
    results.set(m.name, m.result);
    if (Array.isArray(m.result.answers)) given = m.result.answers;
    if (m.name === 'show_plan') another = m.result.decision === 'change' && !m.result.answers;
    // A wish for another plan can be a complete request of its own.
    if (another && parseAddField(String(m.result.note))) request = String(m.result.note);
  }

  if (/\b(?:thanks|thank you|great|perfect)\b/i.test(text) && !parseAddField(text)) {
    return results.has('react') ? { text: 'You are welcome.' } : { toolCalls: [call('react', { emoji: '❤️' })] };
  }

  const answers = Array.isArray(given)
    ? given.map((a) => (isObj(a) && a.answer !== 'You decide.' ? String(a.answer) : ''))
    : null;
  const job = understand(request, answers);
  if (!job) {
    return {
      text: 'I can only add a field to a collection or create a small one. Try: "Add a text field called subtitle to articles".'
    };
  }
  if ('questions' in job) {
    return { text: job.intro, toolCalls: [call('react', { emoji: '👍' }), call('ask_questions', { questions: job.questions })] };
  }

  const shown = results.get('show_plan');
  if (another && request === text) {
    const note = String(shown?.note ?? '');
    return { text: `I cannot follow "${note.slice(0, 120)}" without an AI model. Please send the whole request again.` };
  }
  if (shown?.decision !== 'start') {
    return { text: 'Here is my plan. Nothing changes until you press Start.', toolCalls: [call('show_plan', plan(job))] };
  }

  const seen = results.get('describe_collection');
  if (!seen) {
    return { toolCalls: [call('start_step', { step: 1 }), call('describe_collection', { collection: job.collection })] };
  }
  const problem = isObj(seen.error) ? seen.error : null;
  if (!job.creates && problem) {
    return {
      text:
        problem.code === 'not_found' || problem.code === 'forbidden'
          ? `I cannot see a collection called "${job.collection}", so I did not propose anything.`
          : String(problem.message)
    };
  }
  if (job.creates && !problem) return { text: `There is already a collection called "${job.collection}", so I changed nothing.` };
  if (job.field && Array.isArray(seen.fields) && seen.fields.some((f) => isObj(f) && f.name === job.field)) {
    return { text: `"${job.collection}" already has a field called "${job.field}", so I changed nothing.` };
  }

  const sent = results.get('propose_changes');
  if (!sent) {
    const args = { title: job.title, reason: `Requested in the assistant: ${text.trim().slice(0, 500)}`, ops: [job.op] };
    return { toolCalls: [call('start_step', { step: 2 }), call('propose_changes', args)] };
  }
  if (isObj(sent.error)) return { text: String(sent.error.message) };
  const decided = String(sent.person_decision ?? '');
  if (sent.applied === true || decided.startsWith('approved')) {
    return results.has('get_change_set')
      ? { text: `Done: ${job.live}. You can undo it from Reviews.` }
      : { toolCalls: [call('start_step', { step: 4 }), call('get_change_set', { id: sent.id })] };
  }
  if (decided.startsWith('rejected')) return { text: 'All right, I changed nothing. Tell me what you want instead.' };
  if (sent.status === 'proposed') {
    return { text: `I proposed ${job.doing}. It is not live yet: a reviewer has to approve it first.` };
  }
  const reasons = isObj(sent.decision) && Array.isArray(sent.decision.reasons) ? sent.decision.reasons.join(' ') : '';
  return { text: `The change was not accepted: ${reasons || String(sent.next_step ?? 'see Reviews')}` };
}

export const scriptedModel: ModelAdapter = {
  async complete({ messages, onText }) {
    const turn = nextTurn(messages);
    if (turn.text) onText?.(turn.text);
    return turn;
  }
};
