import { describe, expect, it, vi } from 'vitest';
import type { ChangeSet } from '../api/types';
import { Chat } from './chat.svelte';
import { McpClient, McpError } from './mcp';
import { ServiceRunner } from './service';

const THREAD = '7d0f3a52-0d5c-4f0e-9f3c-0a4c1f1f7a11';
const QUESTIONS = [{ question: 'Which tone?', help: '', multiple: false, options: [{ label: 'Formal', help: '' }, { label: 'Friendly', help: '' }] }];
const PLAN = { title: 'Add a post', steps: [{ title: 'Write it', detail: '', size: 'small', needs_approval: false }, { title: 'Publish', detail: '', size: 'small', needs_approval: true }] };
const ANSWERED = { type: 'done', text: 'Done.' };

type Reply = object[] | { status: number; code: string; message: string } | 'open';

/** The service, giving these answers one after the other, and what it was sent. `open`: it writes and does not end. */
function open(...replies: Reply[]) {
  const sent: { path: string; body: unknown; token: string | null; signal: AbortSignal }[] = [];
  const fetch = async (url: string, init: RequestInit = {}) => {
    const signal = init.signal!;
    sent.push({
      path: url.slice(url.indexOf(THREAD) + THREAD.length), body: JSON.parse(String(init.body)),
      token: new Headers(init.headers).get('Authorization'), signal
    });
    const reply = replies[sent.length - 1];
    if (typeof reply === 'object' && 'status' in reply) return Response.json({ error: reply }, { status: reply.status });
    const events = reply === 'open' ? [{ type: 'text', delta: 'Half a' }] : reply;
    const body = new ReadableStream<Uint8Array>({
      start(stream) {
        for (const e of events) stream.enqueue(new TextEncoder().encode(`: still working\n\ndata: ${JSON.stringify(e)}\n\n`));
        if (reply === 'open') signal.addEventListener('abort', () => stream.error(signal.reason));
        else stream.close();
      }
    });
    return new Response(body, { headers: { 'Content-Type': 'text/event-stream' } });
  };
  const set = { id: 'cs-1', status: 'proposed', abilities: { approve: { allowed: true } } } as unknown as ChangeSet;
  const report = vi.fn();
  const chat = new Chat({ watch: async () => set, report, added() {}, moved() {} });
  const runner = new ServiceRunner({ baseUrl: 'https://cms.example', token: 'contentera_agt_a', thread: THREAD, fetch, busyWaitMs: 1 });
  const mcp = new McpClient({ url: '/mcp', token: 'test' });
  const send = (text = 'Write a post') => chat.send(text, { runner, mcp, model: null, adapter: () => { throw new Error('no model here'); } });
  return { chat, sent, send, set };
}
const waiting = (id: string, kind: string, asked: object) => ({ type: 'waiting', wait: { id, kind, ...asked } });
const until = (test: () => boolean) => vi.waitFor(() => expect(test()).toBe(true));

describe('the agent service', () => {
  it('asks, shows a plan and waits for the approval, and sends every answer back', async () => {
    const { chat, sent, send, set } = open(
      [{ type: 'react', emoji: '👍' }, { type: 'say', text: 'One question.' }, waiting('w1', 'questions', { questions: QUESTIONS })],
      [{ type: 'usage', input: 900, cached: 100, output: 100 }, waiting('w2', 'plan', { plan: PLAN })],
      [{ type: 'step', step: 1 }, { type: 'usage', input: 400, cached: 0, output: 100 }, { type: 'step', step: 2 },
        { type: 'tool', tool: 'propose_changes', arguments: { title: 'x' }, ok: true }, waiting('w3', 'change_set', { change_set: { id: 'cs-1', status: 'proposed' } })],
      [{ type: 'tool', tool: 'get_item', arguments: {}, ok: false, problem: 'no such item' }, { type: 'text', delta: 'Done' }, { ...ANSWERED, change_set: { id: 'cs-1' } }]
    );
    const done = send();
    await until(() => chat.phase === 'questions');
    expect(chat.entries[0]).toMatchObject({ kind: 'me', reaction: '👍' });
    chat.choose(1);
    chat.next();
    await until(() => chat.phase === 'plan');
    expect(chat.plan?.steps[1].approval).toBe(true);
    chat.start(null, false);
    await until(() => chat.phase === 'approval');
    expect(chat.plan).toMatchObject({ at: 1, planning: 1000 });
    chat.settled({ ...set, status: 'rejected' }, 'Shorter please');
    const { reply } = await done;
    expect(reply).toMatchObject({ text: 'Done.', changeSet: { id: 'cs-1' }, actions: [{ tool: 'propose_changes', ok: true }, { ok: false, summary: 'no such item' }] });
    expect(sent.map((s) => [s.path, s.body])).toEqual([
      ['/messages', { message: 'Write a post' }],
      ['/resume', { wait: 'w1', answer: { answers: [{ question: 'Which tone?', answer: 'Friendly' }] } }],
      ['/resume', { wait: 'w2', answer: { start: true } }],
      ['/resume', { wait: 'w3', answer: { outcome: 'changes', note: 'Shorter please' } }]
    ]);
    expect(sent.every((s) => s.token === 'Bearer contentera_agt_a')).toBe(true);
    expect(chat.total.tokens).toBe(1500);
  });

  it('closes the connection on a stop, and goes on from there once it is free', async () => {
    const { chat, sent, send } = open('open', { status: 409, code: 'busy', message: 'Still working' }, [ANSWERED]);
    const done = send();
    await until(() => chat.partial === 'Half a');
    chat.stop();
    await until(() => chat.phase === 'paused');
    expect(sent[0].signal.aborted).toBe(true);
    expect(sent).toHaveLength(1);
    chat.resume();
    expect((await done).reply?.text).toBe('Done.');
    expect(sent.slice(1).map((s) => [s.path, s.body])).toEqual([['/resume', { continue: true }], ['/resume', { continue: true }]]);
  });

  it('ends the work when the person finishes here', async () => {
    const { chat, sent, send } = open('open');
    const done = send();
    await until(() => chat.partial === 'Half a');
    chat.finish();
    await done;
    expect(sent[0].signal.aborted).toBe(true);
    expect(chat.entries.at(-1)).toMatchObject({ kind: 'problem', code: 'stopped' });
  });

  it('says when the token is refused, the work failed or the connection was lost', async () => {
    const refused = await open({ status: 401, code: 'token_refused', message: 'Contentera refused the agent token' }).send();
    expect(refused.error).toBeInstanceOf(McpError);
    expect(refused.error).toMatchObject({ status: 401, message: 'Contentera refused the agent token' });
    expect((await open([{ type: 'error', code: 'model_refused', message: 'Declined.' }]).send()).error).toMatchObject({ message: 'Declined.' });
    expect((await open([{ type: 'text', delta: 'Half' }]).send()).error).toMatchObject({ message: expect.stringContaining('connection') });
    expect((await open([waiting('w1', 'dance', {})]).send()).error).toMatchObject({ message: expect.stringContaining('cannot show') });
  });
});
