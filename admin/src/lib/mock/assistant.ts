/**
 * Mock mode only: sample answers of `GET /ai/models` and a model that answers from the script of the demo
 * agent, with the pauses and the token counts of a real one. The prices are examples.
 */
import type { ModelAdapter } from '../agent/runner';
import { requestCost, type ModelOption } from '../agent/models';
import { nextTurn } from '../agent/scripted';
import { textTokens } from '../agent/estimate';
import type { FetchLike } from '../api/client';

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

/** The agent service: it shows a plan for every message, and does nothing once it is started. */
export const mockService: FetchLike = async (_url, init) => {
  const sent = JSON.parse(String(init?.body)) as { message?: string; answer?: { start: boolean } };
  const usage = { type: 'usage', input: 2400, cached: 0, output: 180 };
  const plan = { title: 'Look at your website', steps: [{ title: 'Read your pages', size: 'small' }, { title: 'Tell you what I found', size: 'small' }] };
  const events = sent.answer?.start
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
