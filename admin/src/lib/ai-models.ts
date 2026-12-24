/** Data and wording of the AI models screen over `/ai`. Prices are US dollars for a million tokens. */
import { api } from './api/index.ts';

export type Provider = 'anthropic' | 'openai' | 'chatgpt' | 'google' | 'openrouter' | 'ollama' | 'custom';

export interface Price {
  input: string;
  cached_input?: string | null;
  output: string;
  /** `manual`: typed by a person, checks do not change it. */
  source: string;
}

export interface Model {
  model: string;
  name: string;
  tools: boolean | null;
  context_tokens: number | null;
  price: Price | null;
}

export interface OwnModel extends Model {
  enabled: boolean;
  default: boolean;
}

export type Access = 'everyone' | 'roles' | 'owner';

export interface Connection {
  id: string;
  provider: Provider;
  name: string;
  address: string;
  status: 'ready' | 'needs_attention' | 'limit_reached';
  trouble: 'key_refused' | 'unreachable' | 'not_found' | null;
  /** `plan`: the ChatGPT plan of the person who signed in. */
  billing: 'free' | 'per_token' | 'plan';
  key_hint: string | null;
  key_set_at: string;
  checked_at: string;
  access: Access;
  roles: string[];
  created_by: string | null;
  monthly_limit: string | null;
  spent: string;
  models: OwnModel[];
}

export interface AiState {
  /** Without a place for keys only an AI that needs none can be connected. */
  can_store_keys: boolean;
  secret_manager: boolean;
  connections: Connection[];
}

/** What a key or an address leads to. */
export interface Tried {
  provider: Provider;
  name: string;
  address: string;
  billing: Connection['billing'];
  models: Model[];
  /** The models Contentera would use. */
  chosen: string[];
}

/** How to reach an AI; without `provider` the server recognizes the key. */
export interface Way {
  provider?: Provider;
  key?: string;
  address?: string;
  name?: string;
}

export interface NewConnection extends Way {
  models: string[];
  default?: string;
  monthly_limit?: string;
}

export interface Change {
  name?: string;
  key?: string;
  access?: Access;
  roles?: string[];
  monthly_limit?: string | null;
}

export interface ModelChange {
  model: string;
  enabled?: boolean;
  price?: { input: string; cached_input?: string; output: string };
}

const at = (id: string) => `/ai/connections/${encodeURIComponent(id)}`;
const ask = async <T>(method: string, path: string, body?: unknown) =>
  ((await api.request(method, path, body === undefined ? {} : { body })).body as { data: T }).data;

export const getAi = () => ask<AiState>('GET', '/ai/connections');
/** An Ollama next to the server that nobody connected yet. */
export const findLocal = () => ask<{ address: string; models: number } | null>('GET', '/ai/local');
export const tryAi = (way: Way) => ask<Tried>('POST', '/ai/connections/try', way);
export const connectAi = (c: NewConnection) => ask<Connection>('POST', '/ai/connections', c);
export const changeAi = (id: string, change: Change) => ask<Connection>('PATCH', at(id), change);
export const checkAi = (id: string) => ask<Connection>('POST', `${at(id)}/check`);
export const disconnectAi = (id: string) => api.request('DELETE', at(id));
export const setModels = (id: string, models: ModelChange[], first?: string) =>
  ask<Connection>('PUT', `${at(id)}/models`, { models, default: first });

/* --------------------------------------------------------------- providers */

export interface Choice {
  id: Provider;
  name: string;
  text: string;
  /** Where a key is made. */
  site?: { name: string; url: string };
  /** A person can sign in there instead: what they should know first. */
  signIn?: { text: string; facts: string[]; note: string };
}

export const CHOICES: Choice[] = [
  {
    id: 'chatgpt', name: 'ChatGPT', text: 'Sign in and use your Plus or Pro plan. No key needed.',
    signIn: {
      text: 'Use the ChatGPT plan you already pay for.',
      facts: ['No key and no extra bill. Use counts against your plan.', 'You can see and limit the use in your ChatGPT settings.', 'Only you can use this connection. Other people connect their own.'],
      note: 'OpenAI allows this while Contentera runs on your own computer. On a server, use a key from OpenAI.'
    }
  },
  {
    id: 'openrouter', name: 'OpenRouter', text: 'Sign in once for Claude, OpenAI, Gemini and many others.',
    site: { name: 'OpenRouter', url: 'https://openrouter.ai/settings/keys' },
    signIn: {
      text: 'One account and one bill for models from many companies.',
      facts: ['Works on your computer and on a server.', 'Contentera gets its own key. You can cancel it at OpenRouter at any time.', 'Prices come from OpenRouter and stay up to date.'],
      note: 'Your messages pass through OpenRouter on their way to the model.'
    }
  },
  { id: 'anthropic', name: 'Claude', text: 'Paste a key from Claude Console.', site: { name: 'Claude Console', url: 'https://platform.claude.com/settings/keys' } },
  { id: 'openai', name: 'OpenAI', text: 'Paste a key from the OpenAI platform.', site: { name: 'OpenAI platform', url: 'https://platform.openai.com/api-keys' } },
  { id: 'google', name: 'Google Gemini', text: 'Paste a key from Google AI Studio.', site: { name: 'Google AI Studio', url: 'https://aistudio.google.com/apikey' } },
  { id: 'ollama', name: 'Ollama', text: 'Models that run on your own computer or server. No key and no charge.' },
  { id: 'custom', name: 'Another platform', text: 'Any service that works like OpenAI or Claude, also on your own server.' }
];

/** Whose key it is, by how it starts. The server decides; this only names it while a person types. */
export function whose(key: string): string | null {
  const k = key.trim();
  if (k.length < 12) return null;
  const known: [string, string][] = [
    ['sk-ant-', 'Claude'], ['sk-or-', 'OpenRouter'], ['sk-proj-', 'OpenAI'], ['sk-svcacct-', 'OpenAI'],
    ['AIza', 'Google Gemini'], ['gsk_', 'Groq'], ['xai-', 'xAI']
  ];
  return known.find(([start]) => k.startsWith(start))?.[1] ?? null;
}

/* ------------------------------------------------------------------- words */

/** `$4.00`, `$0.075`: at least two decimals, none lost. */
export function money(amount: string): string {
  const [whole, part = ''] = amount.split('.');
  return `$${whole}.${part.replace(/0+$/, '').padEnd(2, '0')}`;
}

/** Where a person sees and limits what apps use of their ChatGPT plan. */
export const PLAN_USAGE = 'https://chatgpt.com/settings/usage';

/** What was spent, in whole cents: never `$0.00` when something was. */
export function spent(amount: string): string {
  const n = Number(amount);
  return n > 0 && n < 0.01 ? 'Less than $0.01' : `$${n.toFixed(2)}`;
}

/** `1M`, `922K`. */
export function size(tokens: number | null): string {
  if (!tokens) return 'Not known';
  if (tokens < 1000) return String(tokens);
  if (tokens < 1_000_000) return `${Math.round(tokens / 1000)}K`;
  return `${Number((tokens / 1_000_000).toFixed(1))}M`;
}

export function price(m: Model, side: 'input' | 'output', billing: Connection['billing']): string {
  if (billing === 'free') return 'No charge';
  if (billing === 'plan') return 'In your plan';
  return m.price ? money(m.price[side]) : 'Not known';
}

/** Both prices in one line. */
export function prices(m: Model, billing: Connection['billing']): string {
  if (billing === 'free') return 'No charge';
  if (billing === 'plan') return 'In your plan';
  return m.price ? `${money(m.price.input)} / ${money(m.price.output)}` : 'Not known';
}

/** How much of the monthly limit is used, 0 to 1; `null` without a limit. */
export const used = (c: Pick<Connection, 'monthly_limit' | 'spent'>) =>
  c.monthly_limit ? Math.min(1, Number(c.spent) / Number(c.monthly_limit)) : null;

const RUNS_HERE = /^https?:\/\/(127\.|localhost|\[::1\]|host\.docker\.internal)/;

export function state(c: Connection): { tone: 'ok' | 'warn' | 'danger'; label: string; text: string; } {
  const who = c.access === 'everyone' ? 'Everyone who can use the Assistant.' : c.access === 'roles' ? 'Only some roles.' : 'Only the person who connected it.';
  if (c.trouble === 'key_refused' && c.billing === 'plan') {
    return { tone: 'warn', label: 'Sign in again', text: `The sign-in with ${c.name} has ended.` };
  }
  if (c.trouble === 'key_refused') {
    return { tone: 'warn', label: 'Needs a new key', text: `${c.name} no longer accepts the key${c.key_hint ? ` that ends in ${c.key_hint}` : ''}.` };
  }
  if (c.trouble) return { tone: 'warn', label: 'No answer', text: `Nothing answered at ${host(c.address)} the last time.` };
  if (c.status === 'limit_reached') {
    return { tone: 'danger', label: 'Limit reached', text: 'It answers again next month, or when you raise the limit.' };
  }
  const from = c.billing === 'plan' ? 'Uses a ChatGPT plan.' : c.key_hint ? `Key ends in ${c.key_hint}.` : RUNS_HERE.test(c.address) ? 'Runs on this server.' : `At ${host(c.address)}.`;
  const near = (used(c) ?? 0) >= 0.8;
  return { tone: near ? 'warn' : 'ok', label: near ? 'Near its limit' : 'Ready', text: `${from} ${who}` };
}

export function host(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

/** An amount the server takes: `12.50`, also when typed with a dollar sign or a comma. */
export const amount = (typed: string) => typed.trim().replace(/^\$\s*/, '').replace(',', '.');
