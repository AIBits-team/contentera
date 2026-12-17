import { resolve } from 'node:path';
import assert from 'node:assert/strict';

export async function overviewFlow(page, shot) {
  const viewport = page.viewportSize();
  const theme = page.getByTestId('theme-toggle');
  const original = await theme.inputValue();
  await page.getByRole('group', { name: 'Portal' }).getByRole('link', { name: 'Developer' }).click();
  await page.waitForURL('**/developer/overview');
  assert.equal(await page.getByRole('link', { name: 'Overview', exact: true }).getAttribute('aria-current'), 'page');
  try {
    await page.getByText('Healthy', { exact: true }).first().waitFor();
    await page.getByRole('img', { name: 'Live MCP request rate' }).waitFor();
    await page.locator('.tiles strong').nth(2).filter({ hasText: /^\d+$/ }).waitFor();
    assert.equal(await page.getByText(/Some activity could not be loaded/).count(), 0);
    const range = page.getByLabel('Request history');
    await page.getByRole('button', { name: 'Refresh', exact: true }).focus();
    await page.keyboard.press('Tab');
    assert.ok(await range.evaluate(el => el === document.activeElement));
    await range.selectOption('60');
    assert.equal(await range.inputValue(), '60');
    await page.addScriptTag({ path: resolve('node_modules/axe-core/axe.min.js') });
    for (const mode of ['light', 'dark']) {
      await theme.selectOption(mode);
      await shot('overview-' + mode);
      const issues = await page.evaluate(async () =>
        (await window.axe.run(document)).violations.map(v => [v.id, v.nodes.map(n => n.target)]));
      assert.deepEqual(issues, []);
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await shot('overview-mobile');
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'mobile overflow');
  } finally {
    await page.setViewportSize(viewport);
    await theme.selectOption(original);
  }
}
