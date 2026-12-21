// Exercise the public quickstart against a disposable Compose project.
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';

/** Switch the portal (User | Developer) if it is not the current one. */
const portal = async (page, name) => {
  const link = page.getByRole('group', { name: 'Portal' }).getByRole('link', { name });
  // The quickstart always signs in as admin. Wait for the shell after login.
  await link.waitFor();
  if ((await link.getAttribute('aria-current')) !== 'true') await link.click();
};

const admin = process.env.INSTALL_ADMIN_URL || 'http://127.0.0.1:8081';
const api = process.env.INSTALL_API_URL || 'http://127.0.0.1:8080';
const collection = 'articles_' + Date.now();
const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
try {
  const page = await browser.newPage();
  await page.goto(admin);
  await page.getByLabel('Email').fill('admin@example.com');
  await page.getByLabel('Password').fill('change-me-please-123');
  await page.getByTestId('login-submit').click();
  await portal(page, 'Developer');
  await page.getByRole('link', { name: 'Data model' }).click();
  await page.getByRole('link', { name: 'Collections', exact: true }).click();
  await page.getByRole('link', { name: 'New collection' }).first().click();
  await page.getByRole('link', { name: 'Advanced editor' }).click();
  await page.getByLabel('Collection name').fill(collection);
  await page.getByLabel('Field 1 name').fill('title');
  await page.getByLabel('Draft / publish workflow').check();
  await page.getByRole('button', { name: 'Preview migration' }).click();
  await page.getByTestId('apply').click();
  await page.getByTestId('applied').waitFor();
  await portal(page, 'User');
  await page.locator('nav[aria-label=Main]').getByRole('link', { name: collection }).click();
  await page.getByTestId('new-item').click();
  await page.getByLabel(/^title/).fill('Hello Contentera');
  await page.getByTestId('save-item').click();
  await page.waitForURL(/\/content\/[^/]+\/[0-9a-f-]{36}$/);
  await page.reload(); // The packaged server must also serve deep links.
  await page.getByRole('button', { name: 'Publish', exact: true }).click();
  await page.getByRole('dialog').getByTestId('confirm-dialog-confirm').click();
  await page.getByRole('dialog').waitFor({ state: 'hidden' });
  await portal(page, 'Developer');
  await page.getByRole('link', { name: 'Roles & permissions' }).click();
  await page.getByTestId('role-public').getByRole('link', { name: 'Permissions' }).click();
  await page.getByLabel('Allow read on ' + collection).check();
  await page.getByTestId('save-permissions').click();
  await page.getByTestId('permissions-saved').waitFor();
  const response = await fetch(api + '/items/' + collection);
  assert.equal(response.status, 200);
  const { data } = await response.json();
  assert.equal(data.length, 1);
  assert.equal(data[0].title, 'Hello Contentera');
  assert.equal(data[0].status, 'published');
  console.log('First install passed: anonymous REST read returned the item published in the packaged admin.');
} finally {
  await browser.close();
}
