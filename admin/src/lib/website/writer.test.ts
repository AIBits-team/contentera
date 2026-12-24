// @vitest-environment jsdom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import CodeWriter from './CodeWriter.svelte';

const row = (id: string, more: object = {}) => ({ id, name: id, connection: { name: 'Mine', status: 'ready' }, tools: true, billing: 'per_token', ...more });
const { sessionFetch } = vi.hoisted(() => ({ sessionFetch: vi.fn() }));
vi.mock('../api/events', () => ({ sessionFetch }));
vi.mock('../api', () => ({ isMock: false }));

let mounted: ReturnType<typeof mount> | null = null;
function close() {
  if (mounted) void unmount(mounted);
  mounted = null;
  document.body.replaceChildren();
}
afterEach(close);
const options = () => [...document.querySelectorAll('option')].map((o) => o.value);
const choice = () => document.querySelector('select')!;
async function open(data: object[], write = vi.fn()) {
  sessionFetch.mockResolvedValue(new Response(JSON.stringify({ data })));
  mounted = mount(CodeWriter, { target: document.body, props: { hint: '', label: 'Write', take: 'Use', offline: 'AI is offline.', use: () => {}, write } });
  await vi.waitFor(() => expect(sessionFetch).toHaveBeenCalled());
  await new Promise((done) => setTimeout(done));
  flushSync();
}
function pick(id: string) {
  choice().value = id;
  choice().dispatchEvent(new Event('change', { bubbles: true }));
  flushSync();
}

it('asks the chosen model and remembers it for the next element', async () => {
  // Writing code needs no tools. A model that cannot answer now is left out.
  const models = [
    row('small', { tools: false }),
    row('claude', { default: true }),
    row('chatgpt', { billing: 'plan' }),
    row('full', { connection: { name: 'Mine', status: 'limit_reached' } })
  ];
  const write = vi.fn(async (_wish: string, signal: AbortSignal, model: { complete: (input: object) => Promise<unknown> }) => {
    await model.complete({ system: '', messages: [], tools: [], signal }).catch(() => {});
    return { says: 'Done', make: {} };
  });
  await open(models, write);
  expect(options()).toEqual(['small', 'claude', 'chatgpt']);
  expect(choice().value).toBe('claude');
  expect(document.body.textContent).not.toContain('Manage usage');
  pick('chatgpt');
  expect(document.body.textContent).toContain('Using ChatGPT plan');

  const wish = document.querySelector('textarea')!;
  wish.value = 'Make it round';
  wish.dispatchEvent(new Event('input', { bubbles: true }));
  document.querySelector('form')!.requestSubmit();
  await vi.waitFor(() => expect(sessionFetch).toHaveBeenLastCalledWith('/agent/model', expect.objectContaining({ method: 'POST' })));
  expect(JSON.parse(sessionFetch.mock.lastCall![1].body).model).toBe('chatgpt');

  close();
  await open(models);
  expect(choice().value).toBe('chatgpt');
  close();
  // Disconnected since: the default answers again.
  await open(models.slice(0, 2));
  expect(choice().value).toBe('claude');
});

it('says when no model can answer', async () => {
  await open([row('full', { connection: { name: 'Mine', status: 'needs_attention' } })]);
  expect(document.body.textContent).toContain('AI is offline.');
  expect(document.querySelector('form')).toBeNull();
});
