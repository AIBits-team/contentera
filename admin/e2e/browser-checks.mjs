import { createRequire } from 'node:module';

const axePath = createRequire(import.meta.url).resolve('axe-core/axe.min.js');

export async function checkAccessibility(page) {
  if (!await page.evaluate(() => !!window.axe)) await page.addScriptTag({ path: axePath });
  const violations = await page.evaluate(async () =>
    (await window.axe.run(document)).violations.map(v =>
      v.id + ' (' + v.impact + ') ' + v.nodes.map(node => node.target.join(' ')).join(', ')));
  if (violations.length) throw new Error('axe violations on ' + new URL(page.url()).pathname + '\n' + violations.join('\n'));
}

// Only *FAIL-*.png is published by CI. Avoid exposing disposable login and token values.
export async function failureShot(page, path) {
  if (!page || page.isClosed()) return;
  try {
    await page.screenshot({
      path, fullPage: true, timeout: 5000,
      mask: [page.locator('input[type=password], [data-testid*="secret"], [data-testid="agent-token"]')]
    });
  } catch (error) {
    console.warn('Could not capture failure screenshot:', error.message);
  }
}
