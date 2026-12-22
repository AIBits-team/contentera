import assert from 'node:assert/strict';
import { checkAccessibility } from './browser-checks.mjs';

/**
 * Changing what already exists on the Data model page: a field is added, changed, renamed and deleted, and the
 * collection is described and deleted. Shared by the mock smoke test and the real-server suite. Starts on any
 * Developer page.
 */
export async function editModelFlow(page, { collection = 'edit_me' } = {}) {
  const button = (name) => page.getByRole('button', { name, exact: true });
  const dialog = page.getByTestId('field-dialog');
  const card = page.getByRole('region', { name: collection, exact: true });
  const tile = (name) => card.getByRole('listitem').filter({ hasText: name });
  const main = page.getByRole('navigation', { name: 'Main' });

  // One menu entry, which stays current while a collection is being created.
  assert.equal(await main.getByRole('link', { name: 'New collection' }).count(), 0);
  await main.getByRole('link', { name: 'Data model', exact: true }).click();
  await page.getByRole('heading', { name: 'Data model', level: 1 }).waitFor();
  await page.getByRole('link', { name: 'New collection', exact: true }).first().click();
  await page.getByRole('link', { name: 'Advanced editor' }).click();
  await main.locator('a[aria-current=page]', { hasText: 'Data model' }).waitFor();
  await page.getByLabel('Collection name').fill(collection);
  await page.getByLabel('Field 1 name').fill('title');
  await button('Preview migration').click();
  await page.getByTestId('apply').click();
  await page.getByRole('link', { name: 'View data model' }).click();
  await card.waitFor();

  // An optional field is added at once; a taken name is refused before anything is sent.
  await card.getByRole('button', { name: 'Add field' }).click();
  await dialog.getByLabel('Field name').fill('title');
  await dialog.getByRole('button', { name: 'Add field' }).click();
  await dialog.getByText('"title" is already used here').waitFor();
  await dialog.getByLabel('Field name').fill('minutes');
  await dialog.getByRole('button', { name: 'Add field' }).click();
  await dialog.waitFor({ state: 'detached' });
  await tile('minutes').waitFor();

  // A new type, a default and a rename: reviewed, then applied together.
  await card.getByRole('button', { name: 'Edit minutes' }).click();
  await checkAccessibility(page);
  assert.equal(await dialog.getByRole('button', { name: 'Save changes' }).isDisabled(), true);
  await dialog.getByLabel('Field name').fill('reading_time');
  await dialog.getByLabel('Type').selectOption('integer');
  await dialog.getByLabel('Default value').fill('soon');
  await dialog.getByRole('button', { name: 'Save changes' }).click();
  await dialog.getByText('Enter a whole number').waitFor();
  await dialog.getByLabel('Default value').fill('5');
  await dialog.getByRole('button', { name: 'Save changes' }).click();
  await dialog.getByText('Rewrite', { exact: true }).first().waitFor();
  await dialog.getByText('must be updated', { exact: false }).waitFor();
  await checkAccessibility(page);
  await dialog.getByRole('button', { name: 'Apply changes' }).click();
  await tile('reading time').getByText('Whole number').waitFor();
  assert.equal(await tile('minutes').count(), 0);

  // A description needs no review, and is there when the field is opened again.
  await card.getByRole('button', { name: 'Edit reading_time' }).click();
  assert.equal(await dialog.getByLabel('Default value').inputValue(), '5');
  await dialog.getByLabel('Description').fill('Minutes to read');
  await dialog.getByRole('button', { name: 'Save changes' }).click();
  await dialog.waitFor({ state: 'detached' });
  // The list is refreshed in the background: wait until it has the description.
  await assertEventually(async () => {
    await card.getByRole('button', { name: 'Edit reading_time' }).click();
    const value = await dialog.getByLabel('Description').inputValue();
    if (value !== 'Minutes to read') await dialog.getByRole('button', { name: 'Cancel' }).click();
    return value === 'Minutes to read';
  });

  // Deleting asks first, and going back keeps the field.
  await dialog.getByRole('button', { name: 'Delete field' }).click();
  await dialog.getByText('This cannot be undone.', { exact: false }).waitFor();
  await dialog.getByRole('button', { name: 'Back to edit' }).click();
  await dialog.getByRole('button', { name: 'Delete field' }).click();
  await dialog.getByText('Destructive', { exact: true }).first().waitFor();
  await dialog.getByRole('button', { name: 'Delete field' }).click();
  await tile('reading time').waitFor({ state: 'detached' });

  // The collection itself.
  const whole = page.getByTestId('collection-dialog');
  await button('Edit collection ' + collection).click();
  await whole.getByLabel('Description').fill('Made to be changed');
  await whole.getByRole('button', { name: 'Save changes' }).click();
  await card.getByText('Made to be changed').waitFor();
  await button('Edit collection ' + collection).click();
  await whole.getByRole('button', { name: 'Delete collection' }).click();
  await whole.getByText('with all of its fields and items', { exact: false }).waitFor();
  await whole.getByRole('button', { name: 'Delete collection' }).click();
  await card.waitFor({ state: 'detached' });
}

async function assertEventually(check, tries = 20) {
  for (let i = 0; i < tries; i++) {
    if (await check()) return;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  assert.fail('the change did not show up');
}
