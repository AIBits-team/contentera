import { describe, expect, it, vi } from 'vitest';
import { sessionFetch } from '../api/events';
import { MOCK_MODELS } from '../mock/assistant';
import { estimatePlan, limitFor, over, raise, textTokens } from './estimate';
import { costText, loadModels, parseModels, rangeText, requestCost, roughly, type ModelPrice } from './models';
import type { PlanStep } from './dialogue';

vi.mock('../api/events', () => ({ sessionFetch: vi.fn(), eventData: vi.fn() }));

const models = parseModels(MOCK_MODELS);
const [opus, haiku, , chatgpt, local] = models;
const steps = (n: number): PlanStep[] => Array.from({ length: n }, () => ({ title: 'x', detail: '', size: 'small', approval: false }));

describe('the model list', () => {
  it('reads prices, ways to pay and the default', () => {
    expect(models.map((m) => m.billing)).toEqual(['per_token', 'per_token', 'per_token', 'plan', 'free']);
    expect(opus).toMatchObject({ preferred: true, via: 'Claude', price: { input: 4, cached: 0.2, output: 20, per: 1e6, above: null } });
    expect(haiku.price?.above).toEqual({ over: 100000, input: 0.5, cached: null, output: 2.5 });
  });

  it('keeps an unknown or unreadable price unknown, never zero', () => {
    const row = MOCK_MODELS.data[0];
    const read = (price: unknown) => parseModels({ data: [{ ...row, price }] })[0].price;
    expect(read(null)).toBeNull();
    expect(read({ ...row.price, input: '' })).toBeNull();
    expect(read({ ...row.price, above: { input_tokens: 5, input: 'x', output: '1' } })).toBeNull();
    expect(costText({ billing: 'per_token', price: null }, null)).toBe('Price not known');
    expect(parseModels({ data: 'nothing' })).toEqual([]);
  });
});

describe('finding the models', () => {
  const answer = (path: string, routes: Record<string, unknown>) =>
    path in routes ? Response.json(routes[path]) : new Response('', { status: 404 });
  const load = (routes: Record<string, unknown>) => {
    vi.mocked(sessionFetch).mockImplementation(async (path) => answer(path, routes));
    return loadModels(new AbortController().signal);
  };

  it('offers the one local model of a server without a list', async () => {
    expect(await load({ '/agent/model': { model: 'llama' } })).toMatchObject([{ id: '', name: 'llama', billing: 'free', preferred: true }]);
    expect(await load({})).toEqual([]);
  });

  it('does not fall back when the list is there and empty', async () => {
    expect(await load({ '/ai/models': { data: [] }, '/agent/model': { model: 'llama' } })).toEqual([]);
  });
});

describe('what a request costs', () => {
  it('counts cached input at its own price', () => {
    // 1,120 at $4, 4,000 cached at $0.20 and 640 written at $20 for a million
    expect(requestCost(opus.price!, { input: 5120, cached: 4000, output: 640 })).toBeCloseTo(0.01808, 6);
  });

  it('uses the higher price for the whole request once its input is large', () => {
    const price = haiku.price as ModelPrice;
    expect(requestCost(price, { input: 100000, cached: 0, output: 0 })).toBeCloseTo(0.01);
    expect(requestCost(price, { input: 100001, cached: 0, output: 0 })).toBeCloseTo(0.05);
  });

  it('says it in words', () => {
    expect(costText(opus, 0.004)).toBe('under $0.01');
    expect(rangeText(opus, [0.05, 0.3])).toBe('$0.05 to $0.30');
    expect(rangeText(opus, [0.001, 0.002])).toBe('under $0.01');
    expect(rangeText(chatgpt, null)).toBe('In your plan');
    expect(rangeText(local, null)).toBe('No charge');
    expect(roughly(12345)).toBe('12,000');
  });
});

describe('the estimate of a plan', () => {
  const spent = { tokens: 3000, cost: 0.02 };

  it('is a range that holds what was used so far and grows with the steps', () => {
    const short = estimatePlan(steps(1), 3000, spent, opus);
    const long = estimatePlan(steps(4), 3000, spent, opus);
    expect(short.tokens[0]).toBeGreaterThan(spent.tokens);
    expect(short.cost![0]).toBeGreaterThan(spent.cost);
    expect(short.tokens[0]).toBeLessThan(short.tokens[1]);
    expect(long.tokens[0]).toBeGreaterThan(short.tokens[0]);
    expect(long.cost![1]).toBeGreaterThan(short.cost![1]);
  });

  it('counts nothing for a step that only waits for the person', () => {
    const waiting = [...steps(2), { ...steps(1)[0], approval: true }];
    expect(estimatePlan(waiting, 3000, spent, opus)).toEqual(estimatePlan(steps(2), 3000, spent, opus));
  });

  it('gives no amount without a price or when a part of the use has none', () => {
    expect(estimatePlan(steps(2), 3000, spent, local).cost).toBeNull();
    expect(estimatePlan(steps(2), 3000, { tokens: 1, cost: null }, opus).cost).toBeNull();
  });

  it('limits money where there is a price and tokens elsewhere', () => {
    const paid = limitFor(estimatePlan(steps(3), 3000, spent, opus));
    expect(paid.kind).toBe('money');
    expect(over(paid, { tokens: 9e9, cost: paid.value - 0.001 })).toBe(false);
    expect(over(paid, { tokens: 0, cost: paid.value })).toBe(true);
    expect(raise(paid, { tokens: 0, cost: paid.value * 2 }).value).toBeGreaterThan(paid.value * 2);
    expect(limitFor(estimatePlan(steps(3), 3000, spent, local)).kind).toBe('tokens');
  });

  it('expects more tokens for text outside the Latin alphabet', () => {
    expect(textTokens('abcdabcd')).toBe(2);
    expect(textTokens('こんにちは')).toBeGreaterThan(textTokens('hello'));
  });
});
