import assert from 'node:assert/strict';
export async function websiteFlow(page, shot) {
  const btn = (name) => page.getByRole('button', { name, exact: true });
  const click = (name) => btn(name).first().click();
  await click('Preview setup');
  await click('Create website collection');
  await click('Open storyboard');
  await btn('Open Home').waitFor();
  const dismiss = btn('Dismiss');
  if (await dismiss.first().isVisible()) await dismiss.first().click();
  await shot('pbBoard');
  await btn('Connect from Article').dragTo(btn('Open Newsletter'));
  await page.getByLabel('Button or action').fill('Join newsletter');
  await click('Add connection');
  await click('Open Home');
  await click('Phone');
  await page.getByRole('button', { name: 'Desktop', exact: true }).click();
  await page.getByText('Loading stories…').waitFor({ state: 'hidden' });
  await shot('pbEditor');
  await page.getByRole('textbox', { name: 'Heading 1' }).fill('Spring in Kyoto');
  await click('Move section 2 up');
  await click('Undo');
  await click('← Map');
  await click('▷ Test flow');
  for (const label of ['Explore guides', 'Read article', 'Join newsletter', 'Continue']) await click(label + ' →');
  await page.getByRole('heading', { name: 'Thank you', exact: true }).waitFor();
  await click('Exit preview');
  await click('Save draft');
  await click('Review');
  await click('Publish website');
  await page.getByRole('link', { name: 'Public site' }).waitFor();
  await click('Back to websites');
  await page
    .getByRole('button', { name: /My website/ })
    .first()
    .click();
  await click('Open Home');
  assert.equal(await page.getByRole('textbox', { name: 'Heading 1' }).innerText(), 'Spring in Kyoto');
  await page.getByRole('textbox', { name: 'Heading 1' }).fill('Changed draft');
  await click('Save draft');
  await click('Review');
  await page.getByRole('dialog').getByText('Changed draft', { exact: true }).waitFor();
  await page.getByRole('dialog').getByText('Spring in Kyoto', { exact: true }).waitFor();
  await page.keyboard.press('Escape');
  await click('Back to websites');
  await page.getByRole('link', { name: /Contentera/ }).click();
  await page.getByRole('group', { name: 'Portal' }).waitFor();
}
