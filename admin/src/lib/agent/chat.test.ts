import { beforeEach, describe, expect, it, vi, type MockInstance } from 'vitest';
import type { ChangeSet } from '../api/types';
import { MOCK_MODELS } from '../mock/assistant';
import { Chat, type ChatRun } from './chat.svelte';
import { parsePlan, parseQuestions } from './dialogue';
import { McpClient, type ToolResult } from './mcp';
import { parseModels, type ModelOption } from './models';
import { McpHttpRunner, type ModelAdapter, type ModelTurn, type TurnUsage } from './runner';

const [opus, haiku] = parseModels(MOCK_MODELS);
const QUESTIONS = {
  questions: [
    { question: 'Which fields?', multiple: true, options: [{ label: 'Place' }, { label: 'Price' }] },
    { question: 'Who may see it?', options: [{ label: 'Everyone' }, { label: 'Our team' }] }
  ]
};
const PLAN = {
  title: 'Add a field',
  steps: [{ title: 'Look', size: 'small' }, { title: 'Prepare', size: 'small' }, { title: 'Approve', size: 'small', needs_approval: true }, { title: 'Check', size: 'small' }]
};
const use = (name: string, args: Record<string, unknown> = {}) => ({ id: name, name, arguments: args });
const usage = (cost: number | null = 0.01): TurnUsage => ({ input: 900, cached: 0, output: 100, cost });

let sets: Record<string, ChangeSet>;
let mcp: McpClient;
let callTool: MockInstance<McpClient['callTool']>;
const proposal = (allowed: boolean, status = 'proposed') =>
  ({ id: 'cs-1', status, abilities: { approve: { allowed }, reject: { allowed }, undo: { allowed } } }) as unknown as ChangeSet;

beforeEach(() => {
  sets = { 'cs-1': proposal(true) };
  mcp = new McpClient({ url: '/mcp', token: 'test' });
  vi.spyOn(mcp, 'listTools').mockResolvedValue(['describe_collection', 'propose_changes', 'invoke', 'find_capabilities'].map((name) => ({ name })));
  callTool = vi.spyOn(mcp, 'callTool').mockImplementation(async (name): Promise<ToolResult> => {
    if (name === 'propose_changes') return { ok: true, value: { id: 'cs-1', status: 'proposed', applied: false } };
    if (name === 'find_capabilities') return { ok: true, value: { capabilities: [{ name: 'items.a.search', effect: 'read' }, { name: 'items.a.create', effect: 'propose' }] } };
    return { ok: true, value: {} };
  });
});

/** A model that gives these turns one after the other, and what it was sent. */
function scripted(turns: ModelTurn[]) {
  const seen: Parameters<ModelAdapter['complete']>[0][] = [];
  const model: ModelAdapter = {
    async complete(input) {
      seen.push({ ...input, messages: structuredClone(input.messages) });
      input.signal?.throwIfAborted();
      const turn = turns[seen.length - 1];
      if (!turn) throw new Error('no more turns');
      return turn;
    }
  };
  return { model, seen, last: () => seen.at(-1)!.messages.at(-1) as { result: Record<string, unknown> } };
}

function open(turns: ModelTurn[], option: ModelOption = opus) {
  const script = scripted(turns);
  const report = vi.fn();
  const chat = new Chat({ watch: async (id) => sets[id] ?? null, report, added() {}, moved() {} });
  const run: ChatRun = { runner: new McpHttpRunner({ model: script.model }), mcp, model: option, adapter: () => script.model };
  return { chat, report, ...script, send: (text = 'Please help') => chat.send(text, run) };
}
const until = (test: () => boolean) => vi.waitFor(() => expect(test()).toBe(true));

describe('questions', () => {
  it('asks one at a time and hands the answers to the model', async () => {
    const { chat, send, last } = open([{ text: 'Two questions.', toolCalls: [use('ask_questions', QUESTIONS)] }, { text: 'Thanks' }]);
    const sent = send();
    await until(() => chat.phase === 'questions');
    expect(chat.mood).toBe('listening');
    chat.choose(1);
    chat.choose(0);
    chat.next();
    chat.back();
    chat.next();
    chat.write('Only members');
    chat.next();
    await sent;
    expect(last().result.answers).toEqual([
      { question: 'Which fields?', answer: 'Place, Price' },
      { question: 'Who may see it?', answer: 'Only members' }
    ]);
    expect(chat.entries.map((e) => e.kind)).toEqual(['me', 'agent', 'answers', 'agent']);
    expect(chat.phase).toBe('idle');
  });

  it('lets the assistant decide', async () => {
    const { chat, send, last } = open([{ toolCalls: [use('ask_questions', QUESTIONS)] }, { text: 'ok' }]);
    const sent = send();
    await until(() => chat.phase === 'questions');
    chat.next(true);
    chat.next(true);
    await sent;
    expect(last().result.answers).toMatchObject([{ answer: 'You decide.' }, { answer: 'You decide.' }]);
  });

  it('refuses questions nobody could answer', () => {
    expect(parseQuestions({ questions: [] })).toBeNull();
    expect(parseQuestions({ questions: [{ question: 'Why?', options: [{ label: 'One' }] }] })).toBeNull();
    expect(parseQuestions({ questions: Array(4).fill(QUESTIONS.questions[0]) })).toBeNull();
    expect(parsePlan({ title: 'x', steps: [{ size: 'small' }] })).toBeNull();
  });
});

describe('a plan', () => {
  const work: ModelTurn[] = [
    { toolCalls: [use('show_plan', PLAN)], usage: usage() },
    { toolCalls: [use('start_step', { step: 1 }), use('describe_collection')], usage: usage() },
    { toolCalls: [use('start_step', { step: 2 }), use('propose_changes')], usage: usage() },
    { text: 'All done', usage: usage() }
  ];

  it('runs nothing that changes data before the person starts it', async () => {
    const { chat, send, last } = open([
      { toolCalls: [use('propose_changes')] },
      { toolCalls: [use('find_capabilities')] },
      { toolCalls: [use('invoke', { name: 'items.a.create' })] },
      { toolCalls: [use('invoke', { name: 'items.a.search' })] },
      { text: 'ok' }
    ]);
    const sent = send();
    await sent;
    expect(callTool.mock.calls.map((c) => c[0])).toEqual(['find_capabilities', 'invoke']);
    expect(callTool.mock.calls[1][1]).toEqual({ name: 'items.a.search' });
    expect(last().result).toEqual({});
    expect(chat.plan).toBeNull();
  });

  it('follows the steps, waits for the approval and counts what each step used', async () => {
    const { chat, send, last, report } = open(work);
    const sent = send();
    await until(() => chat.phase === 'plan');
    expect(callTool).not.toHaveBeenCalled();
    chat.start(opus, true);
    await until(() => chat.phase === 'approval');
    expect(chat.plan).toMatchObject({ at: 2, limit: { kind: 'money' } });
    expect(chat.mood).toBe('waiting');
    sets['cs-1'] = proposal(true, 'applied');
    chat.settled(sets['cs-1']);
    await sent;
    expect(last().result.person_decision).toMatch(/is live/);
    expect(chat.plan).toMatchObject({ at: 4, outcome: 'done', planning: 1000, used: { tokens: 4000 } });
    expect(chat.plan!.steps.map((s) => s.tokens)).toEqual([2000, 0, 0, 1000]);
    expect(chat.plan!.used.cost).toBeCloseTo(0.04);
    expect(chat.mood).toBe('done');
    expect(report.mock.calls.flat()).toEqual([1000, 1000, 1000, 1000]);
  });

  it('does not wait when somebody else has to approve, and finishes once they did', async () => {
    sets['cs-1'] = proposal(false);
    const { chat, send, last } = open(work);
    const sent = send();
    await until(() => chat.phase === 'plan');
    chat.start(opus, true);
    await sent;
    expect(last().result.person_decision).toMatch(/not decided yet/);
    expect(chat.plan).toMatchObject({ at: 2, outcome: 'waiting' });
    chat.settled(proposal(false, 'applied'));
    expect(chat.plan!.at).toBe(3);
  });

  it('tells the model what should be different about a rejected change', async () => {
    const { chat, send, last } = open(work);
    const sent = send();
    await until(() => chat.phase === 'plan');
    chat.start(opus, true);
    await until(() => chat.phase === 'approval');
    chat.settled(proposal(true, 'rejected'), 'Make it shorter');
    await sent;
    expect(last().result).toMatchObject({ note: 'Make it shorter' });
  });

  it('shows a new plan when the person changes an answer or asks for something else', async () => {
    const { chat, send, seen } = open([
      { toolCalls: [use('ask_questions', QUESTIONS)] },
      { toolCalls: [use('show_plan', PLAN)] },
      { toolCalls: [use('show_plan', PLAN)] },
      { toolCalls: [use('show_plan', { ...PLAN, title: 'Third' })] },
      { text: 'ok' }
    ]);
    const sent = send();
    await until(() => chat.phase === 'questions');
    chat.next(true);
    chat.next(true);
    await until(() => chat.phase === 'plan');
    chat.changeAnswers();
    chat.next();
    chat.choose(1);
    chat.next();
    await until(() => seen.length === 3 && chat.phase === 'plan');
    expect(seen[2].messages.at(-1)).toMatchObject({ result: { decision: 'change', answers: [{}, { answer: 'Our team' }] } });
    chat.changePlan('Fewer steps');
    await until(() => seen.length === 4 && chat.phase === 'plan');
    expect(seen[3].messages.at(-1)).toMatchObject({ result: { decision: 'change', note: 'Fewer steps' } });
    expect(chat.entries.filter((e) => e.kind === 'plan')).toHaveLength(1);
    expect(chat.plan!.title).toBe('Third');
    chat.finish();
    await sent;
    expect(chat.plan).toBeNull();
  });

  it('gives the work to the chosen model without the reasoning of the first one', async () => {
    const first = scripted([{ thinking: [{ type: 'thinking', signature: 's' }], toolCalls: [use('show_plan', PLAN)] }]);
    const second = scripted([{ text: 'Done' }]);
    const chat = new Chat({ watch: async () => null, report() {}, added() {}, moved() {} });
    const sent = chat.send('go', { runner: new McpHttpRunner({ model: first.model }), mcp, model: opus, adapter: (m) => (m.id === haiku.id ? second.model : first.model) });
    await until(() => chat.phase === 'plan');
    chat.start(haiku, false);
    await sent;
    expect(JSON.stringify(second.seen[0].messages)).not.toContain('signature');
    expect(chat.model?.id).toBe(haiku.id);
  });
});

describe('stopping', () => {
  it('pauses at the limit, and goes on or ends as the person says', async () => {
    const { chat, send } = open([
      { toolCalls: [use('show_plan', PLAN)], usage: usage() },
      { toolCalls: [use('start_step', { step: 1 }), use('describe_collection')], usage: usage(5) },
      { toolCalls: [use('describe_collection')], usage: usage(9) }
    ]);
    const sent = send();
    await until(() => chat.phase === 'plan');
    chat.start(opus, true);
    await until(() => chat.phase === 'paused');
    expect(chat.paused).toBe('limit');
    expect(chat.mood).toBe('stuck');
    const more = chat.raised!.value;
    expect(more).toBeGreaterThan(5);
    chat.resume();
    await until(() => chat.phase === 'paused');
    expect(chat.limit!.value).toBe(more);
    chat.finish();
    await sent;
    expect(chat.plan!.outcome).toBe('stopped');
    expect(chat.entries.at(-1)).toMatchObject({ kind: 'problem', code: 'stopped' });
  });

  it('repeats the interrupted reply after a pause', async () => {
    let calls = 0;
    const model: ModelAdapter = {
      complete: ({ signal, onText }) => {
        onText?.('Hel');
        if (++calls > 1) return Promise.resolve({ text: 'Hello' });
        return new Promise((_, reject) => signal!.addEventListener('abort', () => reject(signal!.reason)));
      }
    };
    const chat = new Chat({ watch: async () => null, report() {}, added() {}, moved() {} });
    const sent = chat.send('hi', { runner: new McpHttpRunner({ model }), mcp, model: opus, adapter: () => model });
    await until(() => calls === 1);
    chat.stop();
    await until(() => chat.phase === 'paused');
    expect(chat.partial).toBe('');
    chat.resume();
    await sent;
    expect(calls).toBe(2);
    expect(chat.entries.at(-1)).toMatchObject({ reply: { text: 'Hello' } });
  });

  it('leaves nothing behind when another conversation takes over', async () => {
    const { chat, send } = open([{ toolCalls: [use('show_plan', PLAN)] }]);
    const sent = send();
    await until(() => chat.phase === 'plan');
    chat.reset();
    expect(await sent).toEqual({});
    expect(chat.entries).toEqual([]);
    expect(chat.phase).toBe('idle');
  });
});

describe('reactions', () => {
  it('go both ways, and the assistant hears of the one it got', async () => {
    const { chat, send, seen } = open([{ toolCalls: [use('react', { emoji: '👍' })] }, { text: 'Hello' }, { toolCalls: [use('react', { emoji: '💣' })] }, { text: 'Bye' }]);
    await send('Hi');
    expect(chat.entries[0]).toMatchObject({ kind: 'me', reaction: '👍' });
    chat.react(chat.entries.at(-1)!, '🎉');
    await send('Bye');
    expect(seen[2].messages.at(-1)).toMatchObject({ text: expect.stringContaining('🎉 (Celebrate)') });
    expect(chat.entries[2]).toMatchObject({ kind: 'me', text: 'Bye' });
    expect(chat.entries[2]).not.toHaveProperty('reaction');
    chat.react(chat.entries[1], '🎉');
    expect(chat.entries[1]).toMatchObject({ reaction: undefined });
  });
});
