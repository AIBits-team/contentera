// Requires a disposable packaged admin with the test namespace granted to the operator.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { chromium } from 'playwright-core';

const name = 'test/browser-' + randomUUID();
const marker = randomUUID();
const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
try {
  const page = await browser.newPage();
  page.setDefaultTimeout(10000);
  await page.goto('http://127.0.0.1:' + (process.env.CONTENTERA_ADMIN_PORT || '8081'));
  await page.getByLabel('Email').fill(process.env.CONTENTERA_ADMIN_EMAIL);
  await page.getByLabel('Password').fill(process.env.CONTENTERA_ADMIN_PASSWORD);
  await page.getByTestId('login-submit').click();
  await page.getByRole('group', { name: 'Portal' }).getByRole('link', { name: 'Developer' }).click();
  await page.getByRole('link', { name: 'Secrets', exact: true }).click();
  await page.getByLabel('Namespace/name').fill(name);
  await page.getByLabel('New value').fill(marker);
  await page.getByRole('button', { name: 'Create secret' }).click();
  const row = page.locator('.entry').filter({ hasText: name });
  await row.getByText('v1 · Active').waitFor();
  await row.getByRole('button').click();
  await page.getByRole('heading', { name: 'Stored versions' }).waitFor();
  assert.equal(await page.getByLabel('New value').inputValue(), '');
  await page.getByLabel('New value').fill(randomUUID());
  await page.getByRole('button', { name: 'Replace value' }).click();
  await row.getByText('v2 · Active').waitFor();
  await row.getByRole('button').click();
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Disable', exact: true }).click();
  await row.getByText('v3 · Disabled').waitFor();
  await row.getByRole('button').click();
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Restore', exact: true }).last().click();
  await row.getByText('v4 · Active').waitFor();
  // Needs can_bind on the test namespace.
  await row.getByRole('button').click();
  await page.getByText('Nothing can use this secret yet.').waitFor();
  await page.getByLabel('Channel type').selectOption('omni.custom_http');
  await page.getByLabel('Endpoint URL').fill('https://HOOKS.example/in');
  await page.getByRole('button', { name: 'Allow use' }).click();
  const use = page.locator('.entry').filter({ hasText: 'Custom HTTP · https://hooks.example/in' });
  await use.waitFor();
  page.once('dialog', dialog => dialog.accept());
  await use.getByRole('button', { name: 'Remove' }).click();
  await page.getByText('Nothing can use this secret yet.').waitFor();
  assert(!await page.evaluate(value =>
    [document.body.innerText, JSON.stringify(localStorage), JSON.stringify(sessionStorage)]
      .some(text => text.includes(value)), marker));
  console.log('Secret creation, replacement, history, disable and allowed uses passed');
} finally {
  await browser.close();
}
