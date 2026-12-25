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
  const read = (id) => readFile(new URL('../build-render/' + id + '.zip', import.meta.url));
  const samples = JSON.parse(await readFile(new URL('../build-render/samples.json', import.meta.url)));
  // The version before this one had no design for Call to action, and a setting that is gone now.
  const files = unzipSync(await read('field-notes'));
  const json = JSON.parse(new TextDecoder().decode(files['theme.json']));
  json.version = '1.0.0';
  delete json.changes;
  delete json.sections.Invitation;
  delete files['sections/Invitation.astro'];
  files['sections/Itinerary.astro'] = new TextEncoder().encode(new TextDecoder().decode(files['sections/Itinerary.astro']) + '\n<style>\n  h2 { letter-spacing: 0.01em }\n</style>\n');
  json.sections.Hero.fields.season = { type: 'text', label: 'Season' };
  files['theme.json'] = new TextEncoder().encode(JSON.stringify(json));
  const old = Buffer.from(zipSync(files));
  const say = { stop: undefined, used: [], broken: undefined };
  const answers = {
    themes: () => ({ themes: themes.list(), samples: samples.filter((s) => !themes.has(s)) }),
    'theme-check': async (o) => {
      const found = await themes.check(o.sample ? await read(o.sample) : Buffer.from(o.zip, 'base64'));
      return { ...found, used: found.versions.length ? say.used : [] };
    },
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
    old,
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
  const gallery = page.getByRole('dialog', { name: 'Themes', exact: true });
  await gallery.getByText('This is the look of your draft now.').waitFor();
  assert.ok(await inside('Use theme').isDisabled());
  // A ready-made look is tried on the page first, and the colors can stay.
  const preview = gallery.getByRole('region', { name: 'Preview of your page' });
  const paint = () => preview.locator('.site').first().evaluate((n) => getComputedStyle(n).getPropertyValue('--accent').trim());
  const mine = await paint();
  await inside('Indigo').click();
  assert.notEqual(await paint(), mine);
  await gallery.getByRole('checkbox', { name: /^Colors/ }).check();
  assert.equal(await paint(), mine);
  await gallery.getByRole('checkbox', { name: /^Colors/ }).uncheck();
  await checkAccessibility(page);
  await shot('theme-looks');
  await inside('Yours').click();

  // A broken file tells the author where to look, and installs nothing.
  await inside('Install a theme').click();
  await shot('theme-install');
  await checkAccessibility(page);
  const files = unzipSync(service.old);
  const hero = "<p>Hi</p>\n<style>\n  p { background: url('https://example.com/hero.jpg') }\n</style>";
  const broken = Buffer.from(zipSync({ ...files, 'sections/Hero.astro': new TextEncoder().encode(hero) }));
  await dialog.getByLabel('Theme file').setInputFiles({ name: 'broken.zip', mimeType: 'application/zip', buffer: broken });
  await dialog.getByText('The section Hero loads a file from another server').waitFor();
  await dialog.getByText('sections/Hero.astro, line 3').waitFor();
  await checkAccessibility(page);
  await shot('theme-broken');
  await inside('Choose another file').click();
  await inside('Try Signboard 1.1.0').click();
  await dialog.getByText('Opening hours, in your widget library').waitFor();
  await inside('Install').click();
  await inside('Done').click();
  await inside('Install a theme').click();
  await dialog.getByLabel('Theme file').setInputFiles({ name: 'field-notes.zip', mimeType: 'application/zip', buffer: service.old });
  await dialog.getByText('Own design for 6 widgets').waitFor();
  await dialog.getByText('Itinerary and Field log, in your widget library').waitFor();
  await checkAccessibility(page);
  await shot('theme-ready');
  await inside('Install').click();
  await dialog.getByText('Field Notes is installed').waitFor();
  await inside('Try on your pages').click();

  // This website uses Svelte, so the change of the engine needs a yes.
  assert.equal(await gallery.getByRole('button', { name: /^Field Notes/ }).getAttribute('aria-pressed'), 'true');
  await preview.locator('h1.big').waitFor();
  await gallery.getByText('Your words, pictures and pages stay.').waitFor();
  await page.waitForFunction(() => [...document.fonts].some((f) => f.family.includes('Newsreader') && f.status === 'loaded'));
  await checkAccessibility(page);
  await shot('theme-gallery');
  await gallery.getByRole('button', { name: /^Signboard/ }).click();
  await preview.locator('h1').waitFor();
  await shot('theme-gallery-signboard');
  await inside('Phone').click();
  await shot('theme-gallery-phone-preview');
  await inside('Desktop').click();
  await inside('Today').click();
  await gallery.getByRole('button', { name: /^Field Notes/ }).click();
  await preview.locator('h1.big').waitFor();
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

  await page.getByLabel('Season').fill('Autumn');
  await page.getByLabel('Season').press('Tab');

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

  // A newer version shows what it changes before it goes into the draft, and there is a way back.
  await page.locator('.tabs').getByRole('button', { name: 'Theme' }).click();
  service.say.used = [{ id: 'a', name: 'Kyoto Walks', live: true, version: '1.0.0' }];
  await click('Change theme');
  await inside('Install a theme').click();
  await inside('Try Field Notes 1.2.0').click();
  await dialog.getByText('Newer than your version 1.0.0').waitFor();
  await dialog.getByText('1 website stays on 1.0.0').waitFor();
  await checkAccessibility(page);
  await shot('theme-install-newer');
  await inside('Install').click();
  await inside('Done').click();
  await gallery.getByText('Version 1.2.0 is ready').waitFor();
  await inside('Close').click();
  await choice.getByText('Version 1.2.0 is ready').waitFor();
  await checkEditor();
  await shot('theme-update-ready');
  await choice.getByRole('button', { name: 'See what changes' }).click();
  await dialog.getByText('Own colors for the dark version').waitFor();
  await dialog.getByText('Hero loses a setting').waitFor();
  const pages = dialog.getByRole('group', { name: 'Your pages' });
  await pages.getByText('Comparing…').first().waitFor({ state: 'detached' });
  await pages.getByRole('button', { name: /^Home Has changes/ }).waitFor();
  await pages.getByRole('button', { name: /^Newsletter Looks the same/ }).waitFor();
  await checkAccessibility(page);
  await shot('theme-update');
  await page.setViewportSize({ width: 390, height: 844 });
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-update-phone');
  await page.setViewportSize({ width: 1280, height: 860 });
  await inside('Use 1.2.0 in my draft').click();
  await dialog.waitFor({ state: 'detached' });
  await choice.getByText('Version 1.2.0, by Contentera').waitFor();
  await choice.getByText('You updated from 1.0.0 on').waitFor();
  await shot('theme-updated');

  // The settings of the whole website: light and dark, buttons, and what only this theme has.
  await choice.getByRole('button', { name: 'Theme settings' }).click();
  await dialog.locator('h1').waitFor();
  assert.equal(await dialog.getByRole('group', { name: 'Version' }).count(), 0);
  await dialog.getByLabel('Follow, with a switch in the header').check();
  await dialog.getByRole('group', { name: 'Colors for' }).getByRole('button', { name: 'Dark' }).click();
  await dialog.getByText('These colors come with Field Notes.').waitFor();
  const ground = () => dialog.locator('.site').evaluate((e) => getComputedStyle(e).backgroundColor);
  assert.equal(await ground(), 'rgb(15, 23, 29)');
  await checkAccessibility(page);
  await shot('theme-settings');
  await dialog.getByLabel('Paper').fill('#221100');
  await dialog.getByText('These are your own dark colors.').waitFor();
  assert.equal(await ground(), 'rgb(34, 17, 0)');
  await inside('Make them from the light colors').click();
  await dialog.getByText('Made from your light colors.').waitFor();
  await inside('Use the colors of Field Notes').click();
  await dialog.getByText('These colors come with Field Notes.').waitFor();
  await inside('Buttons').click();
  await inside('Outlined').click();
  await inside('Pill').click();
  await dialog.locator('.actions.outlined a').first().waitFor();
  assert.equal(await dialog.locator('.actions.outlined a').first().evaluate((e) => getComputedStyle(e).borderTopLeftRadius), '99px');
  await checkAccessibility(page);
  await shot('theme-settings-buttons');
  await dialog.getByRole('group', { name: 'Part' }).getByRole('button', { name: 'Field Notes' }).click();
  await inside('Strong').click();
  await dialog.locator('.lines.strong').first().waitFor();
  await page.setViewportSize({ width: 390, height: 844 });
  await inside('Colors').click();
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-settings-phone');
  await page.setViewportSize({ width: 1280, height: 860 });
  await inside('Use in my draft').click();
  await dialog.waitFor({ state: 'detached' });
  await choice.getByText('Light, dark, switch').waitFor();
  await choice.getByText('Outlined, Pill').waitFor();
  await shot('theme-settings-used');
  await checkEditor();
  // The switch works on the canvas too, and an own color for words is named.
  await canvas.getByRole('button', { name: 'Dark version' }).click();
  await canvas.locator('.site.dusk').waitFor();
  await canvas.locator('.theme.dusk h1').waitFor();
  await checkEditor();
  await shot('theme-canvas-dark');
  await canvas.getByRole('button', { name: 'Dark version' }).click();

  // A logo and own colors do not change with the dark version, so the Studio says where they are.
  const tab = (name) => page.locator('.tabs').getByRole('button', { name, exact: true }).click();
  const add = async (block) => {
    await tab('Widgets');
    await click('JSON');
    await page.getByLabel('Widget JSON').fill(JSON.stringify({ text: '', color: '#19372e', image: '', ...block }));
    await click('Preview widget');
    await click('Insert widget');
    await dialog.waitFor({ state: 'detached' });
  };
  await add({ kind: 'Text', heading: 'Notes', text: 'Words with a color', responsive: { Desktop: { ink: '#19372e' } } });
  await add({ kind: 'Logo', heading: 'Kyoto Walks', image: 'light-logo' });
  await tab('Theme');
  await choice.getByRole('button', { name: 'Check the dark version' }).click();
  await dialog.getByText('Your color #19372e is hard to read on dark paper').waitFor();
  await checkAccessibility(page);
  await shot('theme-dark-check');
  await inside('Follow the theme').click();
  await inside('Follow the theme').waitFor({ state: 'detached' });
  await inside('Add a dark logo').click();
  await dialog.getByText('Recent library images.').waitFor();
  await dialog.locator('button:has(img)').first().click();
  await dialog.waitFor({ state: 'detached' });
  await click('Settings');
  await click('Remove dark logo');
  await click('Add a dark logo');
  await dialog.locator('button:has(img)').first().click();
  await click('Change dark logo');
  await dialog.getByText('Recent library images.').waitFor();
  await dialog.getByRole('button', { name: 'Close' }).first().click();
  await dialog.waitFor({ state: 'detached' });
  await tab('Theme');
  await choice.getByRole('button', { name: 'Check the dark version' }).waitFor({ state: 'detached' });
  // Two parts, their fix and three changes of the dark logo.
  for (let i = 0; i < 6; i++) await click('Undo');
  await canvas.getByText('Words with a color').waitFor({ state: 'detached' });
  await choice.getByRole('button', { name: 'Go back to 1.0.0' }).click();
  await choice.getByText('Version 1.0.0, by Contentera').waitFor();
  await choice.getByText('Version 1.2.0 is ready').waitFor();
  service.say.used = [];

  // Another theme keeps the sections that it cannot draw, but says so first.
  await click('Change theme');
  await dialog.getByRole('button', { name: /^Standard/ }).click();
  await inside('Use theme').click();
  await dialog.getByText('1 section that only Field Notes can draw').waitFor();
  await checkAccessibility(page);
  await shot('theme-leave');
  await page.getByRole('dialog', { name: 'Use Standard?' }).getByRole('button', { name: 'Use theme' }).click();
  await choice.getByText('Made by Contentera').waitFor();
  await canvas.getByText('Only another theme can draw this section').waitFor();
  await click('Change theme');
  service.say.used = [{ id: 'a', name: 'Kyoto Walks', live: true }];
  await dialog.getByRole('button', { name: /^Field Notes/ }).click();
  await inside('Remove Field Notes 1.0.0').click();
  await dialog.getByText('1 website uses Field Notes 1.0.0').waitFor();
  await checkAccessibility(page);
  await shot('theme-used');
  service.say.used = [];
  await page.getByRole('dialog', { name: 'Field Notes is in use' }).getByRole('button', { name: 'Close' }).last().click();
  await inside('Remove Field Notes 1.0.0').click();
  await inside('Remove Field Notes 1.0.0').waitFor({ state: 'detached' });
  await page.setViewportSize({ width: 390, height: 844 });
  await preview.locator('h1.big').waitFor();
  await shot('theme-gallery-phone');
  await inside('Keep colors, fonts or shapes').click();
  await gallery.getByRole('checkbox', { name: /^Colors/ }).check();
  await inside('Keep your colors').waitFor();
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-gallery-phone-keep');
  await page.setViewportSize({ width: 1280, height: 860 });
  await inside('Close').click();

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
