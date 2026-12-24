import assert from 'node:assert/strict';
import { checkAccessibility } from './browser-checks.mjs';

/** Build a form, give its answers a place, publish it and read an answer. Starts on Publish. */
export async function formFlow(page, shot) {
  const btn = (name) => page.getByRole('button', { name, exact: true }).first();
  const click = (name) => btn(name).click();
  const dialog = page.getByRole('dialog');
  const canvas = page.locator('.canvas');
  await click('Editor');
  await click('Widgets');
  await click('Contact');
  await btn(/^Contact · /).first().click();
  await click('Settings');
  await page.getByText('Choose where answers go before you publish.').waitFor();
  await click('Add question');
  await shot('formQuestionKinds');
  await dialog.getByRole('button', { name: /^Choice/ }).click();
  await dialog.getByLabel('Question').fill('Which walk?');
  await dialog.getByLabel('Choices, one per line').fill('Morning\nEvening');
  await checkAccessibility(page, 'website form question');
  await dialog.getByRole('button', { name: 'Done' }).click();
  await canvas.locator('[data-form]').getByLabel('Which walk?').waitFor();
  const order = () => canvas.locator('[data-question] label').allInnerTexts();
  await page.getByRole('button', { name: /^Move Which walk\?/ }).press('ArrowUp');
  assert.deepEqual((await order()).map((t) => t.split(' (')[0]), ['Name', 'Email', 'Which walk?', 'Message']);
  await click('Set up answers');
  await dialog.getByText('Visitors can send answers, but cannot read them.').waitFor();
  await shot('formAnswersSetup');
  await checkAccessibility(page, 'website set up answers');
  await dialog.getByRole('button', { name: 'Create collection' }).click();
  await page.getByText('Only your team reads the answers.', { exact: false }).waitFor();
  // A question that was written later gets its field with one press.
  await click('Add question');
  await dialog.getByRole('button', { name: /^Phone/ }).click();
  await dialog.getByLabel('Question').fill('Phone');
  await dialog.getByRole('button', { name: 'Done' }).click();
  await click('Add a field for it');
  await btn('Add a field for it').waitFor({ state: 'detached' });
  await shot('formPanel');
  await click('Publish');
  // The code was turned off, so it needs a new review.
  await page.getByLabel(/I know this code/).check();
  await btn('Publish changes').click();
  await page.getByText(/^Version \d+ is published\.$/).waitFor();
  // Sending from a published page is tested in render/screens.test.mjs. Here the answer comes from the content form.
  const visit = (href) =>
    page.evaluate((to) => {
      const link = document.body.appendChild(Object.assign(document.createElement('a'), { href: to }));
      link.click();
      link.remove();
    }, href);
  await visit('/content/contact_answers/new');
  await page.getByLabel(/^name/i).fill('Linh Tran');
  await page.getByLabel(/^email/i).fill('linh@example.com');
  await page.getByLabel(/^message/i).fill('Is there a walk in April?');
  await page.getByLabel(/^inbox/i).fill('new');
  await page.getByTestId('save-item').click();
  await page.waitForURL(/contact_answers\/(?!new)|contact_answers$/);
  await visit('/change-sets');
  await page.getByRole('link', { name: 'Reviews, 1 new website answer' }).waitFor();
  await page.getByText('Contact answers: 1 new message from your website.').waitFor();
  await page.getByRole('main').getByRole('link', { name: 'Open', exact: true }).click();
  await page.getByText('1 new message.', { exact: true }).waitFor();
  await page.getByRole('button', { name: /Linh Tran/ }).click();
  const message = page.getByRole('region', { name: 'Message', exact: true });
  await message.getByText('Is there a walk in April?').waitFor();
  await page.getByText('No new messages.').waitFor();
  assert.match(await message.getByRole('link', { name: 'Answer by email' }).getAttribute('href'), /^mailto:linh@example\.com\?subject=Re/);
  await checkAccessibility(page, 'website answers');
  await shot('formAnswers');
  const download = page.waitForEvent('download');
  await click('Export CSV');
  assert.match((await download).suggestedFilename(), /^my-website-contact-on-home\.csv$/);
  await message.getByRole('button', { name: 'Mark as spam' }).click();
  await page.getByText('Nobody has sent this form yet.').waitFor();
  await click('Spam');
  await page.getByRole('button', { name: /Linh Tran/ }).click();
  await message.getByRole('button', { name: 'Delete' }).click();
  await message.getByRole('button', { name: 'Delete message' }).click();
  await page.getByText('No spam.').waitFor();
  await shot('formNoSpam');
  await reachFlow(page, shot);
}

/** A website on another server needs an address for its forms, or an email button. */
async function reachFlow(page, shot) {
  const click = (name) => page.getByRole('button', { name, exact: true }).first().click();
  const dialog = page.getByRole('dialog');
  await click('Publish');
  await click('Connect');
  await click('Connect Cloudflare');
  await dialog.getByLabel('Key').fill('a-key-of-the-owner');
  await dialog.getByRole('button', { name: 'Connect', exact: true }).click();
  await click('New website');
  await click('Use this address');
  await page.getByText('Your form cannot reach Contentera').waitFor();
  await click('Check address');
  await page.getByText('Enter the address.').waitFor();
  await checkAccessibility(page, 'website form address');
  await shot('formReach');
  await page.getByLabel('Address', { exact: true }).fill('forms.example.com');
  await click('Check address');
  await page.getByText('Your form cannot reach Contentera').waitFor({ state: 'detached' });
  await click('Change how forms work');
  await page.getByRole('radio', { name: /^Use an email button/ }).check();
  await page.getByLabel('Your email address').fill('hello@example.com');
  await click('Use email button');
  await page.getByText('hello@example.com').first().waitFor();
  await shot('formReachEmail');
}
