import { describe, expect, it } from 'vitest';
import {
  activityText, ceiling, change, clock, explain, headline, lasting, paths, phases, ruleText, show, timeOf, verdict,
  type Activity, type Health, type LogLine
} from './monitoring.ts';

const line = (fields: Record<string, unknown>, message = 'request failed'): LogLine => ({
  id: 1, at: '2026-12-22T05:00:00Z', node_id: 'api-1', service: 'api', level: 'error', target: 'http', message, trace_id: null, fields
});
const health = (over: Partial<Health>): Health => ({
  enabled: true, generated_at: '2026-12-22T05:00:00Z', interval_secs: 60, retention_days: 7, step_secs: 60, status: 'ok', issues: [],
  metrics: [], services: [], dependencies: { valkey: 'off', nats: 'off', flex: 'off', secrets: 'off' },
  database: { connections: null, max_connections: 100, size_bytes: null }, backups: null, alerts: [], agents: { tools: [], agents: [] }, ...over
});

describe('numbers', () => {
  it('shows a value with its unit and never invents one', () => {
    expect(show(null, 'ms')).toBe('–');
    expect(show(0, 'percent')).toBe('0%');
    expect(show(84.44, 'ms')).toBe('84.4 ms');
    expect(show(1840, 'ms')).toBe('1.84 s');
    expect(show(5 * 1024 ** 3, 'bytes')).toBe('5 GB');
  });

  it('compares with the period before', () => {
    const m = (now: number | null, before: number | null, unit: 'ms' | 'percent' | 'count' = 'count') => change({ now, before, unit }, '24h');
    expect(m(112, 100)).toBe('12% more than the day before');
    expect(m(50, 100, 'ms')).toBe('50% faster than the day before');
    expect(m(2, 1, 'percent')).toBe('1% the day before');
    expect(m(5, 0)).toBe('0 the day before');
    expect(m(5, null)).toBe('Nothing to compare from the day before');
    expect(m(null, 5)).toBe('Nothing measured yet');
  });

  it('rounds an axis up', () => {
    expect([0, 3, 84, 820, 1000].map(ceiling)).toEqual([1, 4, 100, 1000, 1000]);
  });
});

describe('charts', () => {
  it('leaves a gap where nothing was measured and marks a lone value', () => {
    const { line: d, dots } = paths([1, 2, null, 2, null], 2);
    expect(d).toBe('M0.00 50.00L25.00 0.00');
    expect(dots).toEqual([{ x: 75, y: 0 }]);
  });

  it('puts the last value at the time of the answer', () => {
    const view = { generated_at: '2026-12-22T05:00:00Z', step_secs: 60 };
    expect(timeOf(view, 2, 3).toISOString()).toBe('2026-12-22T05:00:00.000Z');
    expect(timeOf(view, 0, 3).toISOString()).toBe('2026-12-22T04:58:00.000Z');
    expect(clock(timeOf(view, 2, 3), '7d')).toMatch(/^[A-Z][a-z]{2}/);
  });
});

describe('words', () => {
  it('sums up the state', () => {
    expect(verdict(health({})).title).toBe('Everything is running');
    expect(verdict(health({ enabled: false })).title).toBe('Monitoring is off');
    expect(verdict(health({ status: 'collecting' })).title).toBe('Collecting the first numbers');
    const down = verdict(health({ status: 'down', issues: [{ severity: 'down', code: 'dependency_down', subject: 'nats' }] }));
    expect(down).toEqual({ title: 'NATS is not answering', text: 'NATS cannot be reached.' });
  });

  it('names the rule of an open alert', () => {
    const alert = { id: 1, alert_id: 'a', metric: 'latency_p95', op: 'above' as const, threshold: 300, window_minutes: 5, opened_at: '2026-12-22T04:28:00Z', resolved_at: null, value: 412 };
    const v = verdict(health({ status: 'warn', alerts: [alert], issues: [{ severity: 'warn', code: 'alert', subject: 'latency_p95' }] }));
    expect(v).toEqual({ title: 'Response time needs a look', text: 'Response time above 300 ms for 32 min.' });
    expect(ruleText(alert)).toBe('Response time above 300 ms');
    expect(lasting('2026-12-20T05:00:00Z', Date.parse('2026-12-22T05:00:00Z'))).toBe('2 days');
  });

  it('puts a logged request in plain words', () => {
    const l = line({ method: 'GET', route: '/items/{collection}', status: 503, duration_ms: 5003, phases: { work: 10, sign_in: 30 } });
    expect(headline(l)).toBe('GET /items/{collection} answered 503 in 5 s');
    expect(explain(l)).toMatch(/depends on was not available/);
    expect(phases(l).map((p) => [p.ms, p.start, p.share])).toEqual([[30, 0, 75], [10, 75, 25]]);
    expect(headline(line({}, 'started'))).toBe('started');
    expect(explain(line({}, 'started'))).toBe('');
  });

  it('says who did what', () => {
    const a: Activity = { id: 1, at: '', actor: { kind: 'user', id: '1' }, action: 'item.update', collection: 'articles', item: '1', change_set_id: null, summary: {} };
    expect(activityText(a)).toBe('Edited an item in articles');
    expect(activityText({ ...a, action: 'capability.invoke', collection: null, summary: { capability: 'items.list' } })).toBe('Used a tool: items.list');
    expect(activityText({ ...a, action: 'new.thing', collection: '$alerts' })).toBe('new.thing');
  });
});
