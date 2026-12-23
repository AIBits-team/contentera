/**
 * Relations in the collection builder (C2, ADR-019): a collection created with a many-to-one, then
 * a many-to-many added, changed and dropped from the data model page.
 *
 * The caller is signed in as an administrator in the Developer portal. `oneTarget` and `manyTarget`
 * must be existing typed collections.
 */
import { checkAccessibility, shownAs } from './browser-checks.mjs';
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
  await page.getByRole('link', { name: 'Data model', exact: true }).click();
  await page.getByRole('link', { name: 'New collection' }).first().click();
  await page.getByRole('link', { name: 'Advanced editor' }).click();
  await checkAccessibility(page);
  await page.getByRole('button', { name: /^FAQs/ }).click();
  await page.getByLabel('Entry preview').getByText('How long does shipping take?').waitFor();
  await page.getByLabel('Remove field 2').click();
  await page.getByLabel('Collection name').fill(collection);
  await page.getByLabel('Field 1 name').fill(field);
  await page.getByRole('button', { name: 'Connect using relationship map' }).click();
  await page.getByLabel('Connect from ' + collection, { exact: true }).press('Enter');
  await page.getByRole('button', { name: shownAs(oneTarget), exact: true }).press('Enter');
  await page.getByRole('button', { name: 'Add connection' }).click();
  assert.equal(await page.getByLabel('Relation 1 target').inputValue(), oneTarget);
  await page.getByLabel('Entry preview').getByText('Choose one from ' + oneTarget).waitFor();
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
  const card = page.getByRole('region', { name: shownAs(collection), exact: true });
  await card.waitFor();
  const panel = card.getByRole('region', { name: 'Relations of ' + collection });
  await rowOf(panel, one).waitFor();
  const oneRow = await rowOf(panel, one).innerText();
  assert.match(oneRow, /many-to-one/);
  assert.match(oneRow, new RegExp(oneTarget));
  assert.match(oneRow, /cascade/);
  await card.getByText('key of ' + one).waitFor();

  // Add a many-to-many: fill the dialog, preview the plan, apply it.
  await page.getByRole('button', { name: 'Relationship map', exact: true }).click();
  await page.getByLabel('Show connections from').selectOption(collection);
  await checkAccessibility(page);
  const source = page.getByLabel('Connect from ' + collection, { exact: true });
  await source.dragTo(page.locator('[data-node="' + manyTarget + '"]'));
  assert.equal(await dialog.getByLabel('Target collection').inputValue(), manyTarget);
  await dialog.waitFor();
  await dialog.getByLabel('Relation name').fill(many);
  await dialog.getByLabel('Kind').selectOption('many_to_many');
  await dialog.getByLabel('Target collection').selectOption(manyTarget);
  await dialog.getByLabel('On delete').selectOption('restrict');
  await dialog.getByTestId('preview-relation').click();
  await dialog.waitFor({ state: 'hidden' });
  await confirm.waitFor();
  await confirm.click();
  await page.getByTestId('relation-saved').waitFor();
  await page.getByText(many + ' · multiple', { exact:true }).waitFor();
  await page.getByRole('button', { name: /^Collections \(/ }).click();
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

  await contentSetupFlow(page, { target: oneTarget });
}

/**
 * The guided setup: a template, questions with their own aliases, connections drawn on the map, the
 * review with its plan, then the collection created with a question added to an existing one.
 */
async function contentSetupFlow(page, { target }) {
  const button = (name) => page.getByRole('button', { name, exact: true });
  const Target = target[0].toUpperCase() + target.slice(1).replaceAll('_', ' ');
  const plus = (name) => page.getByLabel(`Connect ${name} to another collection`);

  await page.getByRole('link', { name: 'Data model', exact: true }).click();
  await page.getByRole('link', { name: 'New collection' }).first().click();
  await page.getByPlaceholder('Search templates').fill('zzz');
  await page.getByText('No template matches').waitFor();
  await page.getByPlaceholder('Search templates').fill('price');
  await checkAccessibility(page);
  await button(/^Products/).click();

  // Nothing goes to the server until the form is complete.
  await button('Review form').click();
  await page.getByText('Give your collection a name.').first().waitFor();
  await page.getByLabel('Collection name').fill('Guided products');

  const preview = page.getByLabel('Entry preview');
  assert.equal(await preview.getByLabel(/Name/).inputValue(), 'Canvas tote');
  await button('Show blank form').click();
  assert.equal(await preview.getByLabel(/Name/).inputValue(), '');
  await button('Add question').click();
  await page.getByLabel('Question 4', { exact: true }).fill('Who makes it?');
  assert.equal(await page.getByLabel('Alias for question 4').inputValue(), 'who_makes_it');
  await page.getByLabel('Alias for question 4').fill('Maker');
  await page.getByLabel('Alias for question 4').press('Tab');
  assert.equal(await page.getByLabel('Alias for question 4').inputValue(), 'maker');
  await button('Move question 4 up').click();
  assert.equal(await page.getByLabel('Question 3', { exact: true }).inputValue(), 'Who makes it?');
  await page.locator('.grip').nth(2).dragTo(page.locator('.q').nth(1));
  assert.equal(await page.getByLabel('Question 2', { exact: true }).inputValue(), 'Who makes it?');
  await button('Tags').click();
  await button('Remove question 5').click();
  await button('Undo').click();
  assert.equal(await page.getByLabel('Question 5', { exact: true }).inputValue(), 'Tags');
  await checkAccessibility(page);

  // Dragging a + onto a card connects the two; so do two presses from the keyboard.
  await button('Relationship map').click();
  const find = page.getByPlaceholder('Find a collection');
  if (await find.isVisible()) await find.fill(Target);
  await plus('Guided products').dragTo(page.locator(`[data-node="${target}"]`));
  await page.getByLabel('Label', { exact: true }).fill('Owner');
  await page.getByText(`can choose one entry from ${Target}`).waitFor();
  await checkAccessibility(page);
  await button('Remove').click();
  await page.getByText('No connections yet.', { exact: false }).waitFor();
  await plus('Guided products').press('Enter');
  await plus(Target).press('Enter');
  await page.getByLabel('Label', { exact: true }).fill('Owner');
  await page.getByLabel('Relationship', { exact: true }).selectOption('one_to_one');
  await button('Done').click();

  await button('Review form').click();
  const plan = page.getByTestId('plan-review');
  await plan.waitFor();
  await plan.getByText('Technical details').click();
  assert.match(await plan.innerText(), /add_foreign_key/);
  await checkAccessibility(page);

  // One to many: the other collection gets the question.
  await button('Edit connections').click();
  await page.getByRole('button', { name: /^Owner:/ }).click();
  await page.getByLabel('Relationship', { exact: true }).selectOption('one_to_many');
  await button('Review form').click();
  await plan.getByText('Adds a question to ' + Target).waitFor();
  await page.getByTestId('apply').click();
  await page.getByTestId('applied').waitFor();
  assert.equal(await page.getByRole('alert').count(), 0, 'the connection was refused');
  await checkAccessibility(page);
  await page.getByRole('link', { name: 'Data model', exact: true }).click();
  await page.getByRole('region', { name: shownAs(target), exact: true }).getByText('key of guided_products').waitFor();

  // One to one: the key is unique, and an entry shows the question as it was asked.
  await page.getByRole('link', { name: 'Data model', exact: true }).click();
  await page.getByRole('link', { name: 'New collection' }).first().click();
  await button(/^Start from scratch/).click();
  await page.getByLabel('Collection name').fill('Guided profiles');
  await button('Add question').click();
  await page.getByLabel('Question 1', { exact: true }).fill('What is your motto?');
  await page.getByLabel('Alias for question 1').fill('motto');
  await button('Relationship map').click();
  if (await find.isVisible()) await find.fill(Target);
  await plus('Guided profiles').press('Enter');
  await plus(Target).press('Enter');
  await page.getByLabel('Relationship', { exact: true }).selectOption('one_to_one');
  await page.getByLabel('Label', { exact: true }).fill('Person');
  await button('Review form').click();
  await page.getByTestId('apply').click();
  await page.getByRole('link', { name: 'Add the first entry' }).click();
  await page.getByText('What is your motto?').waitFor();
  await page.getByRole('link', { name: 'Data model', exact: true }).click();
  const key = page.getByRole('region', { name: shownAs('guided_profiles'), exact: true }).getByRole('listitem').filter({ hasText: 'key of person' });
  assert.match(await key.innerText(), /Unique/);
}
