/**
 * The AI models a person may use in the chat (`GET /ai/models`), and what they cost.
 *
 * Amounts come as decimal strings for one million tokens. A missing price is unknown, never zero:
 * the screens say "Price not known" then.
 */
import { sessionFetch } from '../api/events';

export interface PriceStep {
  input: number;
  /** Null when the provider has no lower price for input it still remembers. */
  cached: number | null;
  output: number;
}

export interface ModelPrice extends PriceStep {
  currency: string;
  /** How many tokens the amounts are for. */
  per: number;
  /** The price of the whole request once its input is larger than `over`. */
  above: (PriceStep & { over: number }) | null;
}

export type Billing = 'per_token' | 'plan' | 'free';

export interface ModelOption {
  /** Sent back to the server as it came. Empty for the local model of a server without a model list. */
  id: string;
  name: string;
  /** The connection it is reached through. */
  via: string;
  status: 'ready' | 'limit_reached' | 'needs_attention';
  preferred: boolean;
  tools: boolean;
  billing: Billing;
  price: ModelPrice | null;
}

/** Tokens of one or more requests. `input` holds the whole input, the cached part included. */
export interface Tokens {
  input: number;
  cached: number;
  output: number;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);

/** A decimal string as a number, or null when it is not an amount. */
export function amount(v: unknown): number | null {
  if (typeof v !== 'string' && typeof v !== 'number') return null;
  const n = v === '' ? NaN : Number(v);
  return Number.isFinite(n) && n >= 0 ? n : null;
}

function priceStep(v: Record<string, unknown>): PriceStep | null {
  const input = amount(v.input);
  const output = amount(v.output);
  return input === null || output === null ? null : { input, output, cached: amount(v.cached_input) };
}

function parsePrice(v: unknown): ModelPrice | null {
  if (!isObj(v)) return null;
  const base = priceStep(v);
  const per = amount(v.per_tokens);
  if (!base || !per || typeof v.currency !== 'string') return null;
  if (!isObj(v.above)) return { ...base, currency: v.currency, per, above: null };
  const step = priceStep(v.above);
  const over = amount(v.above.input_tokens);
  // A second price that cannot be read makes every amount unsure.
  return step && over !== null ? { ...base, currency: v.currency, per, above: { ...step, over } } : null;
}

export function parseModels(body: unknown): ModelOption[] {
  const rows = isObj(body) && Array.isArray(body.data) ? body.data.filter(isObj) : [];
  return rows.flatMap((row): ModelOption[] => {
    if (typeof row.id !== 'string' || !row.id || typeof row.name !== 'string') return [];
    const connection = isObj(row.connection) ? row.connection : {};
    const billing: Billing = row.billing === 'plan' || row.billing === 'free' ? row.billing : 'per_token';
    return [
      {
        id: row.id,
        name: row.name,
        via: typeof connection.name === 'string' ? connection.name : '',
        status: connection.status === 'limit_reached' || connection.status === 'needs_attention' ? connection.status : 'ready',
        preferred: row.default === true,
        tools: row.tools !== false,
        billing,
        price: billing === 'per_token' ? parsePrice(row.price) : null
      }
    ];
  });
}

export const usable = (m: ModelOption): boolean => m.status === 'ready' && m.tools;

/** Why a model cannot be picked now, in words. */
export function blockedReason(m: ModelOption): string {
  if (m.status === 'limit_reached') return 'Its monthly limit is reached.';
  if (m.status === 'needs_attention') return 'Its connection needs attention.';
  return m.tools ? '' : 'It cannot use tools.';
}

/** The connected models. A server from before the model list still offers its one local model. */
export async function loadModels(signal: AbortSignal): Promise<ModelOption[]> {
  const res = await sessionFetch('/ai/models', { signal });
  if (res.ok) return parseModels(await res.json());
  if (res.status !== 404) return [];
  const old = await sessionFetch('/agent/model', { signal });
  if (!old.ok) return [];
  const body: unknown = await old.json();
  if (!isObj(body) || typeof body.model !== 'string') return [];
  return [
    { id: '', name: body.model, via: 'Local model', status: 'ready', preferred: true, tools: true, billing: 'free', price: null }
  ];
}

/** What one request costs. The price step depends on the size of that one request. */
export function requestCost(price: ModelPrice, t: Tokens): number {
  const p = price.above && t.input > price.above.over ? price.above : price;
  const cached = Math.min(t.cached, t.input);
  return ((t.input - cached) * p.input + cached * (p.cached ?? p.input) + t.output * p.output) / price.per;
}

export function money(value: number, currency = 'USD'): string {
  const format = (n: number) => new Intl.NumberFormat('en-US', { style: 'currency', currency }).format(n);
  return value > 0 && value < 0.01 ? `under ${format(0.01)}` : format(value);
}

/** An amount for this model in words. `cost` is null when nobody knows it. */
export function costText(model: Pick<ModelOption, 'billing' | 'price'>, cost: number | null): string {
  if (model.billing === 'plan') return 'In your plan';
  if (model.billing === 'free') return 'No charge';
  return cost === null ? 'Price not known' : money(cost, model.price?.currency);
}

export function rangeText(model: Pick<ModelOption, 'billing' | 'price'>, cost: [number, number] | null): string {
  if (model.billing !== 'per_token' || !cost) return costText(model, null);
  const [low, high] = cost.map((c) => costText(model, c));
  return low === high ? low : `${low} to ${high}`;
}

export const count = (n: number): string => Math.round(n).toLocaleString('en-US');
/** An estimated number of tokens, without false precision. */
export const roughly = (n: number): string => count(n < 1000 ? Math.ceil(n / 50) * 50 : Math.round(n / 1000) * 1000);
