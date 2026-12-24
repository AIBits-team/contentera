/**
 * Opens every page template on every kind of screen in a real browser. Nothing may scroll sideways, hide
 * the first button, or stretch a line of text. Needs Chrome: set CHROME_PATH or install google-chrome.
 */
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { chromium } from 'playwright-core';
import { compile, pageTemplates, plan, templatePage } from '../build-render/compiler.js';
import { whole } from './testing.mjs';

const theme = {
  accent: '#25483e', paper: '#fcf8ef', ink: '#19372e', font: 'Georgia', look: 2,
  scale: 100, space: 24, radius: 14, width: 1280, shadow: 0
};
const pages = pageTemplates.map((t, i) => templatePage(t, t.name, i ? '/' + i : '/', i, 'Kyoto guide'));
for (const [i, page] of pages.entries())
  page.links = [1, 2, 3].map((n) => pages[(i + n) % pages.length]).map((p) => ({ label: p.name, to: p.id }));
const build = (extra = {}) =>
  Object.values(
    whole(compile(plan({ version: 13, theme: { ...theme, ...extra }, pages }), { images: {}, stories: [], tables: {} }, 'r.mjs'))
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
      const [html] = Object.values(whole(compile(document, { images: {}, stories: [], tables: {} }, 'r.mjs')));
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

test('a visitor can fill in a form, correct it and send it', async () => {
  const script = await readFile(new URL('../build-render/site.js', import.meta.url), 'utf8');
  const site = structuredClone({ version: 13, theme, pages });
  const questions = [
    { id: 'name', label: 'Name', kind: 'short', required: true },
    { id: 'email', label: 'Email', kind: 'email', required: true },
    { id: 'tour', label: 'Tour', kind: 'choice', choices: ['Morning', 'Evening'] },
    { id: 'day', label: 'Day', kind: 'date' },
    { id: 'message', label: 'Message', kind: 'long' }
  ];
  const last = site.pages[0].blocks.findIndex((b) => b.kind === 'Text' || b.kind === 'FAQ');
  const at = last < 0 ? 1 : last;
  Object.assign(site.pages[0].blocks[at], {
    kind: 'Contact',
    nodeId: 'contact',
    heading: 'Write to us',
    buttons: undefined,
    settings: { success: 'We answer soon.', questions }
  });
  const html = whole(compile(plan(site), { images: {}, stories: [], tables: {}, forms: { site: 'walks' } }, 'r.mjs', {}, 'site.js'))['/'];
  const page = await browser.newPage({ viewport: { width: 390, height: 844 }, reducedMotion: 'reduce' });
  page.setDefaultTimeout(8000);
  const sent = [];
  let status = 500;
  await page.route('http://site.test/**', (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === '/') return route.fulfill({ contentType: 'text/html', body: html });
    if (path === '/site.js') return route.fulfill({ contentType: 'text/javascript', body: script });
    if (path !== '/_forms/walks/contact') return route.fulfill({ status: 404 });
    sent.push(route.request().postDataJSON());
    return route.fulfill({ status, json: status === 422 ? { wrong: { email: 'email' } } : {} });
  });
  try {
    await page.goto('http://site.test/');
    const form = page.locator('[data-form]');
    const field = (name) => form.getByLabel(name, { exact: false });
    const send = () => form.getByRole('button').click();
    assert.ok((await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)) <= 0, 'the form fits a phone');
    assert.ok((await page.locator('[data-trap]').evaluate((e) => e.closest('div').getBoundingClientRect().width)) <= 1);
    await send();
    assert.equal(await field('Name').evaluate((e) => e === document.activeElement), true);
    assert.equal(await form.getByText('Answer this question.').count(), 2);
    await field('Name').fill('Mai');
    assert.equal(await form.getByText('Answer this question.').count(), 1);
    await field('Email').fill('mai@example');
    await form.getByText('Enter an email address, such as name@example.com.').waitFor();
    await field('Email').fill('mai@example.com');
    assert.equal(await form.locator('[aria-invalid]').count(), 0);
    await field('Tour').selectOption('Evening');
    await field('Message').fill('Hello');
    await send();
    await form.getByText('Your answers could not be sent.').waitFor();
    assert.equal(await field('Message').inputValue(), 'Hello');
    status = 422;
    await send();
    await form.locator('[aria-invalid]').waitFor();
    status = 200;
    await send();
    await page.getByText('We answer soon.').waitFor();
    assert.equal(await form.isVisible(), false);
    const { values, trap, after: waited } = sent.at(-1);
    assert.deepEqual(values, { name: 'Mai', email: 'mai@example.com', tour: 'Evening', day: '', message: 'Hello' });
    assert.ok(trap === '' && waited > 0);
  } finally {
    await page.close();
  }
});
