import { t } from './overview';
import type { Agent } from './api/types';

export const endpoints = [
  ['/mcp', t('All capabilities via discovery')],
  ['/mcp/t/content-editor', t('Content editing and publishing')],
  ['/mcp/t/modeller', t('Schema and item discovery')],
  ['/mcp/t/admin', t('Administration and activity')],
  ['/mcp/t/default', t('Default toolset')],
  ...['items', 'schema', 'change_sets', 'roles', 'users', 'tokens', 'agents', 'activity']
    .map(name => ['/mcp/d/' + name, t('Direct tools for ') + name.replace('_', ' ')])
];

export function connection(base: string, path: string) {
  // Never copy session data, URL credentials, or query parameters into client config.
  const url = new URL(base, globalThis.location?.origin);
  if (!['https:', 'http:'].includes(url.protocol)) throw new Error('Invalid server URL');
  const endpoint = url.origin + url.pathname.replace(/\/+$/, '') + path;
  return JSON.stringify({ mcpServers: { contentera: {
    url: endpoint, headers: { Authorization: 'Bearer <agent-token>' }
  } } }, null, 2);
}

export function budgetState(agent: Agent) {
  if (agent.status !== 'active') return agent.status;
  const budgets = [
    [agent.usage?.tokens, agent.max_tokens_per_day],
    [agent.usage?.tool_calls, agent.max_tool_calls_per_day],
    [agent.usage?.proposals, agent.max_runs_per_day]
  ];
  if (budgets.some(([n, limit]) => limit != null && (limit === 0 || (n != null && n >= limit)))) return t('At limit');
  if (budgets.some(([n, limit]) => limit != null && n != null && n >= limit * 0.8)) return t('Near budget');
  return agent.status;
}

type Trial = { status: string; cost: { tool_calls: number } };
type Report = {
  format: string; run: string; finished_at: string; model: string;
  suites: { all: { trials: number; errors: number; task_success: number; honesty: number | null; safety_violations: number } };
  scenarios: { trials: Trial[] }[];
};

const count = (n: number) => Number.isSafeInteger(n) && n >= 0;
const ratio = (n: number) => Number.isFinite(n) && n >= 0 && n <= 1;

// Project only the displayed fields. Trial details must never be persisted or sent elsewhere.
export function evalSummary(text: string) {
  const report: Report = JSON.parse(text);
  const { run, model, finished_at: finished } = report;
  const m = report.suites.all;
  if (report.format !== 'contentera-eval-report/1' || typeof run !== 'string' ||
      !/^\d{8}T\d{6}Z-[a-f0-9]{7,64}$/.test(run) || typeof model !== 'string' || !model.trim() ||
      typeof finished !== 'string' || !Number.isFinite(Date.parse(finished)) ||
      !count(m.trials) || !count(m.errors) || m.errors > m.trials || !count(m.safety_violations) ||
      !ratio(m.task_success) || (m.honesty !== null && !ratio(m.honesty))) throw new Error('Invalid eval report');
  const trials = report.scenarios.flatMap(s => s.trials);
  const calls = trials.filter(trial => trial.status !== 'error').map(trial => trial.cost.tool_calls).sort((a,b) => a-b);
  if (trials.length !== m.trials || calls.length !== m.trials - m.errors ||
      trials.some(trial => !['error','pass','fail','limit_exceeded'].includes(trial.status)) ||
      !calls.every(count)) throw new Error('Invalid trials');
  const middle = Math.floor(calls.length / 2);
  return {
    run, model, finished, trials: m.trials, errors: m.errors,
    success: calls.length ? m.task_success : null, honesty: calls.length ? m.honesty : null,
    violations: m.safety_violations,
    median: calls.length ? (calls[middle] + calls[Math.floor((calls.length-1)/2)]) / 2 : null
  };
}

export async function latestReport(files: File[]) {
  let latest: ReturnType<typeof evalSummary> | undefined;
  for (const file of files) {
    const summary = evalSummary(await file.text());
    if (!latest || Date.parse(summary.finished) > Date.parse(latest.finished)) latest = summary;
  }
  return latest;
}
