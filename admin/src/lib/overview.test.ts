import { expect, it } from 'vitest';
import { activitySnapshot, metrics, probe, rate, summarize, week, type Service } from './overview';

it('parses node counters, ignoring comments and invalid samples', () => {
  const stats = metrics('# HELP\ncontentera_mcp_requests_total{node="a"} 3e2\ncontentera_bad NaN\ncontentera_idle -1');
  expect([...stats]).toEqual([['mcp_requests_total', 300]]);
});

it('keeps credentials off monitoring calls and distinguishes draining and missing metrics', async () => {
  const node = await probe('https://monitor/', async (url, init) => {
    expect(init?.credentials).toBe('omit');
    expect(init?.headers).toBeUndefined();
    if (url.endsWith('/ready')) return Response.json({ status: 'draining', node_id: 'worker' }, { status: 503 });
    if (url.endsWith('/health')) return Response.json({ status: 'ok' });
    throw new Error('offline');
  }, new AbortController().signal);
  expect(node).toMatchObject({ id: 'worker', status: 'Draining', issues: ['Metrics unavailable'] });
});

it('sums nodes per minute without treating gaps, resets or replacements as traffic', () => {
  const node = (id: string, requests?: number): Service => ({ id, requests, status: 'Healthy', role: 'mcp', issues: [] });
  const start = { time: 0, nodes: [node('a', 5), node('b', 7)] };
  const end = { time: 10000, nodes: [node('a', 7), node('b', 8)] };
  expect(rate(start, end)).toBe(18);
  for (const other of [node('b'), node('b', 1), node('c', 8)]) {
    expect(rate(start, { ...end, nodes: [end.nodes[0], other] })).toBeNull();
  }
  expect(rate(start, { ...end, time: 45000 })).toBeNull();
});

it('uses nearest-rank latency and counts successful proposals without retaining arguments', () => {
  const rows = Array.from({ length: 20 }, (_, i) => ({
    summary: { capability: i ? 'items.list' : 'edit', outcome: i === 0 ? 'change_set' : i === 1 ? 'denied' : 'ok',
      duration_ms: i+1, arguments: 'private' }
  }));
  expect(summarize(rows)).toEqual({ total: 20, p95: 19, errors: 1, top: [['items.list',19],['edit',1]] });
  expect(summarize([]).p95).toBeUndefined();
});

it('counts proposals across UTC year boundaries even when the call log is unavailable', async () => {
  const now = new Date('2027-01-02T00:30:00+07:00');
  const days = week(now);
  expect(days[0].since).toBe('2026-12-26T00:00:00.000Z');
  expect(days[6].until).toBe('2027-01-02T00:00:00.000Z');
  const result = await activitySnapshot(async query => {
    if (query.action === 'capability.invoke') throw new Error('unavailable');
    expect(query).toMatchObject({ actor_kind: 'agent', action: 'change_set.propose', limit: '0', meta: 'total_count' });
    return { meta: { total_count: Number(query.since === days[6].since) } };
  }, now);
  expect(result.calls).toBeNull();
  expect(result.runs?.map(d => d.count)).toEqual([0,0,0,0,0,0,1]);
});
