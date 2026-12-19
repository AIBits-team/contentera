import { describe, expect, it, vi } from 'vitest';
import { effectScope, nextTick, ref } from 'vue';
import { contenteraStore } from '../src/web/svelte.js';
import { useContentera } from '../src/web/vue.js';
import { start, type QueryState } from '../src/web/query.js';
import { contenteraLoader } from '../src/web/astro.js';

import { bindContentera } from '../src/web/angularjs.js';
import { defineContenteraElements } from '../src/web/browser.js';

describe('web queries', () => {
  it('imports the browser module without a DOM during server rendering', () => {
    expect(defineContenteraElements).toBeTypeOf('function');
  });

  it('updates AngularJS through the digest and stops on scope destruction', async () => {
    const signals: AbortSignal[] = [];
    let destroy: (() => void) | undefined;
    const digest = vi.fn((fn: () => void) => fn());
    const view = bindContentera({
      $evalAsync: digest,
      $on: (_event, fn) => { destroy = fn; return vi.fn(); }
    }, ({ signal }) => {
      signals.push(signal);
      return Promise.resolve(42);
    });
    await Promise.resolve();
    expect(digest).toHaveBeenCalled();
    expect(view.state.data).toBe(42);
    destroy?.();
    expect(signals[0]?.aborted).toBe(true);
    view.refresh();
    expect(signals).toHaveLength(1);
  });

  it('ignores stale results even from transports which ignore cancellation', async () => {
    const requests: { signal: AbortSignal; resolve: (value: string) => void }[] = [];
    const states: QueryState<string>[] = [];
    const query = start<string>(({ signal }) => new Promise(resolve => requests.push({ signal, resolve })),
      state => states.push(state));
    query.refresh();
    expect(requests[0]?.signal.aborted).toBe(true);
    requests[1]?.resolve('current');
    requests[0]?.resolve('stale');
    await Promise.resolve();
    expect(states.at(-1)).toEqual({ loading: false, data: 'current' });
    query.stop();
    query.refresh();
    expect(requests).toHaveLength(2);
  });

  it('shares Svelte subscriptions, supports retries and aborts on last unsubscribe', async () => {
    const signals: AbortSignal[] = [];
    const store = contenteraStore(({ signal }) => {
      signals.push(signal);
      return signals.length === 1 ? Promise.reject(new Error('offline')) : Promise.resolve(42);
    });
    const states: QueryState<number>[] = [];
    const first = store.subscribe(value => states.push(value));
    const second = store.subscribe(vi.fn());
    await Promise.resolve();
    expect(states.at(-1)?.error?.message).toBe('offline');
    expect(signals).toHaveLength(1);
    store.refresh();
    await Promise.resolve();
    expect(states.at(-1)?.data).toBe(42);
    first();
    expect(signals[1]?.aborted).toBe(false);
    second();
    expect(signals[1]?.aborted).toBe(true);
  });

  it('refetches Vue dependencies and disposes pending work with the scope', async () => {
    const scope = effectScope();
    const page = ref(1);
    const signals: AbortSignal[] = [];
    const query = scope.run(() => useContentera(({ signal }) => {
      signals.push(signal);
      return Promise.resolve(page.value);
    }));
    await Promise.resolve();
    expect(query?.state.value.data).toBe(1);
    page.value++;
    await nextTick();
    expect(query?.state.value.data).toBe(2);
    expect(signals[0]?.aborted).toBe(true);
    scope.stop();
    expect(signals[1]?.aborted).toBe(true);
  });

  it('never clears Astro data when a new batch contains duplicate ids', async () => {
    const loader = contenteraLoader(() => Promise.resolve([{ id: 'a' }, { id: 'a' }]));
    const clear = vi.fn();
    const context = { store: { clear }, parseData: () => Promise.resolve({}) };
    await expect(loader.load(context as unknown as Parameters<typeof loader.load>[0])).rejects.toThrow('unique');
    expect(clear).not.toHaveBeenCalled();
  });
});
