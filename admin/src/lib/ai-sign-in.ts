/**
 * Signing in at an AI provider: this tab goes there and comes back to the AI models page with a code. What the
 * code has to be sent with stays in `localStorage` until then, for ten minutes at most. It is worth nothing without the code.
 */
import { api } from './api/index.ts';
import { CHOICES, type Choice, type Connection, type Provider } from './ai-models.ts';

const KEY = 'contentera.ai-sign-in';
const PAGE = '/developer/ai-models';
const LONGEST = 10 * 60_000;

interface Pending {
  provider: Provider;
  connection?: string;
  redirect: string;
  state: string;
  verifier: string;
  nonce: string;
  at: number;
}

type Place = Pick<Location, 'hostname' | 'port' | 'origin' | 'protocol'>;

const onThisComputer = (at: Place) => at.hostname === 'localhost' || at.hostname === '127.0.0.1';

/** Why a person cannot sign in from here; `null` when it works. */
export function noSignIn(provider: Provider, at: Place = location): string | null {
  if (provider === 'chatgpt' && !(onThisComputer(at) && at.protocol === 'http:')) return 'Works only while Contentera runs on your own computer. Use a key from OpenAI here.';
  if (provider === 'openrouter' && !onThisComputer(at) && at.protocol !== 'https:') return 'Signing in needs an address that starts with https.';
  return null;
}

/** OpenAI sends people back to `127.0.0.1` only, also when they opened Contentera as `localhost`. */
export const wayBack = (provider: Provider, at: Place = location) =>
  (provider === 'chatgpt' ? `http://127.0.0.1${at.port && `:${at.port}`}` : at.origin) + PAGE;

/** Go to the provider. `connection`: sign in again for it. */
export async function signIn(provider: Provider, connection?: string): Promise<void> {
  const redirect = wayBack(provider);
  const { body } = await api.request('POST', '/ai/sign-in', { body: { provider, redirect, connection } });
  const { url, ...keep } = (body as { data: { url: string; state: string; verifier: string; nonce: string } }).data;
  localStorage.setItem(KEY, JSON.stringify({ provider, connection, redirect, ...keep, at: Date.now() } satisfies Pending));
  location.assign(url);
}

function pending(): Pending | null {
  try {
    const p = JSON.parse(localStorage.getItem(KEY) ?? 'null') as Pending | null;
    return p && Date.now() - p.at < LONGEST ? p : null;
  } catch {
    return null;
  }
}

/** Whether this page was opened by a provider that sends the person back. */
export const cameBack = (url: URL) =>
  url.pathname === PAGE && ['code', 'error'].some((k) => url.searchParams.has(k));

/** The same page as `localhost`, when the sign-in started there and not here. */
export function startedAt(url: URL): string | null {
  if (!cameBack(url) || url.hostname !== '127.0.0.1' || pending()) return null;
  const other = new URL(url);
  other.hostname = 'localhost';
  return other.href;
}

export interface Returned {
  choice: Choice;
  /** It was for this connection. */
  connection?: string;
  /** Hand in the code. */
  finish: () => Promise<Connection>;
}

/** What the provider sent, once. A text says why there is nothing to finish. */
export function returned(url: URL): Returned | string {
  const p = pending();
  localStorage.removeItem(KEY);
  const choice = CHOICES.find((c) => c.id === p?.provider);
  if (!p || !choice) return 'This sign-in is too old or was started in another browser. Start again.';
  const q = url.searchParams;
  const code = q.get('code');
  // OpenRouter leaves the state out when the person says no.
  if (q.has('error') || !code) return `You did not finish the sign-in with ${choice.name}. Nothing was connected.`;
  if (q.get('state') !== p.state) return 'This answer belongs to another sign-in. Start again.';
  const { provider, connection, redirect, verifier, nonce } = p;
  const body = {
    provider, connection, redirect, verifier, nonce, code, client_id: q.get('client_id') ?? undefined,
    // The amount the next step proposes, in case the person stops there.
    ...(provider === 'openrouter' && !connection && { monthly_limit: '50' })
  };
  return {
    choice, connection,
    finish: async () => ((await api.request('POST', '/ai/sign-in/finish', { body })).body as { data: Connection }).data
  };
}
