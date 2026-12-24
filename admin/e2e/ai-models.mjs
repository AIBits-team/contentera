import { checkAccessibility } from './browser-checks.mjs';
import assert from 'node:assert/strict';

/** Connect AI with a key and with an address, manage a connection, models and prices, both themes, a phone and axe. */
export async function aiModelsFlow(page, shot) {
  const viewport = page.viewportSize();
  const theme = page.getByTestId('theme-toggle');
  const original = await theme.inputValue();
  const connections = page.getByTestId('ai-connections').getByRole('listitem');
  const models = page.getByTestId('ai-model-list').locator('tbody tr');
  const dialog = page.getByTestId('connect-ai');
  const manage = page.getByTestId('manage-ai');
  const button = (name) => dialog.getByRole('button', { name, exact: true });
  const look = async (name) => {
    for (const mode of ['light', 'dark']) {
      await theme.evaluate((el, value) => { el.value = value; el.dispatchEvent(new Event('change', { bubbles: true })); }, mode);
      await shot(`ai-${name}-${mode}`);
      await checkAccessibility(page);
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await shot(`ai-${name}-mobile`);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${name}: mobile overflow`);
    await page.setViewportSize(viewport);
  };

  try {
    await page.getByRole('group', { name: 'Portal' }).getByRole('link', { name: 'Developer' }).click();
    await page.locator('#sidebar').getByRole('link', { name: 'AI models', exact: true }).click();
    await connections.filter({ hasText: '$12.40 of $50.00 this month' }).getByText('Ready').waitFor();
    assert.equal(await models.count(), 5);
    await look('page');

    // A key that is refused, then the right one.
    await page.getByRole('button', { name: 'Connect AI' }).click();
    await look('choose');
    await dialog.getByRole('button', { name: /^Google Gemini/ }).click();
    await dialog.getByLabel('2. Paste the key').fill('AIza-wrong-key');
    await look('key');
    await button('Check and connect').click();
    await dialog.getByRole('heading', { name: 'Google Gemini did not accept the key' }).waitFor();
    await dialog.getByText('Nothing was stored.').waitFor();
    await look('refused');
    await button('Back').click();
    await dialog.getByLabel('Paste a key').fill('AIza-0123456789');
    await dialog.getByText('This key is from Google Gemini').waitFor();
    await button('Check and connect').click();
    await dialog.getByRole('heading', { name: 'Choose your models' }).waitFor();
    await look('models');
    await dialog.getByLabel('Answer with this one first').selectOption({ label: 'Gemini 3.8 Flash' });
    await button('Finish').click();
    await dialog.getByText('1 model is ready in the Assistant. It stops at $50 each month.').waitFor();

    // One of many, chosen while a search hides the others.
    await button('Connect another').click();
    await dialog.getByRole('button', { name: /^OpenRouter/ }).click();
    await dialog.getByLabel('2. Paste the key').fill('sk-or-0123456789');
    await button('Check and connect').click();
    await dialog.getByLabel('Find a model').fill('company 57');
    await dialog.getByRole('checkbox', { name: /Company 57/ }).check();
    await button('Finish').click();
    await dialog.getByText('4 models are ready in the Assistant.').waitFor();

    await button('Connect another').click();
    await dialog.getByRole('button', { name: /^Another platform/ }).click();
    await dialog.getByLabel('Name').fill('Office server');
    await dialog.getByLabel('Address').fill('https://ai.example.com');
    await look('custom');
    await button('Check and connect').click();
    await dialog.getByText('Price not known. Add it later in Edit prices.').first().waitFor();
    await button('Finish').click();
    await dialog.getByRole('button', { name: 'Close' }).click();
    await connections.nth(5).waitFor();

    // The prices nobody knew, and which model answers first.
    await page.getByRole('button', { name: 'Edit prices' }).click();
    const typed = page.getByTestId('edit-prices').getByRole('group', { name: 'mistral-small, Office server' });
    await typed.getByLabel('You send').fill('0,15');
    await typed.getByLabel('It writes').fill('$0.6');
    await look('prices');
    await page.getByTestId('edit-prices').getByRole('button', { name: 'Save' }).click();
    const small = models.filter({ hasText: 'mistral-small' });
    await small.getByText('$0.15', { exact: true }).waitFor();
    await small.getByText('$0.60', { exact: true }).waitFor();
    await page.getByLabel('Answers first').selectOption({ label: 'mistral-small, Office server' });
    await small.getByText('Default').waitFor();
    assert.ok(await small.getByRole('checkbox').isDisabled());
    await models.filter({ hasText: 'Claude Haiku 5.5' }).getByRole('checkbox').uncheck();
    await models.filter({ hasText: 'Claude Haiku 5.5' }).waitFor({ state: 'detached' });
    await page.getByRole('button', { name: /^Show all \d+ models/ }).click();
    await page.getByLabel('Find a model').fill('fable');
    await models.filter({ hasText: 'Claude Fable 5.2' }).getByRole('cell', { name: '$40.00' }).waitFor();

    // A new key, a limit, a role, and goodbye.
    await page.getByRole('button', { name: 'Replace key for OpenAI' }).click();
    await manage.getByLabel('New key').fill('sk-proj-0123456789');
    await manage.getByLabel(/^Stop at this amount/).fill('');
    await manage.getByRole('button', { name: 'Save' }).click();
    const openai = connections.filter({ hasText: 'OpenAI' });
    await openai.getByText('Key ends in 6789.').waitFor();
    await openai.getByText('$3.10 this month').waitFor();
    await page.getByRole('button', { name: 'Manage Claude' }).click();
    await manage.getByLabel('Who can use it').selectOption('owner');
    await look('manage');
    await manage.getByRole('button', { name: 'Check now' }).click();
    await page.getByText('Claude answers').waitFor();
    await manage.getByRole('button', { name: 'Save' }).click();
    await connections.filter({ hasText: 'Claude' }).getByText(/Only the person who connected it/).waitFor();
    for (let left = await connections.count(); left > 0; left -= 1) {
      await connections.first().getByRole('button').click();
      await manage.getByRole('button', { name: 'Disconnect' }).click();
      await page.getByTestId('confirm-dialog-confirm').click();
      await manage.waitFor({ state: 'detached' });
      await page.waitForFunction((n) => document.querySelectorAll('[data-testid=ai-connections] > li').length === n, left - 1);
    }
    await page.getByTestId('ai-empty').waitFor();
    await page.getByRole('heading', { name: 'Ollama is running on this server' }).waitFor();
    await look('empty');
    await page.getByRole('button', { name: 'Use Ollama' }).click();
    await button('Finish').click();
    await button('Close').click();
    await connections.getByText('No charge').waitFor();
  } finally {
    await page.setViewportSize(viewport);
    await theme.selectOption(original);
  }
}
