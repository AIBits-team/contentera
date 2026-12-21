import { createEffect, createSignal, onCleanup } from 'solid-js';
import { start, type Query, type QueryState } from './query.js';

export function createContentera<T>(load: Query<T>) {
  const [state, setState] = createSignal<QueryState<T>>({ loading: true });
  const [revision, setRevision] = createSignal(0);
  createEffect(() => {
    revision();
    const request = start(load, next => { setState(next); });
    onCleanup(request.stop);
  });
  return { state, refresh: () => { setRevision(n => n + 1); } };
}
