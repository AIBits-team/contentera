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
}
