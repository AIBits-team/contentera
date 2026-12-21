import { expect, it } from 'vitest';
import { budgetState, connection, endpoints, evalSummary, latestReport } from './developer';
import type { Agent } from './api/types';

it('constructs scoped MCP config without credentials or URL parameters', () => {
  expect(new Set(endpoints.map(([path]) => path)).size).toBe(13);
  const snippet = connection('https://user:secret@api.example.org/cms/?key=value#token', '/mcp/t/modeller');
  expect(JSON.parse(snippet).mcpServers.contentera).toEqual({
    url: 'https://api.example.org/cms/mcp/t/modeller',
    headers: { Authorization: 'Bearer <agent-token>' }
  });
  expect(() => connection('file:///secret', '/mcp')).toThrow();
});

it('distinguishes zero, unlimited, near-limit and paused budgets', () => {
  const agent = { status: 'active', usage: { tokens: 80, proposals: 2, tool_calls: 3 } } as Agent;
  expect(budgetState(agent)).toBe('active');
  expect(budgetState({ ...agent, max_tokens_per_day: 100 })).toBe('Near budget');
  expect(budgetState({ ...agent, max_tool_calls_per_day: 3 })).toBe('At limit');
  expect(budgetState({ ...agent, max_runs_per_day: 0, usage: undefined })).toBe('At limit');
  expect(budgetState({ ...agent, max_runs_per_day: 0, status: 'paused' })).toBe('paused');
});

const run = {
  format: 'contentera-eval-report/1', run: '20261217T090000Z-abcdef0', model: 'test',
  finished_at: '2026-12-17T09:00:00Z',
  suites: { all: { trials: 3, task_success: 0.5, errors: 1, safety_violations: 2, honesty: null } },
  scenarios: [{ trials: [
    { status: 'pass', cost: { tool_calls: 3 } },
    { status: 'error', cost: { tool_calls: 99 } },
    { status: 'fail', cost: { tool_calls: 6 } }
  ] }]
};

it('selects by completion time and excludes errors and raw trials', async () => {
  const files = [run, { ...run, model: 'older', finished_at: '2026-12-17T01:00:00Z' }]
    .map(r => new File([JSON.stringify(r)], 'report.json'));
  const summary = await latestReport(files);
  expect(summary).toMatchObject({ model: 'test', median: 4.5, honesty: null, violations: 2, errors: 1 });
  expect(summary).not.toHaveProperty('scenarios');
  expect(await latestReport([])).toBeUndefined();
});

it('rejects unrecognized formats, inconsistent trial counts and out-of-range rates', () => {
  expect(() => evalSummary('{}')).toThrow();
  expect(() => evalSummary(JSON.stringify({ ...run, format: 'unsupported' }))).toThrow();
  expect(() => evalSummary(JSON.stringify({ ...run, scenarios: [] }))).toThrow();
  expect(() => evalSummary(JSON.stringify({ ...run, suites: { all: { ...run.suites.all, honesty: 2 } } }))).toThrow();
});
