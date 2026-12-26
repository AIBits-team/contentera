import assert from 'node:assert/strict';
import { checkAccessibility } from './browser-checks.mjs';

/**
 * The Assistant from a request to a result (mock mode, sample models): questions, a plan with its cost,
 * progress, an approval inside the chat, the real use, reactions, stopping, a phone and both themes.
 *
 * Runs as the administrator, who gets an agent of their own first, so that they may approve its changes.
 */
export async function assistantFlow(page, shot) {
  const main = page.locator('nav[aria-label=Main]');
  const test = (id) => page.getByTestId(id);
  const theme = test('theme-toggle');
  const original = await theme.inputValue();
  const view = page.viewportSize();
  async function look(name) {
    await shot(name);
    await checkAccessibility(page);
    const wide = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    assert.ok(wide <= 1, `${name} is ${wide}px too wide`);
  }
  const mood = (name) => page.locator(`[data-testid=working] [data-mood=${name}]`).waitFor();

  await page.getByRole('group', { name: 'Portal' }).getByRole('link', { name: 'Developer' }).click();
  await main.getByRole('link', { name: 'Agents' }).click();
  await test('new-agent').click();
  await page.getByLabel('Name').fill('Workshop helper');
  await test('agent-next').click();
  await test('agent-next').click();
  await test('save-agent').click();
  const row = test('agent-row').filter({ hasText: 'Workshop helper' });
  await row.getByRole('button', { name: 'Tokens of agent Workshop helper' }).click();
  await test('agent-tokens').getByLabel('Name').fill('chat');
  await test('issue-agent-token').click();
  const secret = await test('agent-token-secret').innerText();
  await page.getByRole('group', { name: 'Portal' }).getByRole('link', { name: 'User' }).click();
  await main.getByRole('link', { name: 'Assistant', exact: true }).click();
  await choose(page);
  await test('agent-token').fill(secret);
  await test('save-agent-token').click();
  await test('agent-token').waitFor({ state: 'detached' });
  assert.match(await test('composer-estimate').innerText(), /^About [\d,]+ tokens to read this, /);
  await look('15-assistant-start');

  // Questions: the keyboard is enough.
  await test('agent-message').fill('I want to show our workshops on the website');
  await page.keyboard.press('Enter');
  await test('questions').waitFor();
  await test('agent-reaction').waitFor();
  assert.equal(await page.evaluate(() => document.activeElement?.tagName), 'H2', 'the question has the focus');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Space');
  await page.getByRole('checkbox', { name: 'Price' }).check();
  await look('16-assistant-question');
  await test('question-next').click();
  await page.getByRole('radio', { name: /^No/ }).check();
  await page.getByRole('button', { name: 'Back' }).click();
  assert.ok(await page.getByRole('checkbox', { name: 'Price' }).isChecked(), 'going back keeps the answer');
  await test('question-next').click();
  await test('question-next').click();

  // The plan names every model with a range, and changes with an answer.
  await test('start-plan').waitFor();
  assert.match(await test('answers').innerText(), /Date and time, Price/);
  const estimate = await test('estimate').innerText();
  assert.match(estimate, /Claude Opus 5\.6[\s\S]*tokens[\s\S]*\$0\.\d\d to \$0\.\d\d/);
  assert.match(estimate, /In your plan/);
  assert.match(estimate, /No charge/);
  for (const mode of ['dark', 'light']) {
    await theme.selectOption(mode);
    await look(`17-assistant-plan-${mode}`);
  }
  await test('change-answers').click();
  await test('question-skip').click();
  await test('question-next').click();
  await test('start-plan').waitFor();
  assert.match(await test('answers').innerText(), /You decide/);

  // The work: stop, go on, approve in the chat.
  await test('start-plan').click();
  await mood('working');
  await test('stop').click();
  await test('paused').waitFor();
  await mood('stuck');
  await look('18-assistant-paused');
  await test('resume').click();
  await test('approve-here').waitFor();
  await mood('waiting');
  assert.match(await test('proposal').innerText(), /Create a new collection "workshops"/);
  await look('19-assistant-approval');
  await test('approve-here').click();
  await test('plan-used').waitFor();
  await page.getByText('Done: the collection "workshops" is ready').waitFor();
  assert.match(await test('plan-progress').innerText(), /4 of 4 done/);
  assert.match(await test('plan-used').innerText(), /Used [\d,]+ tokens\. The estimate was [\d,]+ to [\d,]+\./);
  assert.equal(await test('open-result').getAttribute('href'), '/content/workshops');

  // React to the reply.
  await test('react').last().click();
  await page.getByRole('button', { name: 'Celebrate' }).click();
  await page.getByRole('button', { name: /^Your reaction: Celebrate/ }).waitFor();
  await look('20-assistant-done');

  // A phone, in the dark.
  await theme.selectOption('dark');
  await page.setViewportSize({ width: 390, height: 844 });
  await look('21-assistant-phone');
  assert.ok(await test('agent-message').isVisible(), 'the message box is on the phone');
  await page.setViewportSize(view);
  await theme.selectOption(original);

  // Take it back.
  await test('undo-all').click();
  await test('confirm-dialog-confirm').click();
  await test('undo-all').waitFor({ state: 'detached' });

  await page.getByRole('button', { name: 'New conversation' }).click();
  await test('chat-start').waitFor();

  // The agent service instead of a model: the same cards, without a model to choose. The conversation stays with it.
  const choice = page.getByLabel('Answer with');
  await choice.selectOption({ label: 'Contentera agent' });
  await test('agent-message').fill('Are my pages fine?');
  await page.keyboard.press('Enter');
  await test('start-plan').waitFor();
  assert.equal(await test('estimate').count(), 0);
  await look('22-assistant-service-plan');
  await test('start-plan').click();
  await page.getByText('Your pages are fine.').waitFor();
  assert.match(await test('plan-progress').innerText(), /2 of 2 done/);
  assert.match(await test('composer-estimate').innerText(), /^5,160 tokens used so far/);
  assert.ok(await choice.locator('option', { hasText: 'Claude Opus 5.6' }).isDisabled(), 'a begun conversation stays with the service');
  await look('23-assistant-service-done');
  await page.getByRole('button', { name: 'New conversation' }).click();
  await test('chat-start').waitFor();
  await designFlow(page, look);
}

/** The agent of this test, among those of the administrator. */
async function choose(page) {
  await page.getByTestId('agent-menu').waitFor();
  if (await page.getByTestId('agent-name').innerText() === 'Workshop helper') return;
  await page.getByTestId('agent-menu').click();
  await page.getByTestId('agent-select').selectOption({ label: 'Workshop helper' });
  await page.keyboard.press('Escape');
}

/** The website designer: pictures of the directions, the proposed pages, and a correction by pointing at a part. */
async function designFlow(page, look) {
  const test = (id) => page.getByTestId(id);
  const view = page.viewportSize();
  const main = page.locator('nav[aria-label=Main]');
  await main.getByRole('link', { name: 'Website Studio' }).click();
  for (const name of ['Preview setup', 'Create website collection', 'Start manually', 'Open storyboard', 'Save draft'])
    await page.getByRole('button', { name, exact: true }).first().click();
  await page.getByText('Draft saved').first().waitFor();
  await page.getByRole('button', { name: 'Back to websites', exact: true }).click();
  await page.getByRole('link', { name: /Contentera/ }).click();
  await main.getByRole('link', { name: 'Assistant', exact: true }).click();
  await choose(page);
  const ask = async () => {
    await page.getByLabel('Answer with').selectOption({ label: 'Contentera agent' });
    await test('agent-message').fill('Make a new home page for first-time visitors');
    await page.keyboard.press('Enter');
    await test('questions').waitFor();
  };
  await ask();
  await test('first-screen').nth(2).waitFor();
  assert.equal(await test('website-preview').count(), 0, 'a large picture comes with a choice');
  await page.getByRole('radio', { name: /^Bold/ }).check();
  await test('website-preview').waitFor();
  await look('24-assistant-directions');
  await test('question-next').click();
  await test('start-plan').click();

  // The proposal shows the changed page. Its links do nothing.
  await test('website-changes').waitFor();
  assert.match(await test('website-changes').innerText(), /Changed: content\./);
  const stage = test('preview-stage');
  const opening = stage.locator('[data-node]', { hasText: 'New here? Start with one walk.' }).first();
  await opening.waitFor();
  await look('25-assistant-website');
  await page.getByRole('button', { name: 'Now', exact: true }).click();
  assert.equal(await stage.getByText('New here? Start with one walk.').count(), 0, 'the website as it is now');
  await page.getByRole('button', { name: 'Proposed', exact: true }).click();

  // Point at the opening on a phone screen, and choose another part from the list.
  await page.getByRole('button', { name: 'Phone', exact: true }).click();
  await stage.scrollIntoViewIfNeeded();
  const [box, frame] = [await opening.boundingBox(), await stage.boundingBox()];
  await page.mouse.click(box.x + box.width / 2, Math.max(box.y, frame.y) + 20);
  const message = test('agent-message');
  await message.waitFor();
  assert.match(await message.inputValue(), /\(\/\), part \d+, \w[\w ]* "New here\? Start with one walk\.": $/);
  await page.keyboard.type('Use a photo.');
  await test('preview-part').selectOption({ index: 1 });
  await test('change-part').click();
  await page.keyboard.type('Leave this out.');
  await look('26-assistant-correction');
  const note = await message.inputValue();
  assert.equal(note.split('\n').length, 2, note);
  await page.keyboard.press('Enter');
  await page.getByText('I understood this:').waitFor();
  assert.ok((await test('log').innerText()).includes(note), 'the agent gets every correction');
  assert.equal(await test('website-preview').count(), 0, 'a refused proposal shows no pages');
  await page.getByRole('button', { name: 'New conversation' }).click();

  // On a phone, without pointing. Then it is approved.
  await page.setViewportSize({ width: 390, height: 844 });
  await ask();
  await test('question-skip').click();
  await test('start-plan').click();
  await test('website-preview').waitFor();
  await look('27-assistant-website-phone');
  await page.setViewportSize(view);
  await test('approve-here').click();
  await page.getByText('The new home page is saved as a draft.').waitFor();
  assert.equal(await test('open-result').getAttribute('href'), '/website');
  await page.getByRole('button', { name: 'New conversation' }).click();
  await test('chat-start').waitFor();
}
