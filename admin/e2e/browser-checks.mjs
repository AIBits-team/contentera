import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';

const axe = readFileSync(createRequire(import.meta.url).resolve('axe-core/axe.min.js'), 'utf8');

/** `within` checks only one part of the page. */
export async function checkAccessibility(page, _label, options = {}, within = '') {
  if (!await page.evaluate(() => !!window.axe)) await page.evaluate(axe); // a script tag is refused by the app's policy
  const violations = await page.evaluate(async ([options, within]) =>
    (await window.axe.run(within ? { include: [within] } : document, options)).violations.map(v =>
      v.id + ' (' + v.impact + ') ' + v.nodes.map(node => node.target.join(' ')).join(', ')), [options, within]);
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

/** The display name the server generates for a collection: `customer_orders` is "Customer orders". */
export const shownAs = (name) => (name.charAt(0).toUpperCase() + name.slice(1)).replaceAll('_', ' ');
