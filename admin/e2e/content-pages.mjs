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
  await updatesFlow(page, shot, stop.status);
  await click('Save draft');
  await page.getByText('Draft saved', { exact: true }).first().waitFor();
  await click('Back to websites');
  await stop();
}

/** The live website follows its entries, stops when something looks wrong, and folds its automatic versions. */
async function updatesFlow(page, shot, status) {
  const click = (name) => page.getByRole('button', { name, exact: true }).first().click();
  const dialog = page.getByRole('dialog', { name: 'Automatic updates' });
  const live = page.getByRole('region', { name: 'Live website' });
  const versions = page.getByRole('region', { name: 'Versions' });
  // The page shows what the service says when it opens.
  const again = async () => {
    await click('Editor');
    await click('Publish');
    await live.waitFor();
  };
  // The mock articles have no summary, which the example website shows.
  await click('Remove the widgets');
  await click('Publish website');
  await live.getByText('Visitors keep seeing this version until you publish.').waitFor();
  await live.getByRole('button', { name: 'Change', exact: true }).click();
  await dialog.getByText('Visitors keep seeing the last version until you publish.').waitFor();
  assert.ok(await dialog.getByRole('radio', { name: /^Once a day/ }).isDisabled());
  await dialog.getByRole('switch', { name: /^Update by itself/ }).check();
  await dialog.getByText(/^Goes to this computer, where the website is live now\. A build of \d+ pages?/).waitFor();
  await dialog.getByRole('radio', { name: /^Once a day/ }).check();
  await dialog.getByText('At most one update a day.').waitFor();
  await checkAccessibility(page);
  await shot('updates-settings');
  await dialog.getByRole('button', { name: 'Save' }).click();
  await live.getByText('Next: at 06:00, if something changed.').waitFor();
  for (let i = 0; i < 3; i++) {
    await live.getByRole('button', { name: 'Update now' }).click();
    await page.getByText('Version ' + (i + 2) + ' is published.').waitFor();
  }
  await live.getByText(/^Last update today at .*: 2 new and 1 changed in Stories\.$/).waitFor();
  await versions.getByText('2 automatic updates').waitFor();
  await versions.getByText('Versions 2 to 3, from today.').waitFor();
  await checkAccessibility(page);
  await shot('updates-on');
  await versions.getByRole('button', { name: 'Show' }).click();
  await versions.getByRole('button', { name: 'Go back to version 2' }).click();
  await versions.getByText('Automatic updates turn off.').waitFor();
  await versions.getByRole('button', { name: 'Cancel' }).click();

  const stories = { name: 'Stories', source: 'articles' };
  status.updates.here = { on: true, when: 'soon', stopped: { kind: 'gone', ...stories, gone: 143, before: 248 } };
  await again();
  await live.getByText('143 of 248 stories are gone').waitFor();
  await live.getByText('Waiting for you').waitFor();
  await checkAccessibility(page);
  await shot('updates-gone');
  await live.getByRole('button', { name: 'Publish without them' }).click();
  await page.getByText('Version 5 is published.').waitFor();
  assert.equal(status.asked.gone, 143);

  const design = status.live.document.pages.find((p) => p.entries);
  const entries = [{ id: 'old', title: 'A', at: '2026-01-01' }, { id: 'new', title: 'B', at: '2026-02-01' }];
  const clash = { kind: 'clash', ...stories, page: design.id, path: '/stories/autumn-walk', fixed: false, entries };
  status.updates.here = { on: true, when: 'soon', waiting: { since: Date.now(), count: 1 }, stopped: clash };
  await again();
  await live.getByText('2 stories have the same address').waitFor();
  await live.getByText(/^1 change is waiting since/).waitFor();
  await checkAccessibility(page);
  await shot('updates-clash');
  await live.getByRole('button', { name: 'Leave the newer one out' }).click();
  await page.getByText('Version 6 is published.').waitFor();
  assert.deepEqual(status.asked.leave, ['new']);
}
