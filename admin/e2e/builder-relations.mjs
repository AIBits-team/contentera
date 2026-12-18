/**
 * Relations in the collection builder (C2, ADR-019): a collection created with a many-to-one, then
 * a many-to-many added, changed and dropped from the data model page.
 *
 * The caller is signed in as an administrator in the Developer portal. `oneTarget` and `manyTarget`
 * must be existing typed collections.
 */
import { checkAccessibility } from './browser-checks.mjs';
import assert from 'node:assert/strict';

export async function builderRelationsFlow(page, o = {}) {
  const {
    collection = 'reviews',
    field = 'body',
    one = 'reviewer',
    oneTarget = 'authors',
    many = 'topics',
    manyTarget = 'tags',
    inverse = 'reviews'
  } = o;

  const rowsOf = (panel) => panel.getByTestId('relations-table').locator('tbody tr');
  const rowOf = (panel, name) => rowsOf(panel).filter({ hasText: name });
  const dialog = page.getByTestId('relation-dialog');
  const confirm = page.getByTestId('confirm-dialog-confirm');

  // A new collection with a many-to-one: the key field comes with it.
  await page.getByRole('link', { name: 'New collection' }).first().click();
  await page.getByLabel('Collection name').fill(collection);
  await page.getByLabel('Field 1 name').fill(field);
  await page.getByTestId('add-relation').click();
  await page.getByLabel('Relation 1 name').fill(one);
  await page.getByLabel('Relation 1 kind').selectOption('many_to_one');
  await page.getByLabel('Relation 1 target').selectOption(oneTarget);
  await page.getByLabel('Relation 1 on delete').selectOption('cascade');
  await page.getByLabel(/Inverse name/).fill(inverse);
  await page.getByRole('button', { name: 'Preview migration' }).click();
  await page.getByTestId('plan-review').waitFor();
  assert.match(await page.getByTestId('plan-review').innerText(), /add_foreign_key/);
  await page.getByTestId('apply').click();
  await page.getByTestId('applied').waitFor();

  // The data model lists the relation and marks the key field it manages.
  await page.getByRole('link', { name: 'Data model', exact: true }).click();
  const card = page.getByRole('region', { name: collection, exact: true });
  await card.waitFor();
  const panel = card.getByRole('region', { name: 'Relations of ' + collection });
  await rowOf(panel, one).waitFor();
  const oneRow = await rowOf(panel, one).innerText();
  assert.match(oneRow, /many-to-one/);
  assert.match(oneRow, new RegExp(oneTarget));
  assert.match(oneRow, /cascade/);
  await card.getByText('key of ' + one).waitFor();

  // Add a many-to-many: fill the dialog, preview the plan, apply it.
  await panel.getByTestId('add-relation').click();
  await dialog.waitFor();
  await dialog.getByLabel('Relation name').fill(many);
  await dialog.getByLabel('Kind').selectOption('many_to_many');
  await dialog.getByLabel('Target collection').selectOption(manyTarget);
  await dialog.getByLabel('On delete').selectOption('restrict');
  await dialog.getByTestId('preview-relation').click();
  await dialog.waitFor({ state: 'hidden' });
  await confirm.waitFor();
  await confirm.click();
  await rowOf(panel, many).waitFor();
  const manyRow = await rowOf(panel, many).innerText();
  assert.match(manyRow, /many-to-many/);
  assert.match(manyRow, /restrict/);

  // Change the delete rule: only the rule, `required`, the inverse and the annotations can change.
  await panel.getByRole('button', { name: 'Edit ' + many }).click();
  await dialog.waitFor();
  assert.equal(await dialog.getByLabel('Relation name').isDisabled(), true, 'the name of a saved relation cannot change');
  await dialog.getByLabel('On delete').selectOption('cascade');
  await dialog.getByTestId('preview-relation').click();
  await confirm.waitFor();
  await confirm.click();
  await rowsOf(panel).filter({ hasText: many }).filter({ hasText: 'cascade' }).waitFor();

  // Drop it: a many-to-many is destructive, so the plan is shown and confirmed.
  await panel.getByRole('button', { name: 'Drop ' + many }).click();
  await page.getByRole('dialog').getByText('Destructive', { exact: true }).first().waitFor();
  await confirm.click();
  await rowOf(panel, many).waitFor({ state: 'detached' });
  assert.equal(await rowsOf(panel).count(), 1, 'the many-to-one is still there');

  await checkAccessibility(page);
}
