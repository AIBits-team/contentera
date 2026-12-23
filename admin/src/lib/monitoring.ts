/** Data and wording of the Monitoring screens (Health, Logs, Metrics) over `/monitoring` (ADR-033). */
import { api } from './api/index.ts';
import { TROUBLE, type Trouble } from './backups.ts';

export type RangeName = '1h' | '24h' | '7d';
export const RANGES: { id: RangeName; label: string; before: string }[] = [
  { id: '1h', label: '1 hour', before: 'the hour before' },
  { id: '24h', label: '24 hours', before: 'the day before' },
  { id: '7d', label: '7 days', before: 'the week before' }
];

export type Unit = 'per_minute' | 'ms' | 'percent' | 'count' | 'bytes';
type Points = (number | null)[];

export interface Metric {
  id: string;
  area: string;
  label: string;
  description: string;
  unit: Unit;
  now: number | null;
  before: number | null;
  points: Points;
  previous: Points;
  lines: { key: string; label: string; now: number | null; points: Points }[];
}

export interface ServiceNode {
  node_id: string;
  seen_at: string;
  alive: boolean;
}

export interface Service {
  role: string;
  state: 'ok' | 'warn' | 'down';
  nodes: ServiceNode[];
  requests: number | null;
  latency_p95: number | null;
  error_rate: number | null;
}

export interface Rule {
  id: string;
  metric: string;
  op: 'above' | 'below';
  threshold: number;
  window_minutes: number;
  enabled: boolean;
  firing_since: string | null;
  last_value: number | null;
  checked_at: string | null;
}

export interface AlertEvent {
  id: number;
  alert_id: string;
  metric: string;
  op: 'above' | 'below';
  threshold: number;
  window_minutes: number;
  opened_at: string;
  resolved_at: string | null;
  value: number;
}

export interface Issue {
  severity: 'warn' | 'down';
  code: 'service_down' | 'node_lost' | 'dependency_down' | 'alert' | Trouble;
  subject: string;
}

export interface Health {
  enabled: boolean;
  generated_at: string;
  interval_secs: number;
  retention_days: number;
  step_secs: number;
  status: 'collecting' | 'ok' | 'warn' | 'down';
  issues: Issue[];
  metrics: Metric[];
  services: Service[];
  dependencies: Record<'valkey' | 'nats' | 'flex' | 'secrets', 'up' | 'down' | 'off'>;
  database: { connections: number | null; max_connections: number; size_bytes: number | null };
  /** `null`: backups are not set up. */
  backups: { last: string | null } | null;
  alerts: AlertEvent[];
  agents: {
    tools: { name: string; calls: number; unsuccessful: number; p95_ms: number | null }[];
    agents: { id: string; name: string; calls: number; unsuccessful: number; max_calls_per_day: number | null }[];
  };
}

export interface MetricsView {
  enabled: boolean;
  generated_at: string;
  step_secs: number;
  metrics: Metric[];
}

export type Level = 'error' | 'warn' | 'info';
export const LEVELS: { id: Level; label: string }[] = [
  { id: 'error', label: 'Error' },
  { id: 'warn', label: 'Warning' },
  { id: 'info', label: 'Info' }
];

export interface LogLine {
  id: number;
  at: string;
  node_id: string;
  service: string;
  level: Level;
  target: string;
  message: string;
  trace_id: string | null;
  fields: Record<string, unknown>;
}

export interface LogPage {
  data: LogLine[];
  meta: {
    more: boolean;
    stored: boolean;
    volume?: { since: string; until: string; step_secs: number; bars: Record<Level, number>[] };
  };
}

export interface Activity {
  id: number;
  at: string;
  actor: { kind: string; id: string };
  action: string;
  collection: string | null;
  item: string | null;
  change_set_id: string | null;
  summary: Record<string, unknown>;
}

/* ------------------------------------------------------------------- calls */

const get = async <T>(path: string, query: Record<string, string>) =>
  (await api.request('GET', path, { query })).body as T;

export const getHealth = async (range: RangeName) =>
  (await get<{ data: Health }>('/monitoring/health', { range })).data;
export const getMetrics = async (range: RangeName, area: string) =>
  (await get<{ data: MetricsView }>('/monitoring/metrics', { range, area })).data;
export const getLogs = (query: Record<string, string>) => get<LogPage>('/monitoring/logs', query);
export const getActivity = (query: Record<string, string>) =>
  get<{ data: Activity[]; meta?: { total_count?: number } }>('/activity', query);
export const getAlerts = async () =>
  (await get<{ data: { rules: Rule[]; events: AlertEvent[] } }>('/monitoring/alerts', {})).data;
export type NewRule = Pick<Rule, 'metric' | 'op' | 'threshold' | 'window_minutes'>;
export const createAlert = (rule: NewRule) => api.request('POST', '/monitoring/alerts', { body: rule });
export const changeAlert = (id: string, patch: Partial<Pick<Rule, 'enabled' | 'threshold'>>) =>
  api.request('PATCH', `/monitoring/alerts/${encodeURIComponent(id)}`, { body: patch });
export const deleteAlert = (id: string) =>
  api.request('DELETE', `/monitoring/alerts/${encodeURIComponent(id)}`);

/* ----------------------------------------------------------------- numbers */

const plain = (v: number) => {
  const digits = Math.abs(v) >= 100 ? 0 : Math.abs(v) >= 10 ? 1 : 2;
  return v.toLocaleString('en', { maximumFractionDigits: digits });
};

const scaled = (v: number, step: number, names: string[]) => {
  let i = 0;
  while (v >= step && i < names.length - 1) {
    v /= step;
    i += 1;
  }
  return `${plain(v)} ${names[i]}`;
};

/** A value with its unit; `–` when nothing was measured. */
export function show(v: number | null | undefined, unit: Unit): string {
  if (v == null) return '–';
  if (unit === 'percent') return `${plain(v)}%`;
  if (unit === 'bytes') return scaled(v, 1024, ['B', 'KB', 'MB', 'GB', 'TB']);
  if (unit === 'ms') return v >= 1000 ? `${plain(v / 1000)} s` : `${plain(v)} ms`;
  return plain(v);
}

/** How a value moved against the period before, e.g. `12% more than the day before`. */
export function change(m: Pick<Metric, 'now' | 'before' | 'unit'>, range: RangeName): string {
  const before = RANGES.find((r) => r.id === range)?.before ?? 'before';
  if (m.now == null) return 'Nothing measured yet';
  if (m.before == null) return `Nothing to compare from ${before}`;
  if (m.now === m.before) return `Same as ${before}`;
  const word = m.now > m.before ? 'more' : 'less';
  // A share of a share confuses, and nothing is a percentage of zero.
  if (m.unit === 'percent' || m.before === 0) {
    return `${show(m.before, m.unit)} ${before}`;
  }
  const by = Math.abs((m.now - m.before) / m.before) * 100;
  if (by < 1) return `Same as ${before}`;
  const text = by >= 1000 ? 'Much' : `${Math.round(by)}%`;
  return `${text} ${m.unit === 'ms' ? (word === 'more' ? 'slower' : 'faster') : word} than ${before}`;
}

/** A round number at or above `v`, so that axis labels are easy to read. */
export function ceiling(v: number): number {
  if (!(v > 0)) return 1;
  const size = 10 ** Math.floor(Math.log10(v));
  return ([1, 2, 4, 5, 8, 10].find((n) => n * size >= v * 0.9999) ?? 10) * size;
}

/** `M…L…` paths through `points`, broken where nothing was measured; x and y run from 0 to 100. */
export function paths(points: Points, max: number): { line: string; dots: { x: number; y: number }[] } {
  const x = (i: number) => (points.length > 1 ? (i / (points.length - 1)) * 100 : 50);
  const y = (v: number) => 100 - Math.min(100, (v / max) * 100);
  let line = '';
  const dots: { x: number; y: number }[] = [];
  points.forEach((v, i) => {
    if (v == null) return;
    const [starts, ends] = [points[i - 1] == null, points[i + 1] == null];
    // A lone value has no line, so it gets a dot.
    if (starts && ends) dots.push({ x: x(i), y: y(v) });
    else line += `${starts ? 'M' : 'L'}${x(i).toFixed(2)} ${y(v).toFixed(2)}`;
  });
  return { line, dots };
}

/** The time a bucket ends at: the last one ends now. */
export function timeOf(view: { generated_at: string; step_secs: number }, i: number, count: number): Date {
  return new Date(Date.parse(view.generated_at) - (count - 1 - i) * view.step_secs * 1000);
}

export function clock(d: Date, range: RangeName): string {
  return d.toLocaleString('en-GB', {
    ...(range === '7d' ? { weekday: 'short' as const } : {}),
    hour: '2-digit',
    minute: '2-digit'
  });
}

/** `32 min`, `3 h`, `2 days`. */
export function lasting(from: string, to: number): string {
  const min = Math.max(0, Math.round((to - Date.parse(from)) / 60_000));
  if (min < 1) return 'less than a minute';
  if (min < 60) return `${min} min`;
  if (min < 48 * 60) return `${Math.round(min / 60)} h`;
  return `${Math.round(min / 1440)} days`;
}

/* ------------------------------------------------------------------- words */

const ROLES: Record<string, [string, string]> = {
  all: ['Contentera', 'Everything in one service'],
  api: ['Content API', 'REST, GraphQL and SOAP'],
  worker: ['Worker', 'Deliveries, long jobs and clean-up'],
  scheduler: ['Scheduler', 'Scheduled publishing'],
  agent: ['Agent runtime', 'MCP and agent accounts'],
  omni: ['Publishing', 'Channels and posts'],
  mcp: ['MCP', 'Agent tools'],
  connect: ['Database Connect', 'The databases, for the other services']
};
export const roleName = (role: string) => ROLES[role]?.[0] ?? role;
export const roleHelp = (role: string) => ROLES[role]?.[1] ?? '';

export const DEPENDENCIES = [
  { id: 'valkey', label: 'Valkey', help: 'Shared limits and sign-outs' },
  { id: 'nats', label: 'NATS', help: 'Change events' },
  { id: 'flex', label: 'Flex database', help: 'Custom fields' },
  { id: 'secrets', label: 'Secret manager', help: 'Channel credentials' }
] as const;

const METRIC_NAMES: Record<string, [string, Unit]> = {
  requests: ['Requests per minute', 'per_minute'],
  latency_p95: ['Response time', 'ms'],
  error_rate: ['Error rate', 'percent'],
  refused: ['Refused requests per minute', 'per_minute'],
  tool_calls: ['Tool calls per minute', 'per_minute'],
  tool_latency_p95: ['Tool response time', 'ms'],
  tool_failures: ['Tool calls that did not work', 'percent'],
  db_pool: ['Connection use', 'percent'],
  db_connections: ['Database connections', 'count'],
  db_size: ['Database size', 'bytes'],
  jobs: ['Open jobs', 'count'],
  published: ['Published on schedule', 'count'],
  deliveries_sent: ['Posts sent', 'count'],
  deliveries_failed: ['Posts that failed', 'count'],
  deliveries_waiting: ['Posts waiting', 'count']
};
export const metricName = (id: string) => METRIC_NAMES[id]?.[0] ?? id;
export const metricUnit = (id: string): Unit => METRIC_NAMES[id]?.[1] ?? 'count';

/** `Response time above 300 ms`. */
export const ruleText = (r: Pick<Rule, 'metric' | 'op' | 'threshold'>) =>
  `${metricName(r.metric)} ${r.op} ${show(r.threshold, metricUnit(r.metric))}`;

export const windowText = (minutes: number) => (minutes === 60 ? '1 hour' : `${minutes} minutes`);

function issueText(i: Issue, h: Health): string {
  switch (i.code) {
    case 'service_down':
      return `No ${roleName(i.subject)} node has reported lately.`;
    case 'node_lost':
      return `Node ${i.subject} stopped reporting. The other nodes of its service still answer.`;
    case 'dependency_down':
      return `${DEPENDENCIES.find((d) => d.id === i.subject)?.label ?? i.subject} cannot be reached.`;
    case 'alert': {
      const a = h.alerts.find((e) => !e.resolved_at && e.metric === i.subject);
      return a
        ? `${ruleText(a)} for ${lasting(a.opened_at, Date.parse(h.generated_at))}.`
        : `${metricName(i.subject)} is outside its limit.`;
    }
    default:
      return TROUBLE[i.code].text;
  }
}

/** The headline of the Health screen and the sentence under it. */
export function verdict(h: Health): { title: string; text: string } {
  if (!h.enabled && h.status !== 'down') {
    return {
      title: 'Monitoring is off',
      text: 'This server does not store measurements. Remove CONTENTERA_MONITORING=0 to turn them on.'
    };
  }
  if (h.status === 'collecting') {
    return {
      title: 'Collecting the first numbers',
      text: `Each service reports every ${h.interval_secs} seconds. This page fills in by itself.`
    };
  }
  const nodes = h.services.reduce((n, s) => n + s.nodes.filter((x) => x.alive).length, 0);
  if (h.status === 'ok') {
    return {
      title: 'Everything is running',
      text: `${nodes} ${nodes === 1 ? 'node is' : 'nodes are'} up and no alert is open.`
    };
  }
  const first = h.issues[0];
  const title =
    first?.code === 'service_down'
      ? `${roleName(first.subject)} is down`
      : first?.code === 'node_lost'
        ? 'A node is missing'
        : first?.code === 'dependency_down'
          ? `${DEPENDENCIES.find((d) => d.id === first.subject)?.label ?? first.subject} is not answering`
          : first && first.code !== 'alert'
            ? TROUBLE[first.code].title
            : `${metricName(first?.subject ?? '')} needs a look`;
  const shown = h.issues.slice(0, 2).map((i) => issueText(i, h));
  const more = h.issues.length - shown.length;
  if (more > 0) shown.push(`${more} more ${more === 1 ? 'thing needs' : 'things need'} a look.`);
  return { title, text: shown.join(' ') };
}

const field = (l: LogLine, name: string) => {
  const v = l.fields[name];
  return typeof v === 'string' || typeof v === 'number' ? String(v) : '';
};

/** The line as a person would put it: a request by its route and answer, anything else as logged. */
export function headline(l: LogLine): string {
  const route = field(l, 'route');
  if (!route || !field(l, 'status')) return l.message || l.target;
  const took = Number(l.fields.duration_ms);
  return `${field(l, 'method')} ${route} answered ${field(l, 'status')} in ${show(Number.isFinite(took) ? took : null, 'ms')}`;
}

/** What a line means, where that is known. */
export function explain(l: LogLine): string {
  const status = Number(l.fields.status);
  if (!status) {
    if (l.message === 'alert started') return `${metricName(field(l, 'metric'))} went outside the limit you set.`;
    if (l.message === 'alert ended') return `${metricName(field(l, 'metric'))} is back within its limit.`;
    return '';
  }
  if (field(l, 'code').endsWith('_disabled')) return 'This part of Contentera is not set up on this server.';
  const known: Record<number, string> = {
    400: 'The request was not valid, so nothing was done.',
    401: 'The caller was not signed in, or the session had ended.',
    403: 'The caller is signed in but not allowed to do this.',
    404: 'The address, collection or item does not exist, or the caller may not know that it does.',
    409: 'The change clashed with something that already exists or has changed since.',
    413: 'The request was larger than this server accepts.',
    422: 'The data did not pass validation, so nothing was saved.',
    429: 'The caller sent too many requests and was asked to wait.',
    503: 'Something the server depends on was not available. Retrying shortly usually works.',
    504: 'The request took too long and was cancelled. If it was a write, check whether it was saved.'
  };
  if (known[status]) return known[status];
  if (status >= 500) return 'The server failed to answer. Lines with the same trace show the cause.';
  if (status >= 400) return 'The server turned the request down.';
  return 'The request worked but took longer than a second.';
}

const PHASES: Record<string, string> = {
  schema: 'Check the data model is current',
  sign_in: 'Check who is calling',
  work: 'Read data and build the answer'
};

/** The parts of a request, in the order they happen, with their start and share of the whole in percent. */
export function phases(l: LogLine): { name: string; ms: number; start: number; share: number }[] {
  const raw = l.fields.phases;
  if (typeof raw !== 'object' || raw === null) return [];
  const list = Object.keys(PHASES)
    .map((k) => ({ name: PHASES[k], ms: Number((raw as Record<string, unknown>)[k]) }))
    .filter((p) => Number.isFinite(p.ms));
  const total = list.reduce((n, p) => n + p.ms, 0);
  let at = 0;
  return list.map((p) => {
    const start = total ? (at / total) * 100 : 0;
    at += p.ms;
    return { ...p, start, share: total ? (p.ms / total) * 100 : 0 };
  });
}

const ACTIONS: Record<string, string> = {
  'item.create': 'Created an item',
  'item.update': 'Edited an item',
  'item.delete': 'Deleted an item',
  'item.publish': 'Published an item',
  'item.unpublish': 'Unpublished an item',
  'item.schedule': 'Scheduled an item',
  'item.draft': 'Saved a draft',
  'item.draft_discard': 'Discarded a draft',
  'schema.apply': 'Changed the data model',
  'permission.change': 'Changed permissions',
  'auth.login': 'Signed in',
  'change_set.propose': 'Proposed changes',
  'change_set.approve': 'Approved changes',
  'change_set.reject': 'Rejected changes',
  'change_set.apply': 'Applied changes',
  'change_set.undo': 'Undid changes',
  'agent.budget_exceeded': 'Reached a daily limit',
  'capability.invoke': 'Used a tool',
  'settings.set': 'Changed a setting',
  'omni.channel_create': 'Added a channel',
  'omni.channel_update': 'Changed a channel',
  'omni.channel_delete': 'Deleted a channel',
  'omni.post_create': 'Wrote a post',
  'omni.post_update': 'Edited a post',
  'omni.post_approve': 'Approved a post',
  'omni.post_reject': 'Rejected a post',
  'omni.post_cancel': 'Cancelled a post',
  'omni.post_reschedule': 'Moved a post to another time',
  'omni.delivery_sent': 'Sent a post',
  'omni.delivery_failed': 'Could not send a post',
  'omni.delivery_retry': 'Tried a post again',
  'omni.delivery_cancel': 'Stopped a post',
  'omni.delivery_unpublish': 'Took a post down',
  'alert.create': 'Added an alert',
  'alert.update': 'Changed an alert',
  'alert.delete': 'Deleted an alert'
};

/** `Edited an item in articles`, `Used a tool: items.list`. */
export function activityText(a: Activity): string {
  const what = ACTIONS[a.action] ?? a.action;
  if (typeof a.summary?.capability === 'string') return `${what}: ${a.summary.capability}`;
  return a.collection && !a.collection.startsWith('$') ? `${what} in ${a.collection}` : what;
}

export const KINDS: Record<string, string> = {
  user: 'Person',
  agent: 'Agent',
  token: 'API token',
  anonymous: 'Visitor',
  system: 'System'
};
