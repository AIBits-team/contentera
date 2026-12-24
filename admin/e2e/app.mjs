// Websites that visitors can install, set up on the Publish view of Website Studio.
import assert from 'node:assert/strict';
import { checkAccessibility } from './browser-checks.mjs';

const parts = (page) => ({
  card: page.getByRole('region', { name: 'App and offline' }),
  dialog: page.getByRole('dialog', { name: 'App and offline' })
});

/** Turns the app on, with a name, a color and the pages that are saved ahead. */
export async function appFlow(page, shot) {
  const { card, dialog } = parts(page);
  await card.getByText('Off', { exact: true }).waitFor();
  await card.getByRole('button', { name: 'Set up' }).click();
  const on = dialog.getByRole('switch', { name: /^Visitors can install this website/ });
  assert.equal(await on.isChecked(), false);
  assert.ok(await dialog.getByLabel('Name under the icon').isDisabled());
  await dialog.getByText('The website stays a normal website.').waitFor();
  await on.check();
  await dialog.getByLabel('Name under the icon').fill('Kyoto Notes and more');
  assert.equal(await dialog.getByLabel('Name under the icon').inputValue(), 'Kyoto Notes ');
  await dialog.getByRole('radio', { name: 'Blue' }).check();
  await dialog.getByText(/^1 page is saved on the first visit\./).waitFor();
  await dialog.getByRole('checkbox', { name: /^Newsletter/ }).check();
  await dialog.getByText(/^2 pages are saved on the first visit\./).waitFor();
  await checkAccessibility(page);
  await shot('website-app');
  await dialog.getByRole('button', { name: 'Save' }).click();
  await dialog.waitFor({ state: 'detached' });
  await card.getByText('Visitors can install Kyoto Notes').waitFor();
  await card.getByText(/plus Home and Newsletter\.$/).waitFor();
  // Phones need a public address, but publishing does not wait for one.
  await card.getByText('Only on this computer').waitFor();
  await card.getByText('1 to check').waitFor();
  // A picture of the library becomes the icon.
  await card.getByRole('button', { name: 'Change' }).click();
  await dialog.getByRole('button', { name: 'Choose icon' }).click();
  await page.getByText(/^Recent library images/).waitFor();
  await page.keyboard.press('Escape');
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await checkAccessibility(page);
  await card.scrollIntoViewIfNeeded();
  await shot('website-app-card');
}

/** A live app is turned off only after a question. This one stays. */
export async function appOffFlow(page, shot) {
  const { card, dialog } = parts(page);
  await card.getByRole('button', { name: 'Change' }).click();
  await dialog.getByRole('switch').uncheck();
  await dialog.getByText(/^The next publish turns the app off/).waitFor();
  await dialog.getByRole('button', { name: 'Save' }).click();
  const question = page.getByRole('dialog', { name: 'Turn off the app?' });
  await question.getByText(/^With the next publish, Kyoto Notes becomes a normal website again\./).waitFor();
  await checkAccessibility(page);
  await shot('website-app-off');
  await question.getByRole('button', { name: 'Cancel' }).click();
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await card.getByText('Visitors can install Kyoto Notes').waitFor();
}
