/**
 * Flex and hybrid mode in the collection builder (C2, ADR-008, ADR-018, ADR-023): a hybrid collection with
 * a typed and a flex field, its flex settings changed, the flex field moved into the table, then a flex
 * collection created and promoted to typed.
 *
 * The caller is signed in as an administrator in the Developer portal. `dismiss`, when given, is called
 * after every applied change (the real suite dismisses the schema-change toast that floats over the page).
 */
import { checkAccessibility, shownAs } from './browser-checks.mjs';
import assert from 'node:assert/strict';

export async function builderModeFlow(page, o = {}) {
  const {
    hybrid = 'events',
    typedField = 'title',
    flexField = 'extra',
    flex = 'logs',
    flexFieldName = 'message',
    dismiss
  } = o;

  const confirm = page.getByTestId('confirm-dialog-confirm');
  const cardOf = (name) => page.getByRole('region', { name: shownAs(name), exact: true });

  // A hybrid collection: a table for the typed field, a flex part for the other.
  await page.getByRole('link', { name: 'Data model', exact: true }).click();
  await page.getByRole('link', { name: 'New collection' }).first().click();
  await page.getByRole('link', { name: 'Advanced editor' }).click();
  await page.getByLabel('Collection name').fill(hybrid);
  await page.getByTestId('col-mode').selectOption('hybrid');
  await page.getByLabel('Field 1 name').fill(typedField);
  await page.getByRole('button', { name: 'Add field' }).click();
  await page.getByLabel('Field 2 name').fill(flexField);
  await page.getByLabel('Field 2 storage').selectOption('flex');
  await page.getByTestId('infer-attributes').check();
  await page.getByTestId('max-attributes').fill('20');
  await page.getByRole('button', { name: 'Preview migration' }).click();
  await page.getByTestId('plan-review').waitFor();
  assert.match(await page.getByTestId('plan-review').innerText(), /set_flex_options/);
  await page.getByTestId('apply').click();
  await page.getByTestId('applied').waitFor();
  await dismiss?.();

  // The data model shows the mode, the flex settings and where the values of each field live.
  await page.getByRole('link', { name: 'Data model', exact: true }).click();
  const card = cardOf(hybrid);
  await card.waitFor();
  assert.match(await card.getByTestId('mode').innerText(), /Hybrid/);
  assert.match(await card.getByTestId('flex-summary').innerText(), /infers unknown fields, at most 20 attributes/);
  assert.match(await card.getByRole('row').filter({ hasText: flexField }).innerText(), /Flex part/);

  // The flex settings live in the registry only: previewed, confirmed, applied at once.
  const panel = card.getByTestId('flex-settings');
  await panel.getByTestId('max-attributes').fill('30');
  await panel.getByTestId('save-flex-settings').click();
  await confirm.waitFor();
  await confirm.click();
  await card.getByTestId('flex-summary').filter({ hasText: 'at most 30 attributes' }).waitFor();
  await dismiss?.();

  // Moving the flex field into the table is a rewrite: previewed, then confirmed.
  await card.getByTestId('promote-field-' + flexField).click();
  await page.getByRole('dialog').getByText('Rewrite', { exact: true }).first().waitFor();
  await confirm.click();
  await card.getByRole('row').filter({ hasText: flexField }).filter({ hasText: 'Table column' }).waitFor();
  assert.equal(await card.getByTestId('promote-field-' + flexField).count(), 0, 'the field is a column now');
  await dismiss?.();

  // A flex collection: schema-free, then promoted into a typed table (a rewrite).
  await page.getByRole('link', { name: 'Data model', exact: true }).click();
  await page.getByRole('link', { name: 'New collection' }).first().click();
  await page.getByRole('link', { name: 'Advanced editor' }).click();
  await page.getByLabel('Collection name').fill(flex);
  await page.getByTestId('col-mode').selectOption('flex');
  await page.getByLabel('Field 1 name').fill(flexFieldName);
  await page.getByRole('button', { name: 'Preview migration' }).click();
  await page.getByTestId('plan-review').waitFor();
  await page.getByTestId('apply').click();
  await page.getByTestId('applied').waitFor();
  await dismiss?.();

  await page.getByRole('link', { name: 'Data model', exact: true }).click();
  const logs = cardOf(flex);
  await logs.waitFor();
  assert.match(await logs.getByTestId('mode').innerText(), /Flex/);
  assert.match(await logs.getByTestId('flex-summary').innerText(), /rejects unknown fields, at most 256 attributes/);
  await logs.getByTestId('promote-collection').click();
  await page.getByRole('dialog').getByText('Rewrite', { exact: true }).first().waitFor();
  await confirm.click();
  await logs.getByTestId('mode').filter({ hasText: 'Typed' }).waitFor();
  assert.equal(await logs.getByTestId('flex-settings').count(), 0, 'a typed collection has no flex settings');
  await dismiss?.();

  await checkAccessibility(page);
}
