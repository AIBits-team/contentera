import { effect, signal } from '@angular/core';
import { start, type Query, type QueryState } from './query.js';

/** Call in an injection context. Angular owns cleanup and tracks signals read by load. */
export function injectContentera<T>(load: Query<T>) {
  const state = signal<QueryState<T>>({ loading: true });
  const revision = signal(0);
  effect(cleanup => {
    revision();
    const request = start(load, next => { state.set(next); });
    cleanup(request.stop);
  });
  return { state: state.asReadonly(), refresh: () => { revision.update(n => n + 1); } };
}
