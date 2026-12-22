import assert from 'node:assert/strict';
import { checkAccessibility } from './browser-checks.mjs';

// Use only the local Rust example or the in-memory mock, never a live platform.
export async function omniFlow(page, shot, mastodon = 'http://127.0.0.1:9999') {
  assert.match(mastodon, /^http:\/\/127\.0\.0\.1:\d+$/);
  const button = name => page.getByRole('button', { name, exact: true });
  const confirm = () => page.getByTestId('confirm-dialog-confirm').click();
  const detail = page.getByTestId('post-detail');
  const deliveries = page.getByTestId('delivery');
  const theme = page.getByTestId('theme-toggle');
  const original = await theme.inputValue();
  const viewport = page.viewportSize();
  await page.getByRole('link', { name: 'Omni', exact: true }).click();
  await page.waitForURL('**/omni');
  async function check(name) {
    for (const mode of ['light', 'dark']) {
      await theme.selectOption(mode);
      await shot(name + '-' + mode);
      await checkAccessibility(page);
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await shot(name + '-mobile');
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), name + ' overflow');
    await page.setViewportSize(viewport);
  }
  try {
    await button('Channels').click();
    for (const [kind, field, value, token] of [
      ['telegram','Chat ID','-1001234','123456:mock-bot-token'],
      ['facebook','Page ID','1122334455','mock-page-token'],
      ['mastodon','Instance URL',mastodon,'mock-mastodon-token']
    ]) {
      await page.getByRole('combobox', { name: 'Platform' }).selectOption(kind);
      await page.getByLabel('Channel name').fill('Test ' + kind);
      await page.getByLabel(field).fill(value);
      await page.getByLabel('Access token').fill(token);
      await button('Connect channel').click();
      await page.getByText('Test ' + kind, { exact: true }).waitFor();
      assert.equal(await page.getByLabel('Access token').inputValue(), '');
    }
    await button('Validate').first().click();
    await page.getByText('Credentials validated.').waitFor();
    await check('channels');
    await button('Compose').click();
    for (const kind of ['telegram','facebook','mastodon']) await page.getByRole('checkbox', { name: 'Test '+kind }).check();
    await page.getByLabel('Message', { exact: true }).fill('Local launch');
    await page.getByLabel('Schedule in local time').fill(new Date(Date.now()+7*86400000).toISOString().slice(0,16));
    await check('compose');
    await button('Ask for approval').click();
    await detail.getByText('pending approval', { exact: true }).waitFor();
    await button('Approvals').click();
    await page.getByRole('button', { name: /Local launch/ }).click();
    await page.getByLabel('Review note').fill('Checked locally');
    await button('Approve').click();
    await confirm();
    await deliveries.nth(2).waitFor();
    assert.equal(await deliveries.getByText('queued', { exact: true }).count(), 3);
    await page.getByLabel('Delivery time').fill('');
    await button('Reschedule').click();
    await confirm();
    await detail.getByText('No scheduled delay').waitFor();
    const sent = deliveries.getByText('sent', { exact: true });
    for (let i = 0; i < 20 && await sent.count() < 3; i++) {
      await page.waitForTimeout(400);
      await button('Refresh results').click();
    }
    assert.equal(await sent.count(), 3);
    await deliveries.first().getByRole('button', { name: /Attempts/ }).click();
    await deliveries.first().getByText(/#1 ·/).waitFor();
    await check('deliveries');
    await button('Unpublish').first().click();
    await confirm();
    await deliveries.getByText('unpublished', { exact: true }).waitFor();
    if (process.env.REAL_OMNI_MASTODON) {
      // Simulate a lost receipt after the real round trip. Never resend to a platform.
      let retry;
      const intercept = async route => {
        const request = route.request();
        if (request.url().endsWith('/retry')) {
          retry = request.postDataJSON();
          return route.fulfill({ json: { data: {} } });
        }
        if (request.method() !== 'GET' || !/\/posts\/[a-f0-9-]+$/.test(request.url())) return route.continue();
        const response = await route.fetch();
        const json = await response.json();
        if (json.data) Object.assign(json.data.deliveries[1], { state: 'failed', ambiguous: true, last_error_class: 'outcome_unknown' });
        return route.fulfill({ response, json });
      };
      await page.route('**/omni/**', intercept);
      try {
        await button('Refresh results').click();
        await button('Retry').click();
        await page.getByText(/may already have published/).waitFor();
        await page.keyboard.press('Escape');
        assert.equal(retry, undefined);
        await button('Retry').click();
        await confirm();
        await page.getByText('Action completed.').waitFor();
        assert.deepEqual(retry, { allow_duplicate: true });
        await button('Retry').waitFor();
      } finally {
        await page.unroute('**/omni/**', intercept);
      }
    }
    await page.getByRole('link', {name:'Schedule',exact:true}).click();
    await page.getByRole('heading', {name:'Approved posts'}).waitFor();
    await button('Analytics').click();
    await page.getByTestId('click-total').waitFor();
    assert.equal(await page.getByTestId('click-total').innerText(),'0');
    await page.getByRole('heading', { name: 'Posts by status' }).waitFor();
    await page.getByRole('heading', { name: 'Posts by destination' }).waitFor();
    await checkAccessibility(page);
  } finally {
    await page.setViewportSize(viewport);
    await theme.selectOption(original);
  }
}
