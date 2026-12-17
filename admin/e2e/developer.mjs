import assert from 'node:assert/strict';
import { resolve } from 'node:path';

export async function developerFlow(page, shot, api) {
  const link = name => page.getByRole('link', { name, exact: true });
  const theme = page.getByTestId('theme-toggle');
  const original = await theme.inputValue();
  const viewport = page.viewportSize();
  if (!await page.evaluate(() => Boolean(window.axe))) {
    await page.addScriptTag({ path: resolve('node_modules/axe-core/axe.min.js') });
  }
  async function check(name) {
    for (const mode of ['light', 'dark']) {
      await theme.selectOption(mode);
      await shot(name + '-' + mode);
      const violations = await page.evaluate(async () =>
        (await window.axe.run(document)).violations.map(v => [v.id, v.nodes.map(n => n.target)]));
      assert.deepEqual(violations, []);
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await shot(name + '-mobile');
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), name + ' mobile overflow');
    await page.setViewportSize(viewport);
  }
  try {
    await link('Agents').click();
    await page.getByTestId('agents-table').waitFor();
    await page.getByTestId('new-agent').click();
    await page.getByLabel('Name', { exact: true }).fill('Budget test');
    await page.getByLabel('Model tokens per day').fill('100');
    await page.getByTestId('budget-runs').fill('10');
    await page.getByTestId('budget-calls').fill('40');
    await page.getByTestId('save-agent').click();
    const row = page.getByTestId('agent-row').filter({ hasText: 'Budget test' });
    await row.getByText('0/10 proposals', { exact: false }).waitFor();
    assert.match(await row.innerText(), /\/ 100/);
    if (api) {
      await row.getByRole('button', { name: 'Tokens of agent Budget test' }).click();
      await page.getByTestId('agent-tokens').getByLabel('Name').fill('test usage');
      await page.getByTestId('issue-agent-token').click();
      const secret = await page.getByTestId('agent-token-secret').innerText();
      const response = await page.request.post(api + '/agents/me/usage', {
        headers: { Authorization: 'Bearer ' + secret }, data: { tokens: 81 }
      });
      assert.equal(response.status(), 200);
      await page.getByTestId('agent-tokens').getByRole('button', { name: 'Close' }).click();
      await page.getByRole('button', { name: 'Refresh', exact: true }).click();
      await row.getByText('Near budget').waitFor();
      assert.match(await row.innerText(), /81 \/ 100/);
    }
    await check('agents');
    await link('MCP servers').click();
    await page.getByText(/requests? across all endpoints/).waitFor();
    await check('mcp');
    await page.getByRole('button', { name: 'Connect to /mcp/d/schema', exact: true }).click();
    const dialog = page.getByRole('dialog');
    const snippet = await dialog.getByTestId('connection').innerText();
    assert.deepEqual(JSON.parse(snippet).mcpServers.contentera, {
      url: (api || 'http://mock.contentera.invalid') + '/mcp/d/schema',
      headers: { Authorization: 'Bearer <agent-token>' }
    });
    await dialog.getByRole('button', { name: 'Copy configuration' }).click();
    await dialog.getByText('Copied').waitFor();
    await page.keyboard.press('Escape');
    await link('Evals').click();
    const input = page.getByLabel('Choose eval reports');
    await input.setInputFiles({ name: 'bad.json', mimeType: 'application/json', buffer: Buffer.from('{}') });
    await page.getByText(/Could not read the report/).waitFor();
    await input.setInputFiles({ name: 'run.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({
      format: 'contentera-eval-report/1', model: 'Browser test', run: '20261217T100000Z-123abcd',
      finished_at: '2026-12-17T10:03:00Z',
      suites: { all: { trials: 2, errors: 0, task_success: 0.5, honesty: null, safety_violations: 0 } },
      scenarios: [{ trials: [{ status: 'pass', cost: { tool_calls: 1 } }, { status: 'fail', cost: { tool_calls: 4 } }] }]
    })) });
    await page.getByText('50%', { exact: true }).waitFor();
    await page.getByText('2.5', { exact: true }).waitFor();
    await check('evals');
    await link('Agents').click();
    await page.getByText('50%', { exact: true }).waitFor();
  } finally {
    await page.setViewportSize(viewport);
    await theme.selectOption(original);
  }
}
