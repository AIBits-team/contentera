/** Sample monitoring data for the mock backend: made up, but the same shape and rules as `/monitoring` (ADR-033). */
import type {
  Activity, AlertEvent, Health, Level, LogLine, LogPage, Metric, MetricsView, NewRule, RangeName, Rule, Unit
} from '../monitoring.ts';

const RANGES: Record<RangeName, { secs: number; buckets: number }> = {
  '1h': { secs: 3600, buckets: 30 },
  '24h': { secs: 86_400, buckets: 48 },
  '7d': { secs: 604_800, buckets: 42 }
};
const HTTP: Record<string, string> = { rest: 'REST', graphql: 'GraphQL', mcp: 'MCP', soap: 'SOAP', omni: 'Publishing' };

/** id, area, label, description, unit, middle, swing and the share each interface has of it. */
type Shape = [string, string, string, string, Unit, number, number, Record<string, number>?];
const TRAFFIC = { rest: 0.62, graphql: 0.22, mcp: 0.1, soap: 0.02, omni: 0.04 };
const SPEED = { rest: 0.8, graphql: 1.25, mcp: 1.6, soap: 1.4, omni: 0.7 };
const SHAPES: Shape[] = [
  ['requests', 'speed', 'Requests', 'Requests answered per minute', 'per_minute', 820, 0.35, TRAFFIC],
  ['latency_p95', 'speed', 'Response time', '95 of 100 requests were answered at least this fast', 'ms', 84, 0.25, SPEED],
  ['error_rate', 'speed', 'Error rate', 'Share of requests the server failed to answer (5xx)', 'percent', 0.21, 0.5, SPEED],
  ['refused', 'speed', 'Refused requests', 'Requests turned down per minute: not signed in, not allowed or not valid (4xx)', 'per_minute', 14, 0.4, TRAFFIC],
  ['tool_calls', 'agents', 'Tool calls', 'Calls of an MCP tool per minute', 'per_minute', 42, 0.45],
  ['tool_latency_p95', 'agents', 'Tool response time', '95 of 100 tool calls finished at least this fast', 'ms', 190, 0.3],
  ['tool_failures', 'agents', 'Tool calls that did not work', 'Share of tool calls that were refused or failed', 'percent', 2.4, 0.5],
  ['db_pool', 'data', 'Connection use', 'Database connections in use, as a share of what the nodes may open', 'percent', 31, 0.3],
  ['db_connections', 'data', 'Database connections', 'Connections open on the PostgreSQL server, from anything that uses it', 'count', 27, 0.15],
  ['db_size', 'data', 'Database size', 'Size of the main database on disk', 'bytes', 4.8 * 1024 ** 3, 0.01],
  ['jobs', 'data', 'Open jobs', 'Long jobs waiting for a worker or running', 'count', 3, 0.6],
  ['published', 'publishing', 'Published on schedule', 'Items the scheduler published', 'count', 6, 0.6],
  ['deliveries_sent', 'publishing', 'Posts sent', 'Posts a channel accepted', 'count', 18, 0.5],
  ['deliveries_failed', 'publishing', 'Posts that failed', 'Posts given up on after an error', 'count', 0, 0],
  ['deliveries_waiting', 'publishing', 'Posts waiting', 'Posts waiting to be sent to a channel', 'count', 4, 0.5]
];
const HEALTH = ['requests', 'latency_p95', 'error_rate', 'tool_calls'];

/** The same wave on every call, so that a screenshot does not change. */
function wave(middle: number, swing: number, count: number, shift: number, unit: Unit): number[] {
  return Array.from({ length: count }, (_, i) => {
    const t = i + shift;
    const v = middle * (1 + swing * (0.7 * Math.sin(t / 7) + 0.3 * Math.sin(t * 1.9)));
    return unit === 'count' || unit === 'bytes' ? Math.round(v) : Math.round(v * 100) / 100;
  });
}

function metric([id, area, label, description, unit, middle, swing, parts]: Shape, range: RangeName): Metric {
  const { buckets } = RANGES[range];
  const total = (area === 'publishing' && id !== 'deliveries_waiting');
  const sum = (p: number[]) => {
    const all = p.reduce((n, v) => n + v, 0);
    return total ? all : Math.round((all / p.length) * 100) / 100;
  };
  const points = wave(middle, swing, buckets, 0, unit);
  const previous = wave(middle * 0.92, swing, buckets, 3, unit);
  return {
    id, area, label, description, unit, now: sum(points), before: sum(previous), points, previous,
    lines: Object.entries(parts ?? {}).map(([key, share], i) => {
      const own = wave(middle * share, swing, buckets, i * 5, unit);
      return { key, label: HTTP[key], now: sum(own), points: own };
    })
  };
}

const RULES = (): Rule[] => [
  { id: 'a0000000-0000-4000-8000-000000000001', metric: 'error_rate', op: 'above', threshold: 5, window_minutes: 5, enabled: true, firing_since: null, last_value: 0.2, checked_at: new Date().toISOString() },
  { id: 'a0000000-0000-4000-8000-000000000002', metric: 'latency_p95', op: 'above', threshold: 1000, window_minutes: 15, enabled: true, firing_since: null, last_value: 84, checked_at: new Date().toISOString() }
];

/** level, service, target, message, fields; repeated back in time. */
const LINES: [Level, string, string, string, Record<string, unknown>][] = [
  ['warn', 'api', 'contentera_server::http', 'slow request', { method: 'GET', route: '/items/{collection}', status: 200, duration_ms: 1840, phases: { schema: 3, sign_in: 21, work: 1816 } }],
  ['info', 'api', 'contentera_server::http', 'request refused', { method: 'POST', route: '/items/{collection}', status: 422, duration_ms: 12, phases: { schema: 1, sign_in: 4, work: 7 } }],
  ['info', 'scheduler', 'contentera_server::scheduler', 'published scheduled items', { published: 2 }],
  ['error', 'api', 'contentera_server::http', 'request failed', { method: 'GET', route: '/items/{collection}/{id}', status: 503, duration_ms: 5003, error: 'pool timed out while waiting for an open connection', phases: { schema: 4, sign_in: 4990, work: 9 } }],
  ['info', 'api', 'contentera_server::http', 'request refused', { method: 'GET', route: '/users/me', status: 401, duration_ms: 3, phases: { schema: 1, sign_in: 2, work: 0 } }],
  ['warn', 'worker', 'contentera_omni::delivery', 'delivery will be tried again', { attempt: 2, channel: 'telegram' }],
  ['info', 'worker', 'contentera_server::monitor', 'cleaned old monitoring data', { rows: 1200 }]
];
const COUNT = 260;
const STEP_SECS = 317;

function lines(now: number): LogLine[] {
  return Array.from({ length: COUNT }, (_, i) => {
    const [level, service, target, message, fields] = LINES[(i * 5) % LINES.length];
    return {
      id: COUNT - i, at: new Date(now - (i + 1) * STEP_SECS * 1000).toISOString(), node_id: `${service}-1`, service, level, target,
      message, fields, trace_id: fields.status ? (0x4bf92f35 + i).toString(16).padStart(32, '0') : null
    };
  });
}

type Call = { at: string; summary: { capability: string; outcome: string; duration_ms: number } };
type Fail = (status: number, code: string, message: string) => never;

export class MockMonitoring {
  rules = RULES();
  /** Fixed when the mock starts, so that a line keeps its id and time. */
  private readonly lines = lines(Date.now());

  health(range: RangeName, calls: Call[]): Health {
    const now = new Date().toISOString();
    const node = (id: string) => ({ node_id: id, seen_at: now, alive: true });
    const by = new Map<string, number>();
    for (const c of calls) by.set(c.summary.capability, (by.get(c.summary.capability) ?? 0) + 1);
    return {
      enabled: true, generated_at: now, interval_secs: 60, retention_days: 7, status: 'ok', issues: [],
      step_secs: RANGES[range].secs / RANGES[range].buckets,
      metrics: SHAPES.filter((s) => HEALTH.includes(s[0])).map((s) => metric(s, range)),
      services: [
        { role: 'api', state: 'ok', nodes: [node('api-1'), node('api-2')], requests: 742, latency_p95: 81, error_rate: 0.2 },
        { role: 'mcp', state: 'ok', nodes: [node('mcp-1'), node('mcp-2')], requests: 78, latency_p95: 134, error_rate: 0 },
        { role: 'worker', state: 'ok', nodes: [node('worker-1')], requests: null, latency_p95: null, error_rate: null },
        { role: 'scheduler', state: 'ok', nodes: [node('scheduler-1')], requests: null, latency_p95: null, error_rate: null }
      ],
      dependencies: { valkey: 'up', nats: 'up', flex: 'up', secrets: 'off' },
      database: { connections: 27, max_connections: 100, size_bytes: 4.8 * 1024 ** 3 },
      backups: { last: new Date(Date.now() - 6 * 3_600_000).toISOString() },
      alerts: this.events(),
      agents: {
        tools: [...by].slice(0, 5).map(([name, n]) => ({ name, calls: n, unsuccessful: 0, p95_ms: 40 })),
        agents: []
      }
    };
  }

  metrics(range: RangeName, area: string | null): MetricsView {
    return {
      enabled: true, generated_at: new Date().toISOString(), step_secs: RANGES[range].secs / RANGES[range].buckets,
      metrics: SHAPES.filter((s) => !area || s[1] === area).map((s) => metric(s, range))
    };
  }

  logs(query: URLSearchParams): LogPage {
    const q = query.get('q')?.toLowerCase();
    const levels = query.get('level')?.split(',');
    const since = Date.parse(query.get('since') ?? '') || Date.now() - 86_400_000;
    const until = Date.parse(query.get('until') ?? '') || Date.now();
    const found = this.lines.filter((l) =>
      (!levels || levels.includes(l.level)) &&
      (!query.get('service') || l.service === query.get('service')) &&
      (!query.get('trace') || l.trace_id === query.get('trace')) &&
      (!q || (l.message + JSON.stringify(l.fields)).toLowerCase().includes(q)) &&
      Date.parse(l.at) >= since && Date.parse(l.at) < until);
    const before = Number(query.get('before') ?? Infinity);
    const limit = Number(query.get('limit') ?? 100);
    const rest = found.filter((l) => l.id < before);
    const step = Math.max(1, (until - since) / 48);
    const bars = Array.from({ length: 48 }, () => ({ error: 0, warn: 0, info: 0 }));
    for (const l of found) bars[Math.min(47, Math.floor((Date.parse(l.at) - since) / step))][l.level] += 1;
    return {
      data: rest.slice(0, limit),
      meta: {
        more: rest.length > limit, stored: true,
        ...(query.get('before') ? {} : {
          volume: { since: new Date(since).toISOString(), until: new Date(until).toISOString(), step_secs: step / 1000, bars }
        })
      }
    };
  }

  events(): AlertEvent[] {
    const at = Date.now() - 26 * 3_600_000;
    return [{
      id: 1, alert_id: this.rules[0]?.id ?? '', metric: 'latency_p95', op: 'above', threshold: 1000, window_minutes: 15,
      opened_at: new Date(at).toISOString(), resolved_at: new Date(at + 18 * 60_000).toISOString(), value: 1310
    }];
  }

  addRule(rule: NewRule, id: string, fail: Fail): Rule {
    if (!SHAPES.some((s) => s[0] === rule.metric)) fail(422, 'validation_error', 'unknown metric');
    if (!['above', 'below'].includes(rule.op)) fail(422, 'validation_error', 'op must be above or below');
    if (typeof rule.threshold !== 'number') fail(422, 'validation_error', 'threshold must be a number');
    const made: Rule = {
      id, metric: rule.metric, op: rule.op, threshold: rule.threshold, window_minutes: rule.window_minutes,
      enabled: true, firing_since: null, last_value: null, checked_at: null
    };
    this.rules.push(made);
    return made;
  }
}

/** What people and agents did, newest first, for "Who did what". */
export function activity(calls: Call[]): Activity[] {
  const at = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
  const row = (id: number, minutes: number, kind: string, who: string, action: string, collection: string | null, item: string | null): Activity =>
    ({ id, at: at(minutes), actor: { kind, id: who }, action, collection, item, change_set_id: null, summary: {} });
  return [
    ...calls.map((c, i) => ({ ...row(1000 - i, 0, 'agent', 'mock-agent', 'capability.invoke', null, null), at: c.at, summary: c.summary })),
    row(4, 4, 'user', 'admin', 'item.publish', 'articles', '1'),
    row(3, 9, 'user', 'admin', 'item.update', 'articles', '1'),
    row(2, 31, 'agent', 'mock-agent', 'change_set.propose', '$change_sets', null),
    row(1, 65, 'user', 'admin', 'schema.apply', null, null)
  ];
}
