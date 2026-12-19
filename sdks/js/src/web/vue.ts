import { shallowRef, watchEffect, shallowReadonly } from 'vue';
import { start, type Query, type QueryState } from './query.js';

/** Reactive inputs read before the first await trigger a fresh request. */
export function useContentera<T>(load: Query<T>) {
  const state = shallowRef<QueryState<T>>({ loading: true });
  let refresh = () => { /* inactive */ };
  watchEffect(cleanup => {
    const request = start(load, next => { state.value = next; });
    refresh = request.refresh;
    cleanup(request.stop);
  });
  return { state: shallowReadonly(state), refresh: () => { refresh(); } };
}
