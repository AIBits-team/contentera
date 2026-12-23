/**
 * Opens every page template on every kind of screen in a real browser. Nothing may scroll sideways, hide
 * the first button, or stretch a line of text. Needs Chrome: set CHROME_PATH or install google-chrome.
 */
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { compile, pageTemplates, plan, templatePage } from '../build-render/compiler.js';

const theme = {
  accent: '#25483e', paper: '#fcf8ef', ink: '#19372e', font: 'Georgia', look: 2,
  scale: 100, space: 24, radius: 14, width: 1280, shadow: 0
};
const pages = pageTemplates.map((t, i) => templatePage(t, t.name, i ? '/' + i : '/', i, 'Kyoto guide'));
for (const [i, page] of pages.entries())
  page.links = [1, 2, 3].map((n) => pages[(i + n) % pages.length]).map((p) => ({ label: p.name, to: p.id }));
const build = (extra = {}) =>
  Object.values(
    compile(plan({ version: 13, theme: { ...theme, ...extra }, pages }), { images: {}, stories: [], tables: {} }, 'r.mjs')
  );
const upright = [[320, 700], [360, 780], [390, 844], [600, 960], [768, 1024], [1024, 768], [1280, 800]];
const wide = [[1440, 900], [1600, 1000], [1920, 1080], [2560, 1440], [3440, 1440], [3840, 2160]];
const sideways = [[667, 375], [844, 390], [932, 430]];

let browser;
before(async () => {
  const executablePath = process.env.CHROME_PATH;
  browser = await chromium.launch(executablePath ? { executablePath } : { channel: 'chrome' });
});
after(() => browser?.close());

function look() {
  const site = document.querySelector('.site');
  const wraps = [...document.querySelectorAll('.band:not(.full) > .wrap')];
  const inner = (e) => e.clientWidth - 2 * parseFloat(getComputedStyle(e).paddingLeft);
  const lines = [...document.querySelectorAll('.site p, .site .copy')].map((e) => {
    const range = document.createRange();
    range.selectNodeContents(e);
    const rows = new Set([...range.getClientRects()].map((r) => Math.round(r.top))).size;
    return rows > 1 ? e.textContent.length / rows : 0;
  });
  const cut = [...site.querySelectorAll('*')].filter((e) => {
    // Strips, tables and menus that people swipe are wider on purpose.
    if (e.closest('svg, .carousel, .marquee, .scroll, .parts')) return false;
    const r = e.getBoundingClientRect();
    return r.width > 0 && (r.right > innerWidth + 1 || r.left < -1);
  });
  return {
    fills: site.clientWidth / innerWidth,
    overflow: document.documentElement.scrollWidth - innerWidth,
    cut: cut.map((e) => e.outerHTML.slice(0, 90)),
    line: Math.max(...lines),
    content: Math.round(Math.max(...wraps.map(inner))),
    button: document.querySelector('.hero .actions > *')?.getBoundingClientRect().bottom ?? 0
  };
}
async function visit(html, sizes, check) {
  const page = await browser.newPage({ reducedMotion: 'reduce' });
  await page.setContent(html);
  for (const [width, height] of sizes) {
    await page.setViewportSize({ width, height });
    check(await page.evaluate(look), width, height);
  }
  await page.close();
}

test('every template fits every screen', async () => {
  const docs = build();
  await Promise.all(
    docs.map((html, i) =>
      visit(html, [...upright, ...wide, ...sideways], (seen, width, height) => {
        const where = pageTemplates[i].name + ' at ' + width + 'x' + height;
        assert.equal(seen.fills, 1, where + ': the page reaches both edges');
        assert.ok(seen.overflow <= 0, where + ': no sideways scrolling');
        assert.deepEqual(seen.cut, [], where + ': nothing is cut off');
        assert.ok(seen.line <= 80, where + ': ' + seen.line + ' characters in a line');
        assert.ok(seen.button <= height, where + ': the first button is visible');
      })
    )
  );
});
test('content grows with wide windows, unless the owner chose a width', async () => {
  const at = { 1280: 1178, 1600: 1280, 1920: 1536, 2560: 1840, 3840: 1840 };
  const sizes = Object.keys(at).map((w) => [Number(w), 1000]);
  await visit(build()[0], sizes, (seen, w) => assert.ok(Math.abs(seen.content - at[w]) <= 1, w + ': ' + seen.content));
  for (const fixed of [{ grow: false }, { width: 960 }])
    await visit(build(fixed)[0], [[2560, 1000]], (seen) => assert.equal(seen.content, fixed.width ?? 1280));
  await visit(build({ width: 960, grow: true })[0], [[2560, 1000]], (seen) => assert.equal(seen.content, 1840));
});
test('a freeform row keeps its arrangement and never covers words', async () => {
  const at = (x, y, w, h, over) => ({ x, y, w, h, ...(over ? { over } : {}) });
  const free = {
    Desktop: [
      at(0, 500, 4500, 1900), at(0, 2600, 4200, 1050), at(0, 4000, 1600, 420), at(5000, 0, 5000, 4000),
      at(4500, 3250, 1200, 450, true), at(5000, 4200, 2400, 1750), at(7600, 4200, 2400, 1000)
    ]
  };
  const own = { ...free, Phone: free.Desktop.map((r, i) => at(i % 2 ? 5200 : 0, 4000 * Math.floor(i / 2), 4800, 3000)) };
  const words = ['Heading', 'Text', 'Button', 'Image', 'Badge', 'Image', 'Text'];
  const blocks = words.map((kind, i) => ({
    kind, heading: 'A quiet walk by the river ' + i, text: 'Start at the river gate and follow the water north.',
    color: '#ffffff', image: '',
    ...(kind === 'Button' ? { buttons: [{ label: 'Explore guides', kind: 'page', to: pages[1].id }] } : {})
  }));
  const row = (free) => ({ spans: [12], counts: [blocks.length], gap: 16, free });
  for (const look of [2, undefined])
    for (const [places, sizes] of [[free, [...upright, ...wide, ...sideways]], [own, upright]]) {
      const page = { ...pages[0], blocks, grids: [row(places)] };
      const document = plan({ version: 14, theme: { ...theme, look }, pages: [page, ...pages.slice(1)] });
      const [html] = Object.values(compile(document, { images: {}, stories: [], tables: {} }, 'r.mjs'));
      const tab = await browser.newPage({ reducedMotion: 'reduce' });
      await tab.setContent(html);
      for (const [width, height] of sizes) {
        await tab.setViewportSize({ width, height });
        const seen = await tab.evaluate(() => {
          const items = [...document.querySelectorAll('.free > .el')];
          const boxes = items.map((e) => e.getBoundingClientRect());
          return {
            overflow: document.documentElement.scrollWidth - innerWidth,
            stacked: boxes.every((b, i) => !i || b.top >= boxes[i - 1].bottom - 1),
            badge: !!document.querySelector('.el.fill > .guest'),
            clashes: boxes.flatMap((a, i) =>
              boxes.flatMap((b, j) =>
                i < j && a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1
                  ? [items[i].dataset.el + ' and ' + items[j].dataset.el]
                  : []
              )
            )
          };
        });
        const where = (look ? 'new' : 'first') + ' design at ' + width + 'x' + height;
        assert.ok(seen.overflow <= 0, where + ': no sideways scrolling');
        assert.deepEqual(seen.clashes, [], where + ': nothing covers something else');
        assert.equal(seen.stacked, width <= 560 && places === free, where + ': stacked only on phones');
        assert.ok(seen.badge, where + ': the badge stays on its picture');
      }
      await tab.close();
    }
});
