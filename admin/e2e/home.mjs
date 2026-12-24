import assert from 'node:assert/strict';
import { checkAccessibility } from './browser-checks.mjs';

/**
 * C11 User Home: the landing page with the AI chatbox (mock mode).
 *
 * Runs as the editor, whose agent is the demo agent. A prompt typed on Home is sent by the Assistant,
 * the conversation shows up under "Recent conversations" and reopens from there, and signing out
 * leaves nothing of it for the next person on the same browser.
 */
export async function homeFlow(page, shot) {
  const nav = (name) => page.locator('nav[aria-label=Main]').getByRole('link', { name, exact: true });
  const theme = page.getByTestId('theme-toggle');
  const original = await theme.inputValue();
  const prompt = 'Add a text field called subtitle to articles';

  /** Every screen passes axe in both themes. */
  async function axeInBothThemes(name) {
    for (const mode of ['light', 'dark']) {
      await theme.selectOption(mode);
      await shot(name + '-' + mode);
      await checkAccessibility(page);
    }
    await theme.selectOption(original);
  }

  await nav('Home').click();
  await page.waitForURL(/\/home$/);
  await page.getByTestId('home-greeting').waitFor();
  assert.match(await page.getByTestId('home-greeting').innerText(), /What should we do today\?$/);
  assert.equal(await page.getByTestId('home-suggestions').getByRole('button').count(), 2, 'suggestion chips');
  await page.getByTestId('recent-empty').waitFor();
  await page.waitForFunction(() =>
    !!document.querySelector('[data-testid=needs-empty], [data-testid=needs-list], [data-testid=needs-error]'));
  await axeInBothThemes('12-home');

  // A prompt typed on Home is handed to the Assistant, which sends it.
  await page.getByTestId('home-ask').fill(prompt);
  await page.getByTestId('home-send').click();
  await page.waitForURL(/\/agent$/);
  // No agent token yet: the prompt waits in the box until one is added.
  await page.getByTestId('agent-token').waitFor();
  assert.equal(await page.getByTestId('agent-message').inputValue(), prompt, 'the prompt waits in the box');
  await page.getByTestId('use-demo-token').click();
  assert.equal(await page.getByTestId('agent-message').inputValue(), prompt, 'adding the token keeps the prompt');
  await page.getByTestId('send').click();
  await page.getByTestId('start-plan').click();
  await page.getByTestId('proposal').waitFor();
  await page.getByTestId('agent-reply').filter({ hasText: /proposed adding the field "subtitle"/ }).waitFor();

  // Back on Home the conversation is listed and can be reopened.
  await nav('Home').click();
  await page.waitForURL(/\/home$/);
  const recent = page.getByTestId('recent-item');
  await recent.first().waitFor();
  assert.equal(await recent.count(), 1, 'one conversation');
  assert.match(await recent.first().innerText(), /Add a text field called subtitle to articles/);
  // The editor's own agent proposed it, so somebody else has to approve it.
  await page.getByTestId('needs-empty').waitFor();
  await shot('13-home-after');
  await checkAccessibility(page);

  await recent.first().click();
  await page.waitForURL(/\/agent\?conversation=/);
  await page.getByTestId('msg-me').first().waitFor();
  assert.match(await page.getByTestId('msg-me').first().innerText(), /Add a text field called subtitle to articles/);
  await page.getByTestId('msg-agent').first().waitFor();
  await page.getByTestId('proposal').waitFor();
  await checkAccessibility(page);

  // Conversations belong to the person who held them: signing out leaves none behind.
  await nav('Home').click();
  await page.waitForURL(/\/home$/);
  await page.getByTestId('sign-out').click();
  await page.waitForURL(/\/login/);
  assert.equal(
    await page.evaluate(() => localStorage.getItem('contentera.agent-conversations')),
    null,
    'conversations are cleared on sign out'
  );
  await page.getByLabel('Email').fill('admin@example.com');
  await page.getByLabel('Password').fill('contentera-admin');
  await page.getByTestId('login-submit').click();
  await page.waitForURL(/\/home$/);
  await page.getByTestId('recent-empty').waitFor();
  // What the editor's agent proposed now waits for the administrator.
  await page.getByTestId('reviews-waiting').waitFor();
  await page.getByTestId('needs-item').first().waitFor();
  assert.match(await page.getByTestId('needs-list').innerText(), /Add field "subtitle" to "articles"/);
  await axeInBothThemes('14-home-as-admin');
}
