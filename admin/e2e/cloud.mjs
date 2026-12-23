import assert from 'node:assert/strict';
import { checkAccessibility } from './browser-checks.mjs';

const free = 'my-website-4x2.pages.dev';

/** Answers the hosting account actions of the website service, for the stand-in in website.mjs. */
export function cloudStandIn(status, action, options) {
  const change = (values) => {
    status.targets = status.targets.map((t) => ({ ...t, ...values }));
    return status;
  };
  const [target] = status.targets;
  if (action === 'cloud-accounts')
    return { accounts: [{ id: 'one', name: 'My account', projects: [{ name: 'shop', domain: 'shop.pages.dev' }] }] };
  if (action === 'cloud-add') {
    status.targets = [
      {
        name: 'cloud-one',
        provider: 'pages',
        domain: free,
        owner: options.owner,
        refused: false,
        revision: 'one',
        live: null,
        events: []
      }
    ];
    return { ...status, added: 'cloud-one' };
  }
  if (action === 'cloud-key') return change({ refused: false });
  if (action === 'cloud-address') {
    const { domain } = options;
    const records = [{ type: 'CNAME', name: domain, value: free }];
    return change({ address: domain && { domain, live: false, records } });
  }
  // The first check of an address comes too early, and later the key ends.
  if (action === 'cloud-check' && target.address)
    return change(target.checked ? { address: { ...target.address, live: true }, refused: true } : { checked: true });
  if (action === 'cloud-remove') status.targets = [];
  return status;
}

/** Connects Cloudflare Pages in the Publish view, adds an address, then removes it all again. */
export async function cloudFlow(page, shot) {
  const click = (name) => page.getByRole('button', { name, exact: true }).first().click();
  const dialog = page.getByRole('dialog');
  await click('Connect');
  await click('Connect Cloudflare');
  assert.match(await dialog.getByRole('link', { name: 'Open Cloudflare' }).getAttribute('href'), /permissionGroupKeys=/);
  await dialog.getByLabel('Key').fill('a-key-of-the-owner');
  await checkAccessibility(page);
  await shot('pbCloudKey');
  await dialog.getByRole('button', { name: 'Connect', exact: true }).click();
  await click('One I already have');
  await dialog.getByText('Publishing replaces what is on this website now.').waitFor();
  await click('New website');
  assert.equal(await dialog.getByLabel('Name').inputValue(), 'my-website');
  await dialog.getByText('https://my-website.pages.dev').waitFor();
  await checkAccessibility(page);
  await shot('pbCloudName');
  await click('Use this address');
  const where = page.getByRole('region', { name: 'Where it goes' });
  await where.getByText(free).waitFor();
  await click('Change');
  await click('Settings');
  await dialog.getByText('Works.').waitFor();
  await click('Add address');
  await dialog.getByLabel('Web address').fill('https://www.example.com/');
  await click('Continue');
  await dialog.getByRole('cell', { name: free }).waitFor();
  await checkAccessibility(page);
  await shot('pbCloudAddress');
  await page.waitForFunction(() => !document.querySelector('dialog [aria-busy="true"]'));
  for (const works = dialog.getByText('www.example.com works.'); !(await works.isVisible()); ) {
    await click('Check now');
    await page.waitForTimeout(200);
  }
  await page.keyboard.press('Escape');
  await where.getByText('www.example.com').waitFor();
  await click('Connect again');
  await dialog.getByLabel('Key').fill('the-second-key');
  await dialog.getByRole('button', { name: 'Connect', exact: true }).click();
  await dialog.getByText('Works.').waitFor();
  await checkAccessibility(page);
  await shot('pbCloudSettings');
  await click('Remove this connection');
  await click('Remove connection');
  await where.getByText('This computer').waitFor();
}
