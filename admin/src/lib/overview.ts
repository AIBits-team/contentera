import type { FetchLike } from './api/client';

export type Service = {
  id: string;
  role: string;
  status: 'Healthy' | 'Degraded' | 'Draining' | 'Unavailable';
  version?: number;
  requests?: number;
  inFlight?: number;
  connections?: number;
  idle?: number;
  issues: string[];
};

export function metrics(text: string) {
  const result = new Map<string, number>();
  for (const line of text.split(/\r?\n/)) {
    const m = /^contentera_(\w+)(?:\{.*\})?\s+(\S+)\s*$/.exec(line);
    if (m && Number.isFinite(Number(m[2])) && Number(m[2]) >= 0) result.set(m[1], Number(m[2]));
  }
  return result;
}

export async function probe(base: string, fetcher: FetchLike, signal: AbortSignal): Promise<Service> {
  const get = (path: string) => fetcher(base.replace(/\/+$/, '') + path,
    { signal, credentials: 'omit', cache: 'no-store', redirect: 'error' });
  const [healthy, ready, stats] = await Promise.all([
    get('/health').then(async (r) => r.ok && (await r.json()).status === 'ok').catch(() => false),
    get('/ready').then(async (r) => ({ ok: r.ok, info: await r.json() })).catch(() => null),
    get('/metrics').then(async (r) => metrics(r.ok ? await r.text() : '')).catch(() => new Map<string, number>())
  ]);
  const info = ready?.info;
  const issues: string[] = [];
  if (!healthy) issues.push('Health check failed');
  if (info?.flex === 'unavailable') issues.push('Flex unavailable');
  if (info?.valkey === 'unavailable') issues.push('Valkey unavailable');
  if (!stats.has('mcp_requests_total')) issues.push('Metrics unavailable');
  const draining = info?.status === 'draining' || stats.get('draining') === 1;
  const available = ready?.ok && info?.status === 'ready';
  if (!available && !draining) issues.push('Readiness check failed');
  return {
    id: typeof info?.node_id === 'string' ? info.node_id : base || 'API',
    role: typeof info?.role === 'string' ? info.role : 'API',
    status: draining ? 'Draining' : !available ? 'Unavailable' : issues.length ? 'Degraded' : 'Healthy',
    version: typeof info?.version === 'number' ? info.version : stats.get('schema_version'),
    requests: stats.get('mcp_requests_total'), inFlight: stats.get('mcp_requests_in_flight'),
    connections: stats.get('db_pool_connections'), idle: stats.get('db_pool_idle_connections'), issues
  };
}

export type Sample = { time: number; nodes: Service[] };

export function rate(previous: Sample, current: Sample): number | null {
  const elapsed = current.time - previous.time;
  if (elapsed <= 0 || elapsed > 30_000 || !current.nodes.length || previous.nodes.length !== current.nodes.length) return null;
  let count = 0;
  for (const [i, node] of current.nodes.entries()) {
    const last = previous.nodes[i];
    if (last.id !== node.id || node.requests == null || last.requests == null || node.requests < last.requests) return null;
    count += node.requests - last.requests;
  }
  return count * 60_000 / elapsed;
}

export type Call = { capability: string; duration_ms: number; outcome: string };
export function summarize(rows: { summary: Call }[]) {
  const calls = rows.map((r) => r.summary).filter((c) => c && typeof c.capability === 'string' &&
    c.capability && Number.isFinite(c.duration_ms) && c.duration_ms >= 0 && typeof c.outcome === 'string');
  const times = calls.map((c) => c.duration_ms).sort((a,b) => a-b);
  const counts = new Map<string, number>();
  for (const { capability } of calls) counts.set(capability, (counts.get(capability) ?? 0) + 1);
  return {
    total: calls.length,
    p95: times[Math.ceil(times.length * .95) - 1],
    errors: calls.filter((c) => !['ok','change_set'].includes(c.outcome)).length,
    top: [...counts.entries()].sort(([a,x],[b,y]) => y-x || a.localeCompare(b)).slice(0,5)
  };
}

export function week(now: Date) {
  const midnight = Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate());
  return Array.from({length:7}, (_,i) => {
    const day = midnight - (6-i)*86_400_000;
    return { since: new Date(day).toISOString(), until: new Date(day+86_400_000).toISOString() };
  });
}

// Keep screen copy together at the translation boundary until C7 lands.
export const t = (message: string) => message;

type Activity = (query: Record<string,string>) => Promise<unknown>;
export async function activitySnapshot(read: Activity, now: Date) {
  const days = week(now);
  const since = new Date(now.getTime() - 86_400_000).toISOString();
  const [calls, runs] = await Promise.allSettled([
    read({ action: 'capability.invoke', since, limit: '100' }).then(body => {
      const rows = (body as {data?: {summary: Call}[]})?.data;
      if (!Array.isArray(rows)) throw new Error('Missing activity');
      return summarize(rows);
    }),
    Promise.all(days.map(async day => {
      const body = await read({ ...day, action: 'change_set.propose', actor_kind: 'agent', limit: '0', meta: 'total_count' });
      const count = (body as {meta?: {total_count?: number}})?.meta?.total_count;
      if (count == null || !Number.isSafeInteger(count) || count < 0) throw new Error('Missing run count');
      return { date: day.since, count };
    }))
  ]);
  return {
    calls: calls.status === 'fulfilled' ? calls.value : null,
    runs: runs.status === 'fulfilled' ? runs.value : null
  };
}
