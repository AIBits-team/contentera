import { api, baseUrl, isMock } from './index';

// EventSource cannot send the session's Authorization header. Never put tokens in URLs.
export async function sessionFetch(path: string, init: RequestInit): Promise<Response> {
  const request = () => {
    const headers = new Headers(init.headers);
    if (!api.tokens.access) throw new Error('Sign in to continue.');
    headers.set('Authorization', 'Bearer ' + api.tokens.access);
    return fetch(baseUrl.replace(/\/+$/, '') + path, { ...init, headers, redirect: 'error' });
  };
  const response = await request();
  if (response.status === 401 && !init.signal?.aborted && await api.refreshSession()) return request();
  return response;
}

/** Decode complete SSE frames only, including split UTF-8 characters and CRLF boundaries. */
export async function* eventData(response: Response) {
  if (!response.ok || !response.body || !response.headers.get('content-type')?.startsWith('text/event-stream')) {
    throw new Error('Event stream unavailable.');
  }
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
  let buffer = '';
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) return;
      buffer += value;
      for (;;) {
        const boundary = /\r?\n\r?\n/.exec(buffer);
        if (!boundary) break;
        const lines = buffer.slice(0, boundary.index).split(/\r?\n/);
        buffer = buffer.slice(boundary.index + boundary[0].length);
        const data = lines.filter(line => line.startsWith('data:')).map(line => line.replace(/^data: ?/, ''));
        if (data.length) yield data.join('\n');
      }
    }
  } finally {
    await reader.cancel().catch(() => {});
  }
}

export function followReviews(refresh: () => Promise<void>) {
  if (isMock) return () => {};
  const controller = new AbortController();
  const { signal } = controller;
  let timer: ReturnType<typeof setTimeout>;
  let delay = 1000;
  async function connect() {
    try {
      const response = await sessionFetch('/change-sets/events', { signal, headers: { Accept: 'text/event-stream' } });
      if (response.status === 401 || response.status === 403) return;
      for await (const event of eventData(response)) {
        if (signal.aborted) return;
        // Re-read on ready as well, covering commits during connection loss.
        if (event === 'ready' || event === 'changed') await refresh();
        delay = 1000;
      }
    } catch {
      // A dropped connection retries with bounded backoff. Normal reads surface API errors.
    }
    if (!signal.aborted) {
      timer = setTimeout(connect, delay);
      delay = Math.min(30000, delay * 2);
    }
  }
  void connect();
  return () => {
    controller.abort();
    clearTimeout(timer);
  };
}
