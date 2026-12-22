import assert from 'node:assert/strict';
import { checkAccessibility } from './browser-checks.mjs';

/** The Secrets page asks for the password when the sign-in is too old. The vault itself is stubbed. */
export async function secretsFlow(page, shot, password) {
  const seen = [];
  let granted = true;
  let stale;
  await page.route('**/_management/secrets', async (route) => {
    const token = route.request().headers().authorization;
    stale ??= token;
    seen.push(token);
    await route.fulfill(token !== stale && granted
      ? { json: [{ path: 'integrations/mail', revision: 1, enabled: true, editable: true, bindable: true }] }
      : { status: 403, json: null });
  });
  try {
    await page.getByRole('link', { name: 'Secrets', exact: true }).click();
    const field = page.getByLabel(/^Password for/);
    const open = page.getByRole('button', { name: 'Open secrets' });
    await field.waitFor();
    await checkAccessibility(page);
    await shot('secrets-locked');

    await field.fill('not the password');
    await open.click();
    await page.getByText('Wrong password.').waitFor();
    assert.equal(seen.length, 1, 'a wrong password must not reach the vault');

    await field.fill(password);
    await open.click();
    await page.getByText('integrations/mail', { exact: true }).waitFor();
    assert.equal(await field.count(), 0);
    await shot('secrets-open');

    // Refused right after the password was confirmed: the account has no grant.
    granted = false;
    await page.getByRole('button', { name: 'Refresh', exact: true }).click();
    await page.getByText(/does not have access/).waitFor();
    assert.equal(await field.count(), 0);
  } finally {
    await page.unroute('**/_management/secrets');
  }
}
