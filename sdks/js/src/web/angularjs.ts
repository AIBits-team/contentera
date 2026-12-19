import { start, type Query, type QueryState } from './query.js';

// Structural typing keeps the legacy runtime out of the client package.
interface Scope {
  $evalAsync(fn: () => void): void;
  $on(event: '$destroy', fn: () => void): () => void;
}

export function bindContentera<T>(scope: Scope, load: Query<T>) {
  const view: { state: QueryState<T>; refresh: () => void } = {
    state: { loading: true },
    refresh: () => { request.refresh(); }
  };
  const request = start(load, next => {
    scope.$evalAsync(() => { view.state = next; });
  });
  scope.$on('$destroy', request.stop);
  return view;
}
