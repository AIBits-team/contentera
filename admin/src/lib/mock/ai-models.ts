/** Sample AI connections for the mock backend: made up, but the same shape and rules as `/ai`. */
import type { AiState, Change, Connection, Model, ModelChange, NewConnection, Provider, Tried, Way } from '../ai-models.ts';

type Fail = (status: number, code: string, message: string) => never;

const model = (id: string, name: string, tokens: number | null, input?: string, output?: string): Model => ({
  model: id, name, tools: true, context_tokens: tokens,
  price: input && output ? { input, cached_input: null, output, source: 'litellm' } : null
});

const MODELS: Record<Provider, Model[]> = {
  anthropic: [
    model('claude-opus-5-6', 'Claude Opus 5.6', 1_000_000, '4.00', '20.00'),
    model('claude-sonnet-5-6', 'Claude Sonnet 5.6', 1_000_000, '2.00', '10.00'),
    model('claude-haiku-5-5', 'Claude Haiku 5.5', 1_000_000, '0.10', '0.50'),
    model('claude-fable-5-2', 'Claude Fable 5.2', 1_000_000, '8.00', '40.00')
  ],
  openai: [
    model('gpt-6.2-sol', 'GPT-6.2 Sol', 922_000, '2.00', '10.00'),
    model('gpt-6-luna', 'GPT-6 Luna', 922_000, '0.10', '0.50')
  ],
  chatgpt: [
    model('gpt-6.2-sol', 'GPT-6.2 Sol', 922_000),
    model('gpt-6-luna', 'GPT-6 Luna', 922_000)
  ],
  google: [model('gemini-3.8-flash', 'Gemini 3.8 Flash', 1_000_000, '0.75', '3.75')],
  openrouter: Array.from({ length: 60 }, (_, i) => model(`company-${i + 1}/chat`, `Company ${i + 1}: Chat`, 128_000, '1.00', '3.00')),
  ollama: [model('gpt-oss:20b', 'gpt-oss 20B', 128_000), model('qwen3.8:27b', 'Qwen 3.8 27B', 256_000)],
  custom: [model('mistral-large-4', 'mistral-large-4', null), model('mistral-small', 'mistral-small', null)]
};

const NAMES: Record<Provider, [string, string]> = {
  anthropic: ['Claude', 'https://api.anthropic.com/v1'],
  openai: ['OpenAI', 'https://api.openai.com/v1'],
  chatgpt: ['ChatGPT', 'https://api.openai.com/v1'],
  google: ['Google Gemini', 'https://generativelanguage.googleapis.com/v1beta/openai'],
  openrouter: ['OpenRouter', 'https://openrouter.ai/api/v1'],
  ollama: ['Ollama', 'http://127.0.0.1:11434/v1'],
  custom: ['ai.example.com', 'https://ai.example.com/v1']
};

export class MockAi {
  #next = 1;
  connections: Connection[] = [
    this.#made({ provider: 'anthropic', key: 'sample-4f2a', models: ['claude-opus-5-6', 'claude-sonnet-5-6', 'claude-haiku-5-5'], monthly_limit: '50' }, { spent: '12.4' }),
    this.#made({ provider: 'ollama', models: ['gpt-oss:20b'] }),
    this.#made({ provider: 'openai', key: 'sample-91bc', models: ['gpt-6.2-sol'], monthly_limit: '20' }, { spent: '3.1', status: 'needs_attention', trouble: 'key_refused' })
  ];

  constructor() {
    this.connections[0].models[0].default = true;
  }

  #made(c: NewConnection & { provider: Provider }, over: Partial<Connection> = {}): Connection {
    const now = new Date().toISOString();
    return {
      id: `ai-${this.#next++}`, provider: c.provider, name: c.name || NAMES[c.provider][0], address: c.address || NAMES[c.provider][1],
      status: 'ready', trouble: null, billing: c.provider === 'ollama' ? 'free' : 'per_token', key_hint: c.key?.slice(-4) ?? null,
      key_set_at: now, checked_at: now, access: 'everyone', roles: [], created_by: null, monthly_limit: c.monthly_limit ?? null,
      spent: '0', models: MODELS[c.provider].map((m) => ({ ...m, enabled: c.models.includes(m.model), default: false })), ...over
    };
  }

  view(): AiState {
    return { can_store_keys: true, secret_manager: false, connections: this.connections };
  }

  try(way: Way, fail: Fail): Tried & { provider: Provider } {
    const start: [string, Provider][] = [['sk-ant-', 'anthropic'], ['sk-or-', 'openrouter'], ['sk-proj-', 'openai'], ['AIza', 'google']];
    const provider = way.provider ?? start.find(([s]) => way.key?.startsWith(s))?.[1];
    if (!provider) return fail(400, 'ai_key_unknown', 'this key does not say who it is from; choose the provider');
    const [name, address] = NAMES[provider];
    if (way.key?.includes('wrong')) return fail(400, 'ai_key_refused', `${name} did not accept the key`);
    const models = MODELS[provider];
    return {
      provider, name: way.name || name, address: way.address || address, billing: provider === 'ollama' ? 'free' : 'per_token',
      models, chosen: models.slice(0, 3).map((m) => m.model)
    };
  }

  connect(body: NewConnection, fail: Fail): Connection {
    const made = this.#made({ ...body, provider: this.try(body, fail).provider });
    this.connections = [...this.connections, made];
    this.#first(made, body.default);
    return made;
  }

  #first(c: Connection, model?: string) {
    if (!model) return;
    for (const other of this.connections) for (const m of other.models) m.default = other === c && m.model === model;
  }

  handle(method: string, path: string, body: Record<string, unknown>, fail: Fail): unknown {
    if (path === '/ai/local') return this.connections.some((c) => c.provider === 'ollama') ? null : { address: NAMES.ollama[1], models: 2 };
    if (path === '/ai/sign-in') {
      // Straight back, as if the person said yes.
      const url = `${String(body.redirect)}?code=sample&state=sample&client_id=sample`;
      return { url, state: 'sample', verifier: 'sample', nonce: 'sample' };
    }
    if (path === '/ai/sign-in/finish') {
      const provider = body.provider as Provider;
      const models = MODELS[provider].slice(0, 2).map((m) => m.model);
      const plan = provider === 'chatgpt';
      const made = this.#made({ provider, models, ...(!plan && { key: 'sample-77aa', monthly_limit: '50' }) }, plan ? { billing: 'plan', access: 'owner' } : {});
      this.connections = [...this.connections, made];
      return made;
    }
    if (path === '/ai/connections') return method === 'GET' ? this.view() : this.connect(body as unknown as NewConnection, fail);
    if (path === '/ai/connections/try') return this.try(body, fail);
    const [, , , id, step] = path.split('/');
    const c = this.connections.find((x) => x.id === id);
    if (!c) return fail(404, 'not_found', 'no such connection');
    if (method === 'DELETE') {
      this.connections = this.connections.filter((x) => x !== c);
      return undefined;
    }
    if (step === 'check') return Object.assign(c, { checked_at: new Date().toISOString() });
    if (step === 'models') {
      const { models, default: first } = body as unknown as { models: ModelChange[]; default?: string };
      for (const change of models) {
        const m = c.models.find((x) => x.model === change.model);
        if (!m) return fail(400, 'invalid_value', `this connection has no model '${change.model}'`);
        if (change.enabled !== undefined) m.enabled = change.enabled;
        if (change.price) m.price = { ...change.price, source: 'manual' };
      }
      this.#first(c, first);
      return c;
    }
    const { key, ...change } = body as Change;
    if (key) {
      this.try({ provider: c.provider, key }, fail);
      Object.assign(c, { key_hint: key.slice(-4), key_set_at: new Date().toISOString(), trouble: null, status: 'ready' });
    }
    return Object.assign(c, change);
  }
}
