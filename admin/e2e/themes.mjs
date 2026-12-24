// Themes with their own code: install one, use it, edit a section, publish, and go back.
// The website service is a stand-in, but the theme is really checked, compiled and drawn.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { checkAccessibility } from './browser-checks.mjs';
import { unzipSync, zipSync } from '../build-render/compiler.js';
import { websiteService } from './website.mjs';

async function themeService(page) {
  const dir = await mkdtemp(join(tmpdir(), 'theme-studio-'));
  process.env.THEMES_SOCKET = join(dir, 'builder.sock');
  const [{ builder }, { Themes }] = [await import('../render/themes/server.mjs'), await import('../render/themed.mjs')];
  if (!builder.listening) await once(builder, 'listening');
  const themes = new Themes(dir);
  await themes.init();
  const sample = await readFile(new URL('../build-render/field-notes.zip', import.meta.url));
  const say = { stop: undefined, used: [], broken: undefined };
  const answers = {
    themes: () => ({ themes: themes.list(), sample: !themes.list().length }),
    'theme-check': (o) => themes.check(o.sample ? sample : Buffer.from(o.zip, 'base64')),
    'theme-install': async (o) => ({ theme: await themes.install(o.token) }),
    'theme-remove': async (o) => {
      if (!say.used.length) await themes.remove(o);
      return { used: say.used };
    },
    'theme-open': async (o) => {
      const { manifest, made, files, fonts } = await themes.ready(o);
      return { manifest, css: made.css, files, fonts };
    },
    'theme-draw': async (o) => {
      const pack = await themes.ready(o);
      return { html: await Promise.all(o.jobs.map((job) => themes.draw(pack, [job]).then(([h]) => h, (e) => ({ error: e.message })))) };
    }
  };
  const url = /:8083\//;
  const headers = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': '*' };
  await page.route(url, async (route) => {
    const action = new URL(route.request().url()).pathname.slice(1);
    if (route.request().method() === 'OPTIONS') return route.fallback();
    if (action === 'check' && say.stop)
      return route.fulfill({ status: 422, headers, json: { error: say.stop.title, details: { theme: say.stop } } });
    if (!answers[action]) return route.fallback();
    try {
      await route.fulfill({ headers, json: await answers[action](route.request().postDataJSON().options) });
    } catch (e) {
      await route.fulfill({ status: e.status ?? 500, headers, json: { error: e.message, details: e.details } });
    }
  });
  return {
    say,
    sample,
    stop: async () => {
      await page.unroute(url);
      builder.close();
      await rm(dir, { recursive: true, force: true });
    }
  };
}

export async function themesFlow(page, shot) {
  const stopWebsite = await websiteService(page);
  const service = await themeService(page);
  const btn = (name) => page.getByRole('button', { name, exact: true });
  const click = (name) => btn(name).first().click();
  const dialog = page.getByRole('dialog');
  const inside = (name) => dialog.getByRole('button', { name, exact: true });
  await btn('Preview setup').or(btn('Start manually')).first().waitFor();
  if (await btn('Preview setup').count()) {
    await click('Preview setup');
    await click('Create website collection');
  }
  await click('Start manually');
  await page.getByRole('radio', { name: 'Svelte' }).check();
  await click('Open storyboard');
  await btn('Open Home').waitFor();
  const dismiss = btn('Dismiss');
  if (await dismiss.first().isVisible()) await dismiss.first().click();
  await click('Editor');
  await click('Theme');
  const choice = page.getByRole('region', { name: 'Theme', exact: true });
  await choice.getByText('Made by Contentera').waitFor();
  await click('Change theme');
  await dialog.getByText('Install a theme to give this website another design.').waitFor();

  // A broken file tells the author where to look, and installs nothing.
  await inside('Install a theme').click();
  await shot('theme-install');
  await checkAccessibility(page);
  const files = unzipSync(service.sample);
  const hero = "<p>Hi</p>\n<style>\n  p { background: url('https://example.com/hero.jpg') }\n</style>";
  const broken = Buffer.from(zipSync({ ...files, 'sections/Hero.astro': new TextEncoder().encode(hero) }));
  await dialog.getByLabel('Theme file').setInputFiles({ name: 'broken.zip', mimeType: 'application/zip', buffer: broken });
  await dialog.getByText('The section Hero loads a file from another server').waitFor();
  await dialog.getByText('sections/Hero.astro, line 3').waitFor();
  await checkAccessibility(page);
  await shot('theme-broken');
  await inside('Choose another file').click();
  await inside('Try Field Notes').click();
  await dialog.getByText('Own design for 6 widgets').waitFor();
  await dialog.getByText('Itinerary and Field log, in your widget library').waitFor();
  await checkAccessibility(page);
  await shot('theme-ready');
  await inside('Install').click();
  await dialog.getByText('Field Notes is installed').waitFor();
  await inside('Done').click();

  // This website uses Svelte, so the change of the engine needs a yes.
  await dialog.getByRole('button', { name: /^Field Notes/ }).click();
  await dialog.getByText('Your words, pictures and pages stay.').waitFor();
  await checkAccessibility(page);
  await shot('theme-choose');
  await inside('Use theme').click();
  await dialog.getByText('This website uses Svelte.').waitFor();
  await checkAccessibility(page);
  await shot('theme-switch');
  await inside('Switch and use theme').click();
  await dialog.waitFor({ state: 'detached' });
  await choice.getByText('Version 1.0.0, by Contentera').waitFor();
  const canvas = page.locator('.canvas');
  const checkEditor = async () => {
    for (const part of ['.canvas .site', '.inspector']) await checkAccessibility(page, 'editor', {}, part);
  };
  const title = canvas.locator('h1.big');
  await title.waitFor();
  await page.waitForFunction(() => [...document.fonts].some((f) => f.family.includes('Newsreader') && f.status === 'loaded'));
  await shot('theme-editor');
  await checkEditor();

  // The fields of theme.json are controls, and the canvas draws again.
  await title.click();
  await click('Design selected widget');
  await page.getByText('Design from Field Notes').waitFor();
  await page.getByLabel('Small line above').fill('Field note 12');
  await page.getByLabel('Small line above').press('Tab');
  await canvas.getByText('Field note 12').waitFor();
  await btn('Left').click();
  await canvas.locator('.hero.left').waitFor();
  await checkEditor();
  await shot('theme-fields');

  // The extra sections are in the library.
  await click('Close toolbar');
  await page.locator('.tabs').getByRole('button', { name: 'Widgets' }).click();
  await page.getByRole('group', { name: 'Sections of Field Notes' }).getByRole('button', { name: 'Itinerary' }).click();
  await canvas.getByText('Tea by the river').waitFor();
  await page.getByRole('toolbar', { name: 'Itinerary tools' }).waitFor();
  await shot('theme-section');

  // Publishing stops at a section that the theme cannot draw, and Open shows it.
  await click('Save draft');
  await page.getByText('Draft saved').first().waitFor();
  const node = await page.evaluate(() => document.querySelector('.canvas section.active')?.id);
  service.say.stop = {
    name: 'Field Notes', version: '1.0.0', title: 'Field Notes could not draw 1 page', section: 'Itinerary',
    node, reason: 'One entry has no time.', pages: [{ id: 'home', name: 'Home' }]
  };
  await click('Publish');
  // The mock server has no articles. The fonts of the theme are not a problem.
  await click('Remove the widgets');
  await page.getByText('Field Notes could not draw 1 page').first().waitFor();
  await checkAccessibility(page);
  await shot('theme-stopped');
  service.say.stop = undefined;
  await page.getByRole('button', { name: 'Open Home' }).first().click();
  await canvas.waitFor();

  // Another theme keeps the sections that it cannot draw, but says so first.
  await page.locator('.tabs').getByRole('button', { name: 'Theme' }).click();
  await click('Change theme');
  await dialog.getByRole('button', { name: /^Standard/ }).click();
  await inside('Use theme').click();
  await dialog.getByText('1 section that only Field Notes can draw').waitFor();
  await checkAccessibility(page);
  await shot('theme-leave');
  await inside('Use theme').click();
  await choice.getByText('Made by Contentera').waitFor();
  await canvas.getByText('Only another theme can draw this section').waitFor();
  await click('Change theme');
  service.say.used = [{ id: 'a', name: 'Kyoto Walks', live: true }];
  await dialog.getByRole('button', { name: /^Field Notes/ }).click();
  await inside('Remove Field Notes 1.0.0 from Contentera').click();
  await dialog.getByText('1 website uses Field Notes 1.0.0').waitFor();
  await checkAccessibility(page);
  await shot('theme-used');
  service.say.used = [];
  await inside('Close').click();
  await inside('Remove Field Notes 1.0.0 from Contentera').click();
  await dialog.getByRole('button', { name: /^Field Notes/ }).waitFor({ state: 'detached' });
  await inside('Cancel').click();

  // Undo brings the theme back in one step. It is gone now, so the editor says that and keeps working.
  await click('Undo');
  await choice.getByText('Field Notes', { exact: true }).waitFor();
  assert.ok(await canvas.isVisible());
  await click('Redo');
  await service.stop();
  await stopWebsite();
  await click('Save draft');
  await page.getByText('Draft saved').first().waitFor();
  await btn('Back to websites').click();
}
