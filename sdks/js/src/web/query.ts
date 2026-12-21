import type { RequestOptions } from '../types.js';

export type Query<T> = (options: Required<Pick<RequestOptions, 'signal'>>) => Promise<T>;
export type QueryState<T> =
  | { loading: true; data?: undefined; error?: undefined }
  | { loading: false; data: T; error?: undefined }
  | { loading: false; data?: undefined; error: Error };

/** One active request per mounted consumer. Superseded loads cannot publish stale results. */
export function start<T>(load: Query<T>, publish: (state: QueryState<T>) => void) {
  let current: AbortController | undefined;
  async function run() {
    current?.abort();
    const controller = new AbortController();
    current = controller;
    const { signal } = controller;
    publish({ loading: true });
    try {
      const data = await load({ signal });
      if (!signal.aborted) publish({ loading: false, data });
    } catch (cause) {
      if (!signal.aborted) publish({ loading: false, error: cause instanceof Error ? cause : new Error(String(cause)) });
    }
  }
  function refresh() {
    if (current) void run();
  }
  function stop() {
    current?.abort();
    current = undefined;
  }
  void run();
  return { refresh, stop };
}
