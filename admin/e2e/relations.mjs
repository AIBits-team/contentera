/**
 * Relation editors of the content form (C2, ADR-019): the picker of a many-to-one, the list of a
 * many-to-many, inline create, saving and what survives a reload.
 *
 * The caller signs in first and the data must exist: a collection with a many-to-one relation to
 * another collection and a many-to-many one. Mock mode seeds `books` (author, tags).
 */
import { checkAccessibility, shownAs } from './browser-checks.mjs';
import assert from 'node:assert/strict';

export async function relationFlow(page, o = {}) {
  const {
    collection = 'books',
    one = 'author',
    many = 'tags',
    pickOne = 'Grace Hopper',
    pickMany = 'release',
    createdName = 'Created from the picker'
  } = o;

  const linksOf = (name) => '[data-testid="relation-' + name + '"] .links .linked';
  const field = (name) => page.getByTestId('relation-' + name);
  const dialog = (name) => page.getByTestId('relation-picker-' + name);
  const names = (name) => page.locator(linksOf(name)).allInnerTexts();

  /** Wait until the linked items show their names rather than the ids the item carries. */
  const named = (name) =>
    page.waitForFunction(
      (selector) => {
        const nodes = [...document.querySelectorAll(selector)];
        return nodes.length > 0 && nodes.every((node) => !/^[0-9a-f]{8}-/i.test((node.textContent ?? '').trim()));
      },
      linksOf(name)
    );

  await page.getByTestId('collection-list').getByRole('link', { name: shownAs(collection), exact: true }).click();
  await page.getByTestId('items-table').waitFor();
  await page.getByRole('link', { name: 'Edit item 1', exact: true }).click();
  await field(one).waitFor();
  await field(many).waitFor();
  await named(one);
  await named(many);

  const before = { one: await names(one), many: await names(many) };
  assert.equal(before.one.length, 1, 'the many-to-one shows its linked item');

  // Many-to-one: pick another item through the searchable dialog.
  await field(one).getByRole('button', { name: 'Change ' + one }).click();
  await dialog(one).waitFor();
  await dialog(one).getByRole('searchbox').fill(pickOne);
  await dialog(one).getByRole('button', { name: 'Select ' + pickOne }).click();
  await dialog(one).waitFor({ state: 'hidden' });
  await named(one);
  assert.deepEqual(await names(one), [pickOne]);

  // Many-to-many: add one item, then remove the first link.
  await field(many).getByRole('button', { name: 'Add item to ' + many }).click();
  await dialog(many).waitFor();
  await dialog(many).getByRole('searchbox').fill(pickMany);
  await dialog(many).getByRole('button', { name: 'Add ' + pickMany }).click();
  await dialog(many).getByRole('button', { name: 'Done' }).click();
  await dialog(many).waitFor({ state: 'hidden' });
  await named(many);
  const added = await names(many);
  assert.ok(added.includes(pickMany), 'the added item is linked');
  assert.equal(added.length, before.many.length + 1);
  await field(many).getByRole('button', { name: /^Remove / }).first().click();
  const removed = await names(many);
  assert.equal(removed.length, added.length - 1);

  // Inline create: a new item of the target collection is linked at once.
  await field(many).getByRole('button', { name: 'Add item to ' + many }).click();
  await dialog(many).waitFor();
  await dialog(many).getByRole('button', { name: 'Create new item' }).click();
  await dialog(many).getByLabel(/^name/).fill(createdName);
  await dialog(many).getByTestId('save-item').click();
  // The new item is linked at once, so its row already says so.
  await dialog(many).getByRole('button', { name: createdName + ' is linked' }).waitFor();
  await dialog(many).getByRole('button', { name: 'Done' }).click();
  await dialog(many).waitFor({ state: 'hidden' });
  await named(many);
  const withCreated = await names(many);
  assert.ok(withCreated.includes(createdName), 'the created item is linked');

  // Save, then leave the item and open it again: the links are what the server stored.
  const itemId = new URL(page.url()).pathname.split('/').pop();
  await page.getByTestId('save-item').click();
  await page.getByTestId('saved').waitFor();
  await page.getByTestId('collection-list').getByRole('link', { name: shownAs(collection), exact: true }).click();
  await page.getByTestId('items-table').waitFor();
  await page
    .getByRole('checkbox', { name: 'Select item ' + itemId })
    .locator('xpath=ancestor::tr')
    .getByRole('link', { name: /^Edit item / })
    .click();
  await field(one).waitFor();
  await named(one);
  await named(many);
  assert.deepEqual(await names(one), [pickOne]);
  assert.deepEqual(await names(many), withCreated);

  await checkAccessibility(page);
}
