// Content pages: one design for every entry of a collection, with its lists, set up in Website Studio.
import assert from 'node:assert/strict';
import { checkAccessibility } from './browser-checks.mjs';
import { websiteService } from './website.mjs';

export async function contentPagesFlow(page, shot) {
  const stop = await websiteService(page);
  const btn = (name) => page.getByRole('button', { name, exact: true });
  const click = (name) => btn(name).first().click();
  const dialog = page.getByRole('dialog');
  await btn('Preview setup').or(btn('Start manually')).first().waitFor();
  if (await btn('Preview setup').count()) {
    await click('Preview setup');
    await click('Create website collection');
  }
  await click('Start manually');
  await page.getByRole('radio', { name: 'Svelte' }).check();
  await click('Open storyboard');
  await btn('Open Home').waitFor();
  const dismiss = btn('Dismiss');
  if (await dismiss.first().isVisible()) await dismiss.first().click();

  await click('Add page');
  await dialog.getByRole('radio', { name: /^Content page/ }).check();
  await checkAccessibility(page);
  await shot('content-kind');
  await dialog.getByRole('button', { name: 'Continue' }).click();
  assert.equal(await dialog.getByLabel('Collection').inputValue(), 'articles');
  assert.equal(await dialog.getByLabel('Each address ends with').inputValue(), 'slug');
  await dialog.getByText(/^\d+ pages$/).waitFor();
  await dialog.getByText('switches from Svelte to Astro').waitFor();
  await dialog.getByLabel('Address starts with').fill('/Not an address');
  await dialog.getByRole('alert').filter({ hasText: 'Use letters, numbers and dashes' }).waitFor();
  assert.ok(await dialog.getByRole('button', { name: 'Create pages' }).isDisabled());
  await dialog.getByLabel('Address starts with').fill('/notes');
  const example = dialog.getByText(/^For example \/notes\//);
  await example.waitFor();
  const taken = (await example.innerText()).replace('For example ', '');
  await dialog.getByRole('checkbox', { name: /^RSS feed/ }).check();
  await dialog.getByText(/^\d+ pages$/).waitFor();
  await checkAccessibility(page);
  await shot('content-setup');
  await dialog.getByRole('button', { name: 'Create pages' }).click();
  await dialog.waitFor({ state: 'detached' });

  // The Storyboard shows the design once, however many entries there are.
  await btn('Engine: Astro').waitFor();
  await page.getByText(/^\d+ pages, one design$/).waitFor();
  await page.getByText(/^List, \d+ pages$/).waitFor();
  await shot('content-storyboard');

  // The Editor fills the design with one entry at a time. What the entry gives cannot be typed over.
  await click('Edit design');
  const shown = page.getByRole('group', { name: 'Entry on the canvas' });
  await shown.getByText(/^1 of \d+$/).waitFor();
  const title = await shown.locator('b').innerText();
  await page.locator('.site').getByText(title, { exact: true }).first().waitFor();
  await shown.getByRole('button', { name: 'Next entry' }).click();
  await shown.getByText(/^2 of \d+$/).waitFor();
  assert.notEqual(await shown.locator('b').innerText(), title);
  await shot('content-editor');

  // A page of its own at the address of an entry, which the Publish tab has to report.
  await click('Map');
  await click('Add page');
  await dialog.getByRole('button', { name: 'Continue' }).click();
  await dialog.getByLabel('Page name').fill('Special');
  await dialog.getByLabel('Page path').fill(taken);
  await dialog.getByRole('button', { name: 'Create page' }).click();
  await dialog.waitFor({ state: 'detached' });
  await click('Save draft');
  await click('Publish');
  const checks = page.getByRole('region', { name: 'Checks' });
  await checks.getByText('An entry has the address of another page, ' + taken + '.').waitFor();
  await checkAccessibility(page);
  await shot('content-clash');
  await click('Leave it out');
  await checks.getByText('Content pages', { exact: true }).waitFor();
  await checks.getByText(/^Each article: \d+ entries and \d+ list pages\.$/).waitFor();
  await checks.getByText('Website size').waitFor();
  await checkAccessibility(page);
  await shot('content-publish');
  await stop();
  await click('Save draft');
  await page.getByText('Draft saved', { exact: true }).first().waitFor();
  await click('Back to websites');
}
