/**
 * Mock mode only: sample answers of `GET /ai/models` and a model that answers from the script of the demo
 * agent, with the pauses and the token counts of a real one. The prices are examples.
 */
import type { ModelAdapter } from '../agent/runner';
import { requestCost, type ModelOption } from '../agent/models';
import { nextTurn } from '../agent/scripted';
import { textTokens } from '../agent/estimate';
import { api } from '../api';
import type { FetchLike } from '../api/client';
import type { ChangeSet } from '../api/types';
import { editableSite, parseSite } from '../website/site';

const price = (input: string, cached_input: string | null, output: string, above: object | null = null) => ({
  currency: 'USD', per_tokens: 1000000, input, cached_input, output, above, source: 'price_list', as_of: '2026-12-24'
});
const model = (connection: string, provider: string, name: string, billing: string, cost: object | null, more = {}) => ({
  id: `mock/${name}`,
  connection: { id: `mock-${provider}`, name: connection, provider, status: 'ready' },
  model: name, name, default: false, tools: true, counts_input: false,
  context_tokens: 1000000, max_output_tokens: 128000, billing, price: cost, ...more
});

export const MOCK_MODELS = {
  data: [
    model('Claude', 'anthropic', 'Claude Opus 5.6', 'per_token', price('4.00', '0.20', '20.00'), { default: true }),
    model('Claude', 'anthropic', 'Claude Haiku 5.5', 'per_token',
      price('0.10', null, '0.50', { input_tokens: 100000, input: '0.50', cached_input: null, output: '2.50' })),
    model('OpenAI', 'openai', 'GPT-6.2 Sol', 'per_token', price('2.00', null, '10.00')),
    model('ChatGPT sign-in', 'chatgpt', 'GPT-6.3 Astra', 'plan', null),
    model('Your server', 'ollama', 'Local model', 'free', null)
  ]
};

const wait = (ms: number, signal?: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const timer = setTimeout(resolve, ms);
    signal?.addEventListener('abort', () => {
      clearTimeout(timer);
      reject(signal.reason);
    }, { once: true });
  });

export function mockModel(option: ModelOption): ModelAdapter {
  return {
    async complete({ system, messages, tools, signal, onText }) {
      signal?.throwIfAborted();
      await wait(500, signal);
      const turn = nextTurn(messages);
      for (const word of turn.text?.match(/\S+\s*/g) ?? []) {
        onText?.(word);
        await wait(12, signal);
      }
      const used = {
        input: textTokens(system + JSON.stringify(messages) + JSON.stringify(tools)),
        cached: 0,
        output: textTokens(JSON.stringify(turn)) + 60
      };
      return { ...turn, usage: { ...used, cost: option.price ? requestCost(option.price, used) : null } };
    }
  };
}

const DIRECTIONS = [
  { label: 'Quiet', help: 'White, dark green and a narrow serif.', theme: { accent: '#2f5d50', font: 'Lora' } },
  { label: 'Bold', help: 'Large letters in red.', theme: { accent: '#b3261e', font: 'Montserrat' } },
  { label: 'Friendly', help: 'Rounded letters and a warm purple.', theme: { accent: '#6b3fa0', font: 'Lexend' } }
];
const HEADING = 'New here? Start with one walk.';

type Sent = { message?: string; answer?: { start?: boolean; answers?: unknown; outcome?: string; note?: string } };

/** The website designer: directions to choose from, a plan, and one change to a website that is there. */
async function design({ message, answer }: Sent): Promise<object[]> {
  // With the rights of the person, because the mock's agents may not use a collection that was just made.
  const { data: [item] } = await api.listItems('studio_sites', { fields: ['id', 'document'], limit: 1 });
  if (!item) return [{ type: 'done', text: 'There is no website yet.' }];
  const site = editableSite(parseSite(item.document));
  const plan = { title: 'A home page for new visitors', steps: [{ title: 'Change the opening', size: 'medium', needs_approval: true }] };
  if (message) {
    const options = DIRECTIONS.map(({ theme, ...o }) => ({ ...o, website: { ...site, theme: { ...site.theme, ...theme } } }));
    return [{ type: 'waiting', wait: { id: 'design-1', kind: 'questions', questions: [{ question: 'Which direction do you like?', options }] } }];
  }
  if (answer?.answers) return [{ type: 'waiting', wait: { id: 'design-2', kind: 'plan', plan } }];
  if (answer?.outcome) return [{ type: 'done', text: answer.outcome === 'changes' ? `I understood this: ${answer.note}` : 'The new home page is saved as a draft.' }];
  const opening = site.pages[0].blocks.find((b) => b.kind === 'Hero') ?? site.pages[0].blocks[0];
  opening.heading = HEADING;
  const ops = [{ kind: 'item_update', collection: 'studio_sites', key: item.id, data: { document: site }, draft: true }];
  const { body } = await api.request('POST', '/change-sets', { body: { title: 'New opening of the home page', reason: 'Requested in the assistant', ops } });
  const { id, title, status, risk } = (body as { data: { change_set: ChangeSet } }).data.change_set;
  return [{ type: 'step', step: 1 }, { type: 'waiting', wait: { id: 'design-3', kind: 'change_set', change_set: { id, title, status, risk } } }];
}
/** The conversations about a design. All others only look at the website. */
const designs = new Set<string>();

/** The agent service: it shows a plan for every message, and does nothing once it is started. */
export const mockService: FetchLike = async (url, init) => {
  const sent = JSON.parse(String(init?.body)) as Sent;
  const thread = String(url).replace(/\/[^/]+$/, '');
  if (/new home page/i.test(sent.message ?? '')) designs.add(thread);
  const usage = { type: 'usage', input: 2400, cached: 0, output: 180 };
  const plan = { title: 'Look at your website', steps: [{ title: 'Read your pages', size: 'small' }, { title: 'Tell you what I found', size: 'small' }] };
  const events = designs.has(thread)
    ? await design(sent)
    : sent.answer?.start
    ? [{ type: 'step', step: 1 }, { type: 'tool', tool: 'search_items', arguments: {}, ok: true }, usage, { type: 'step', step: 2 },
      { type: 'done', text: 'Your pages are fine.' }]
    : [{ type: 'say', text: 'I would do it like this.' }, usage, { type: 'waiting', wait: { id: 'plan-1', kind: 'plan', plan } }];
  const encode = new TextEncoder();
  const body = new ReadableStream<Uint8Array>({
    async start(stream) {
      for (const event of events) {
        await wait(150);
        if (init?.signal?.aborted) return stream.error(init.signal.reason);
        stream.enqueue(encode.encode(`data: ${JSON.stringify(event)}\n\n`));
      }
      stream.close();
    }
  });
  return new Response(body, { headers: { 'Content-Type': 'text/event-stream' } });
};
