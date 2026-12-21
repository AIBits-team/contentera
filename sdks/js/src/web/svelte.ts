import { readable } from 'svelte/store';
import { start, type Query, type QueryState } from './query.js';

/** Subscribers share a request. The final unsubscribe cancels it. */
export function contenteraStore<T>(load: Query<T>) {
  let refresh = () => { /* inactive */ };
  const { subscribe } = readable<QueryState<T>>({ loading: true }, set => {
    const request = start(load, set);
    refresh = request.refresh;
    return request.stop;
  });
  return { subscribe, refresh: () => { refresh(); } };
}
