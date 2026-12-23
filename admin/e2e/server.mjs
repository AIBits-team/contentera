import assert from 'node:assert/strict';
import { checkAccessibility } from './browser-checks.mjs';

/** Answers the server actions of the website service, for the stand-in in website.mjs. */
export function serverStandIn(status, action, options) {
  if (action === 'server-add') {
    const target = {
      name: 'server-one',
      provider: 'remote',
      domain: options.domain,
      aliases: ['example.com'],
      server: options.server,
      connected: false,
      revision: 'one',
      live: null,
      events: []
    };
    status.targets = [target];
    return { ...status, added: target.name };
  }
  if (action === 'server-check') {
    status.targets = status.targets.map((t) => ({ ...t, connected: true }));
    return { ...status, astray: ['example.com'] };
  }
  if (action === 'server-remove') status.targets = [];
  return status;
}

/** Connects a server in the Publish view, chooses it, then removes it again. */
export async function serverFlow(page, shot) {
  const click = (name) => page.getByRole('button', { name, exact: true }).first().click();
  const dialog = page.getByRole('dialog');
  await click('Connect');
  await dialog.getByRole('radio', { name: /^Your own server/ }).check();
  await click('Connect server');
  await dialog.getByLabel('Web address').fill('https://www.example.com/');
  assert.equal(await dialog.getByLabel('Server address').inputValue(), 'deploy.example.com');
  await click('Continue');
  await dialog.getByRole('cell', { name: 'deploy.example.com' }).waitFor();
  await checkAccessibility(page);
  await shot('pbServer');
  // The setup can wait: it is offered again from the list of places.
  await click('Back');
  await click('Continue setup');
  await click('Check connection');
  await dialog.getByText('to this server yet').waitFor();
  await checkAccessibility(page);
  await click('Use this address');
  const where = page.getByRole('region', { name: 'Where it goes' });
  await where.getByText('www.example.com').waitFor();
  await click('Change');
  await click('Server settings');
  await click('Remove this connection');
  await click('Remove connection');
  await click('Use this computer');
  await where.getByText('This computer').waitFor();
}
