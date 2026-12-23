import { checkAccessibility } from './browser-checks.mjs';
import assert from 'node:assert/strict';

/** Health, Logs, Metrics and Backups: what each screen is for, then both themes, a phone and axe. */
export async function monitoringFlow(page, shot, password) {
  const viewport = page.viewportSize();
  const theme = page.getByTestId('theme-toggle');
  const original = await theme.inputValue();
  const open = (name) => page.locator('#sidebar').getByRole('link', { name, exact: true }).click();
  await page.getByRole('group', { name: 'Portal' }).getByRole('link', { name: 'Developer' }).click();

  const ready = {
    Health: () => page.getByTestId('health').waitFor(),
    Logs: () => page.getByTestId('log-list').getByText(/^Showing \d+/).waitFor(),
    Metrics: () => page.getByTestId('metric').waitFor(),
    Backups: () => page.getByTestId('backups').waitFor()
  };
  const look = async (name) => {
    const slug = name.toLowerCase();
    for (const mode of ['light', 'dark']) {
      await theme.selectOption(mode);
      await shot(`${slug}-${mode}`);
      await checkAccessibility(page);
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await shot(`${slug}-mobile`);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${slug}: mobile overflow`);
    await page.setViewportSize(viewport);
  };

  try {
    await open('Health');
    await ready.Health();
    assert.ok(['ok', 'collecting'].includes(await page.getByTestId('verdict').getAttribute('data-status')));
    await page.getByRole('button', { name: /^Response time/ }).click();
    await page.getByRole('slider', { name: 'Response time over time' }).waitFor();
    await page.getByRole('group', { name: 'Period' }).getByRole('button', { name: '1 hour' }).click();
    assert.ok(await page.getByTestId('services').locator('tbody tr').count() > 0);
    await look('Health');

    await open('Logs');
    await ready.Logs();
    const entries = page.getByTestId('log-list').locator('.entry');
    await entries.first().click();
    const detail = page.getByTestId('log-detail');
    await detail.getByText('Service', { exact: true }).waitFor();
    await look('Logs');
    await detail.getByRole('button', { name: 'Close' }).click();
    await page.getByLabel('Search the log').fill('nothing has this text');
    await page.getByText(/^Nothing matches/).waitFor();
    await page.getByLabel('Search the log').fill('');
    await page.getByRole('button', { name: 'Who did what' }).click();
    await page.getByLabel('Who', { exact: true }).selectOption('user');
    await entries.filter({ hasText: 'Person' }).first().waitFor();

    await open('Metrics');
    await ready.Metrics();
    await page.getByRole('button', { name: 'Create alert' }).click();
    const form = page.getByTestId('alert-form');
    await form.getByLabel('Limit').fill('123456');
    await form.getByRole('button', { name: 'Save alert' }).click();
    const rule = page.getByTestId('alert-rules').locator('tr', { hasText: '123,456' });
    await rule.waitFor();
    await look('Metrics');
    await rule.getByRole('button', { name: /^Turn off/ }).click();
    await rule.getByText('Off', { exact: true }).waitFor();
    await rule.getByRole('button', { name: /^Delete/ }).click();
    await page.getByTestId('confirm-dialog-confirm').click();
    await rule.waitFor({ state: 'detached' });
    for (const area of ['Agents', 'Data', 'Publishing']) {
      await page.getByRole('group', { name: 'Area' }).getByRole('button', { name: area }).click();
      await page.getByTestId('metric').waitFor();
    }

    await open('Backups');
    await ready.Backups();
    const list = page.getByTestId('backup-list').locator('tbody tr');
    const count = await list.count();
    await page.getByRole('button', { name: 'Back up now' }).click();
    await list.nth(count).waitFor({ timeout: 15_000 });
    const plan = page.getByTestId('backup-plan');
    await plan.getByLabel('Make a backup').selectOption('week');
    await plan.getByLabel('On', { exact: true }).selectOption('7');
    await plan.getByRole('button', { name: 'Save plan' }).click();
    await page.getByText('Plan saved').waitFor();
    await look('Backups');
    await list.first().getByRole('button', { name: /^Restore/ }).click();
    const dialog = page.getByRole('dialog');
    await dialog.getByLabel('Your password').fill('not the password');
    await dialog.getByRole('button', { name: 'Restore' }).click();
    await dialog.getByText('Wrong password.').waitFor();
    await dialog.getByLabel('Your password').fill(password);
    await dialog.getByRole('button', { name: 'Restore' }).click();
    await page.getByTestId('restored').waitFor({ timeout: 15_000 });
  } finally {
    await page.setViewportSize(viewport);
    await theme.selectOption(original);
  }
}
