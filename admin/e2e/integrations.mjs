import { readFile } from 'node:fs/promises';
import assert from 'node:assert/strict';

export async function integrationFlow(page, mock = true) {
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();
  await page.getByLabel('Channel name').fill('Local receiver');
  await page.getByLabel('Endpoint URL').fill('http://127.0.0.1:5199/posts');
  const test = page.getByRole('button', { name: 'Test connection' });
  const token = page.getByLabel('Access token');
  const field = page.getByLabel('Destination field 1');
  await field.fill('content');
  assert(await test.isDisabled());
  await field.fill('article.title');
  await page.getByText('+ Add field').click();
  await page.getByLabel('Destination field 4').fill('category');
  await page.getByLabel('Source 4').selectOption('literal');
  await page.getByLabel('Fixed text').fill('internal-only');
  const preview = page.locator('pre');
  assert.match(await preview.innerText(), /"article"/);
  if (!mock) {
    await token.fill('wrong-test-token');
    await test.click();
    await page.getByRole('alert').waitFor();
  }
  await token.fill('fixture-token');
  assert.equal(await token.getAttribute('type'), 'password');
  assert(!(await preview.innerText()).includes('fixture-token'));
  await test.click();
  await page.getByText(mock ? 'Simulated connection succeeded.' : /Connection succeeded/).waitFor();
  await page.getByRole('button', { name: 'Save channel' }).click();
  await page.getByText(/Local receiver saved/).waitFor();
  if (!mock) await page.reload();
  await page.getByText('View mappings').click();
  assert.match(await preview.innerText(), /{{post.title}}/);
  assert(!(await page.content()).includes('fixture-token'));
  await test.click();
  await page.getByText(mock ? /Simulated check passed/ : /Connection verified/).waitFor();

  const downloading = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Export template' }).click();
  const file = await (await downloading).path();
  const json = await readFile(file, 'utf8');
  assert.doesNotMatch(json, /fixture-token|internal-only|127\.0\.0\.1|Local receiver|access_token/);
  const picker = page.locator('input[type=file]');
  await picker.setInputFiles({
    name: 'invalid.json', mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify({ ...JSON.parse(json), credentials: {} }))
  });
  await page.getByText(/Expected a Contentera/).waitFor();
  await picker.setInputFiles(file);
  await page.getByText(/Template loaded locally/).waitFor();
  assert.equal(await page.getByLabel('Endpoint URL').inputValue(), '');
  assert.equal(await page.getByLabel('Channel name').inputValue(), '');
  assert.equal(await token.inputValue(), '');
  assert.equal(await field.inputValue(), 'article.title');
  assert.equal(await page.getByLabel('Fixed text').inputValue(), '');
  assert.match(await preview.innerText(), /"article"/);
  await page.getByLabel('Channel name').fill('Imported receiver');
  await page.getByLabel('Endpoint URL').fill('http://127.0.0.1:5199/posts');
  await token.fill('fixture-token');
  assert(await page.getByLabel('Fixed text').evaluate((input) => input.validity.valueMissing));
  await page.getByLabel('Fixed text').fill('replacement');
  await page.getByRole('button', { name: 'Save channel' }).click();
  await page.getByText(/Imported receiver saved/).waitFor();
  const saved = page.locator('section').filter({ hasText: 'Imported receiver' });
  await saved.getByText('View mappings').click();
  assert.match(await saved.locator('pre').innerText(), /replacement/);
  assert.equal(await page.getByText('View mappings').count(), 2);
}
