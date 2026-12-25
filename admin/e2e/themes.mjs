// Themes with their own code: install one, use it, edit a section, publish, and go back.
// The website service is a stand-in, but the theme is really checked, compiled and drawn.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { checkAccessibility } from './browser-checks.mjs';
import { unzipSync, zipSync } from '../build-render/compiler.js';
import { websiteService } from './website.mjs';

/** The real website service, which builds the page where scripts are tried. It opens the installed themes. */
async function sealedPages(page, dir) {
  const cms = createServer((req, res) => {
    const { pathname } = new URL(req.url, 'http://cms');
    const data = pathname === '/users/me' ? { id: 'owner', admin: true, app_access: true } : pathname === '/items/articles' ? [] : { id: 'one', name: 'One', document: {} };
    res.end(JSON.stringify({ data }));
  }).listen(0, '127.0.0.1');
  await once(cms, 'listening');
  Object.assign(process.env, { ENGINE_PORT: '0', LIVE_PORT: '0', CONTROL_PORT: '0', RELEASE_DIR: dir, STUDIO_ORIGINS: new URL(page.url()).origin });
  const { engine } = await import('../render/astro/server.mjs');
  if (!engine.listening) await once(engine, 'listening');
  process.env.ASTRO_URL = 'http://127.0.0.1:' + engine.address().port;
  process.env.CMS_URL = 'http://127.0.0.1:' + cms.address().port;
  const { live, control } = await import('../render/server.mjs');
  for (const s of [live, control]) if (!s.listening) await once(s, 'listening');
  const at = (server) => 'http://127.0.0.1:' + server.address().port;
  const url = /:8082\//;
  await page.route(url, async (route) => {
    const asked = new URL(route.request().url());
    if (asked.pathname.startsWith('/_test/one/')) return route.fallback();
    const frame = route.request().resourceType() === 'document';
    const r = await fetch(at(live) + asked.pathname + asked.search, { headers: frame ? { 'Sec-Fetch-Dest': 'iframe' } : {} });
    const headers = Object.fromEntries([...r.headers].filter(([name]) => !['content-length', 'content-encoding', 'transfer-encoding'].includes(name)));
    await route.fulfill({ status: r.status, headers, body: Buffer.from(await r.arrayBuffer()) });
  });
  return {
    test: async (body) => {
      const headers = { Origin: process.env.STUDIO_ORIGINS, Authorization: 'Bearer a', 'Content-Type': 'application/json' };
      const r = await fetch(at(control) + '/test', { method: 'POST', headers, body: JSON.stringify(body) });
      const answer = await r.json();
      if (!r.ok) throw Object.assign(Error(answer.error), { status: r.status, details: answer.details });
      return answer;
    },
    stop: async () => {
      await page.unroute(url);
      for (const s of [cms, engine, live, control]) {
        s.close();
        s.closeAllConnections();
      }
    }
  };
}

async function themeService(page) {
  const dir = await mkdtemp(join(tmpdir(), 'theme-studio-'));
  process.env.THEMES_SOCKET = join(dir, 'builder.sock');
  const [{ builder }, { drawingOf, Themes }, { Drafts, shown }] = [await import('../render/themes/server.mjs'), await import('../render/themed.mjs'), await import('../render/drafts.mjs')];
  if (!builder.listening) await once(builder, 'listening');
  const themes = new Themes(dir);
  await themes.init();
  const read = (id) => readFile(new URL('../build-render/' + id + '.zip', import.meta.url));
  const drafts = new Drafts(dir, themes, (theme) => read(theme.id));
  await drafts.init();
  const alan = { id: 'owner', name: 'Alan Nguyen' };
  const samples = JSON.parse(await readFile(new URL('../build-render/samples.json', import.meta.url)));
  // The version before this one had no design for Call to action, and a setting that is gone now.
  const files = unzipSync(await read('field-notes'));
  const json = JSON.parse(new TextDecoder().decode(files['theme.json']));
  json.version = '1.0.0';
  delete json.changes;
  delete json.sections.Invitation;
  delete files['sections/Invitation.astro'];
  files['sections/Itinerary.astro'] = new TextEncoder().encode(new TextDecoder().decode(files['sections/Itinerary.astro']) + '\n<style>\n  h2 { letter-spacing: 0.01em }\n</style>\n');
  // One script is the same in both versions, and the other one changes.
  const planner = new TextDecoder().decode(files['parts/Planner.svelte']);
  files['parts/Planner.svelte'] = new TextEncoder().encode(planner.replace('stops.length - ticked.length', 'stops.filter((_, i) => !ticked.includes(i)).length'));
  json.sections.Hero.fields.season = { type: 'text', label: 'Season' };
  files['theme.json'] = new TextEncoder().encode(JSON.stringify(json));
  const old = Buffer.from(zipSync(files));
  const say = { stop: undefined, used: [], broken: undefined };
  const drawing = (pack) => ({ ...drawingOf(pack), css: pack.made.css, files: pack.files, fonts: pack.fonts });
  const drawn = async (pack, jobs) => ({ html: await Promise.all(jobs.map((job) => themes.draw(pack, [job]).then(([h]) => h.html, (e) => ({ error: e.message })))) });
  const described = ({ files, ...draft }) => ({ draft, files: shown(files) });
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
    'theme-open': async (o) => drawing(await themes.ready(o)),
    'theme-draw': async (o) => drawn(await themes.ready(o), o.jobs),
    'theme-drafts': () => ({ drafts: drafts.list() }),
    'theme-draft-start': async (o) => described(await drafts.start(o, alan)),
    'theme-draft': async (o) => described(await drafts.open(o.id)),
    'theme-draft-write': async (o) => ({ draft: described(await drafts.write(o.id, o.revision, o.files, alan)).draft }),
    'theme-draft-check': async (o) => {
      const pack = await drafts.check(o.id, o.files);
      return { digest: pack.digest, theme: themes.card(pack), pack: drawing(pack) };
    },
    'theme-draft-draw': async (o) => drawn(await drafts.pack(o.digest), o.jobs),
    'theme-draft-zip': (o) => drafts.zip(o.id),
    'theme-draft-install': async (o) => ({ theme: await drafts.install(o.id, o.revision, alan.name) }),
    'theme-draft-remove': async (o) => {
      await drafts.remove(o.id);
      return {};
    }
  };
  let pages;
  const url = /:8083\//;
  const headers = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': '*' };
  await page.route(url, async (route) => {
    const action = new URL(route.request().url()).pathname.slice(1);
    if (route.request().method() === 'OPTIONS') return route.fallback();
    if (action === 'check' && say.stop)
      return route.fulfill({ status: 422, headers, json: { error: say.stop.title, details: { theme: say.stop } } });
    const body = route.request().postDataJSON();
    const sealed = action === 'test' && body.options?.sealed;
    if (!answers[action] && !sealed) return route.fallback();
    try {
      if (sealed) return await route.fulfill({ headers, json: await (await (pages ??= sealedPages(page, dir))).test(body) });
      const answer = await answers[action](body.options);
      await route.fulfill(Buffer.isBuffer(answer) ? { headers, contentType: 'application/zip', body: answer } : { headers, json: answer });
    } catch (e) {
      await route.fulfill({ status: e.status ?? 500, headers, json: { error: e.message, details: e.details } });
    }
  });
  return {
    say,
    old,
    /** A draft that an agent wrote and gave to a person. */
    agentDraft: async () => {
      const { id } = await drafts.start({ theme: { id: 'signboard', version: '1.1.0' }, name: 'Morning Loaf' }, { ...alan, agent: { id: 'a1', name: 'Theme author' } });
      await drafts.ready(id, 'A theme for a bakery, with a section for the bread of the day.');
    },
    stop: async () => {
      await page.unroute(url);
      await (await pages)?.stop();
      builder.close();
      await rm(dir, { recursive: true, force: true });
    }
  };
}

/** AI answers with these texts, one after another, and the last one again. */
async function aiSays(page, ...texts) {
  const url = '**/agent/model';
  const headers = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': '*' };
  await page.route(url, (route) => {
    if (route.request().method() === 'OPTIONS') return route.fulfill({ status: 204, headers });
    const text = texts.length > 1 ? texts.shift() : texts[0];
    if (!text) return route.abort();
    const events = [{ type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text } }, { type: 'message_stop' }];
    return route.fulfill({ headers, contentType: 'text/event-stream', body: events.map((e) => 'data: ' + JSON.stringify(e) + '\n\n').join('') });
  });
  return () => page.unroute(url);
}

/** Themes that somebody makes here: from a brand, in the workshop, and with an agent. */
async function authorsFlow(page, shot, service) {
  const dialog = page.getByRole('dialog');
  const phone = () => page.setViewportSize({ width: 390, height: 844 });
  const desktop = () => page.setViewportSize({ width: 1280, height: 860 });
  const dark = async (look) => {
    const before = await page.evaluate(() => document.documentElement.dataset.theme);
    await page.evaluate(() => (document.documentElement.dataset.theme = 'dark'));
    await look();
    await page.evaluate((v) => (v ? (document.documentElement.dataset.theme = v) : delete document.documentElement.dataset.theme), before);
  };
  await service.agentDraft();
  await page.getByRole('button', { name: 'Change theme', exact: true }).click();
  const gallery = page.getByRole('dialog', { name: 'Themes', exact: true });
  const waiting = gallery.getByRole('group', { name: 'Drafts of themes' });
  await waiting.getByText('By Theme author').waitFor();
  await checkAccessibility(page, '', {}, 'dialog[open] nav');
  await shot('theme-drafts');
  const make = async () => {
    await gallery.getByRole('button', { name: 'Make a theme' }).click();
    return page.getByRole('dialog', { name: 'Make a theme' });
  };

  // From a logo. AI is off first, so the looks come from the colors alone.
  await (await make()).getByText('Everything you make stays a draft').waitFor();
  await checkAccessibility(page);
  await shot('theme-make');
  await dialog.getByRole('button', { name: /^From your brand/ }).click();
  const brand = page.getByRole('dialog', { name: 'A theme from your brand' });
  await brand.getByText('The picture stays in your browser.').waitFor();
  await checkAccessibility(page, '', {}, 'dialog[open] aside');
  await shot('theme-brand-start');
  await phone();
  await shot('theme-brand-start-phone');
  await desktop();
  const logo = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96"><rect width="96" height="96" rx="20" fill="#0b5563"/><circle cx="48" cy="48" r="22" fill="#ff8a3d"/></svg>';
  await brand.getByLabel('Logo file').setInputFiles({ name: 'logo.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(logo) });
  await brand.getByText('Teal').waitFor();
  await brand.getByText('Orange').waitFor();
  await brand.getByLabel('How should it feel?').fill('Calm and trustworthy, for families who travel with children');
  let quiet = await aiSays(page);
  await brand.getByRole('button', { name: 'Suggest three directions' }).click();
  await brand.getByText('These come from your colors alone.').waitFor();
  await quiet();
  const looks = [
    { name: 'Harbor', base: 'signboard', about: 'Clear and open.', colors: { main: '#0b5563', paper: '#ffffff', text: '#12262b' }, headings: 'Manrope', text: 'Inter', corners: 18, spacing: 24, shadow: 4 },
    { name: 'Ledger', base: 'field-notes', about: 'Warm paper and calm lines.', colors: { main: '#ff8a3d', paper: '#fbf6ee', text: '#2b1d12' }, headings: 'Fraunces', text: 'Inter', corners: 4, spacing: 32, shadow: 0 },
    { name: 'Dockside', base: 'standard', about: 'Bold headlines.', colors: { main: '#0b5563', paper: '#eef6f6', text: '#0c2024' }, headings: 'Space Grotesk', text: 'Inter', corners: 28, spacing: 24, shadow: 10 }
  ];
  quiet = await aiSays(page, 'These could fit.', JSON.stringify(looks));
  await brand.getByRole('button', { name: 'Suggest others' }).click();
  await brand.getByText('AI chose this. It can be wrong.').waitFor();
  await quiet();
  await brand.getByText('Your orange is too light for words, so buttons and links use teal.').waitFor();
  await brand.locator('.site h1').first().waitFor();
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-brand');
  await brand.getByRole('button', { name: /^Ledger/ }).click();
  await brand.getByText('Your orange is too light for words, so buttons and links use a darker one.').waitFor();
  await brand.locator('h1.big').waitFor();
  // A class of the theme with the name of the element around it keeps its size.
  assert.ok((await brand.locator('.actions.theme').last().boundingBox()).width > 40);
  await shot('theme-brand-ledger');
  await phone();
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-brand-phone');
  await desktop();
  await brand.getByRole('button', { name: /^Dockside/ }).click();
  await brand.getByRole('button', { name: 'Use in my draft' }).click();
  await brand.getByText('Dockside is in your draft.').waitFor();
  await brand.getByRole('button', { name: 'Save as a theme' }).click();
  await brand.getByText('Dockside 1.0.0 is in your themes.').waitFor();
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-brand-saved');
  await dark(async () => {
    await checkAccessibility(page, '', {}, 'dialog[open]');
    await shot('theme-brand-dark');
  });
  await brand.getByRole('button', { name: 'Close' }).click();
  await gallery.getByRole('button', { name: /^Dockside/ }).waitFor();

  // The workshop starts from a theme. A mistake shows its line, and AI can change the files.
  await (await make()).getByRole('button', { name: /^From a theme you have/ }).click();
  await dialog.getByLabel('Theme', { exact: true }).selectOption('field-notes');
  await dialog.getByLabel('Name of your theme').fill('Trail Paper');
  await checkAccessibility(page);
  await shot('theme-copy');
  await dialog.getByRole('button', { name: 'Open the workshop' }).click();
  const shop = page.getByRole('dialog', { name: 'Trail Paper' });
  await shop.getByText('Draft of 1.0.0, copied from Field Notes 1.3.0').waitFor();
  const files = shop.getByRole('navigation', { name: 'Files' });
  await files.getByRole('button', { name: 'sections/Hero.astro' }).click();
  await shop.getByText(/^No mistakes\./).waitFor();
  await shop.locator('h1.big').waitFor();
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-workshop');
  const code = shop.getByLabel('Code of sections/Hero.astro');
  const good = await code.inputValue();
  await code.fill(good.replace('<Title', '{fields.missing.word}\n<Title'));
  await shop.getByRole('button', { name: 'Fix with AI' }).waitFor();
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-workshop-mistake');
  await dark(async () => {
    await checkAccessibility(page, '', {}, 'dialog[open]');
    await shot('theme-workshop-dark');
  });
  await code.fill(good);
  await shop.getByText(/^No mistakes\./).waitFor();
  await shop.getByLabel('Change it with AI').fill('Make the title italic');
  quiet = await aiSays(page, 'EXPLANATION: The big title leans to the right.\nFILE: sections/Hero.astro\n```astro\n' + good.replace(/<style>/, '<style>\n  h1 { font-style: italic }') + '\n```');
  await shop.getByRole('button', { name: 'Write', exact: true }).click();
  await shop.getByText('The big title leans to the right.').waitFor();
  await quiet();
  const leaning = async (style) => {
    for (let i = 0; i < 80; i++) {
      if ((await shop.locator('h1.big').first().evaluate((e) => getComputedStyle(e).fontStyle)) === style) return;
      await page.waitForTimeout(100);
    }
    assert.fail('The title is not ' + style);
  };
  await leaning('italic');
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-workshop-ai');
  await shop.getByRole('button', { name: 'Leave it' }).click();
  await leaning('normal');
  assert.equal(await code.inputValue(), good);
  quiet = await aiSays(page, 'EXPLANATION: The big title leans to the right.\nFILE: sections/Hero.astro\n```astro\n' + good.replace(/<style>/, '<style>\n  h1 { font-style: italic }') + '\n```');
  await shop.getByRole('button', { name: 'Write', exact: true }).click();
  await shop.getByRole('button', { name: 'Use it' }).click();
  await quiet();
  await shop.getByText(/^No mistakes\./).waitFor();
  await leaning('italic');
  await files.getByRole('button', { name: 'Add a section' }).click();
  const adding = page.getByRole('dialog', { name: 'Add a section' });
  await adding.getByLabel('Name').fill('Packing list');
  await checkAccessibility(page);
  await shot('theme-workshop-add');
  await adding.getByRole('button', { name: 'Add', exact: true }).click();
  await shop.getByLabel('Code of sections/PackingList.astro').waitFor();
  await shop.locator('.site').getByText('Packing list').first().waitFor();
  await shop.getByText(/^No mistakes\./).waitFor();
  await shot('theme-workshop-section');
  await shop.getByRole('button', { name: 'Delete this file' }).click();
  await page.getByRole('dialog', { name: 'Delete this file?' }).getByRole('button', { name: 'Delete' }).click();
  await files.getByRole('button', { name: 'sections/PackingList.astro' }).waitFor({ state: 'detached' });
  await files.getByLabel('Picture for the theme').setInputFiles({ name: 'my logo.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(logo) });
  await files.getByRole('button', { name: 'assets/my-logo.svg' }).waitFor();
  const saved = page.waitForEvent('download');
  await shop.getByRole('button', { name: 'Download' }).click();
  const file = await saved;
  assert.equal(file.suggestedFilename(), 'trail-paper-1.0.0.zip');
  const inside = unzipSync(await readFile(await file.path()));
  assert.match(new TextDecoder().decode(inside['sections/Hero.astro']), /italic/);
  assert.ok(inside['assets/my-logo.svg']);
  await phone();
  await shop.getByLabel('File', { exact: true }).selectOption('styles.css');
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-workshop-phone');
  await desktop();
  // Every change was checked, one after another.
  await shop.getByText(/^No mistakes\./).waitFor({ timeout: 30000 });
  await shop.getByRole('button', { name: 'Install', exact: true }).click();
  await gallery.getByText('Trail Paper 1.0.0 is installed. Your websites did not change.').waitFor();
  await gallery.locator('h1.big').waitFor();
  await shot('theme-made');

  // A key for an agent, and the draft that an agent gave back.
  await (await make()).getByRole('button', { name: /^With Claude Code/ }).click();
  await dialog.getByText('It ends after 7 days').waitFor();
  await dialog.getByRole('button', { name: 'Make a key' }).click();
  await dialog.getByText('claude mcp add').waitFor();
  await checkAccessibility(page);
  await shot('theme-agent-key');
  await page.getByRole('dialog', { name: 'Let an agent build it' }).getByRole('button', { name: 'Close' }).last().click();
  await waiting.getByRole('button', { name: /^Morning Loaf/ }).click();
  const loaf = page.getByRole('dialog', { name: 'Morning Loaf 1.0.0' });
  await loaf.getByText('Theme author made this theme for Alan Nguyen.').waitFor();
  await loaf.getByText('No scripts for visitors').waitFor();
  await checkAccessibility(page);
  await shot('theme-agent-draft');
  await dark(async () => {
    await checkAccessibility(page);
    await shot('theme-agent-draft-dark');
  });
  await loaf.getByRole('button', { name: 'Try on my pages' }).click();
  const trying = page.getByRole('dialog', { name: 'Morning Loaf' });
  await trying.locator('h1').waitFor();
  assert.equal(await trying.getByRole('navigation', { name: 'Files' }).count(), 0);
  await checkAccessibility(page, '', {}, 'dialog[open]');
  await shot('theme-agent-try');
  await trying.getByRole('button', { name: 'Close' }).click();
  await waiting.getByRole('button', { name: /^Morning Loaf/ }).click();
  await loaf.getByRole('button', { name: 'Delete this draft' }).click();
  await page.getByRole('dialog', { name: 'Delete this draft?' }).getByRole('button', { name: 'Delete' }).click();
  await waiting.waitFor({ state: 'detached' });
  await gallery.getByRole('button', { name: 'Close' }).click();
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
  await dialog.getByText('Installing does not start them: you decide for each website.').waitFor();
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

  // Scripts wait for a yes, and can be tried before it.
  await page.locator('.tabs').getByRole('button', { name: 'Theme' }).click();
  await click('Save draft');
  await page.getByText('Draft saved').first().waitFor();
  const scripts = choice.getByRole('group', { name: 'Scripts of the theme' });
  await scripts.getByText('Off', { exact: true }).waitFor();
  await checkEditor();
  await shot('theme-scripts-off');
  await scripts.getByRole('button', { name: 'Look at the scripts' }).click();
  const tried = dialog.frameLocator('iframe').frameLocator('iframe');
  await tried.getByRole('checkbox', { name: 'Tea by the river' }).check();
  await tried.getByText('Stops left: 2').waitFor();
  // The words belong to the page in the frame, so only the review around it is checked here.
  await checkAccessibility(page, '', {}, 'dialog[open] aside');
  await shot('theme-scripts');
  const day = dialog.getByRole('region', { name: 'Day planner' });
  await day.getByRole('button', { name: 'Read the code' }).click();
  await day.getByText('stops.filter').waitFor();
  const model = '**/agent/model';
  await page.route(model, (route) => route.abort());
  await day.getByRole('button', { name: 'Explain with AI' }).click();
  await day.getByText('AI did not answer. Try again.').waitFor();
  await page.unroute(model);
  await page.route(model, (route) => {
    const headers = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': '*' };
    if (route.request().method() === 'OPTIONS') return route.fulfill({ status: 204, headers });
    const text = 'Visitors can tick a box beside each stop, and a line counts the stops that are left. It does not save or send anything.';
    const events = [{ type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text } }, { type: 'message_stop' }];
    return route.fulfill({ headers, contentType: 'text/event-stream', body: events.map((e) => 'data: ' + JSON.stringify(e) + '\n\n').join('') });
  });
  await day.getByRole('button', { name: 'Explain with AI' }).click();
  await day.getByText('Written by AI. It can be wrong.').waitFor();
  await page.unroute(model);
  await checkAccessibility(page, '', {}, 'dialog[open] aside');
  await shot('theme-scripts-code');
  await inside('Without').click();
  await tried.getByText('Tea by the river').waitFor();
  assert.equal(await tried.getByRole('checkbox').count(), 0);
  await page.setViewportSize({ width: 390, height: 844 });
  await inside('With scripts').click();
  await tried.getByRole('checkbox').first().waitFor();
  await checkAccessibility(page, '', {}, 'dialog[open] aside');
  await shot('theme-scripts-phone');
  await page.setViewportSize({ width: 1280, height: 860 });
  await dialog.getByRole('button', { name: /^Allow on / }).click();
  await dialog.getByText('Allowed in your draft. Visitors get them after you publish.').waitFor();
  await inside('Done').click();
  await scripts.getByText('Allowed', { exact: true }).waitFor();
  await checkEditor();
  await shot('theme-scripts-allowed');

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
  // The scripts are part of the review of everything that runs on the website.
  await page.getByText('Outside code', { exact: true }).first().waitFor();
  await page.getByText(/^From Field Notes 1\.0\.0\. Allowed on /).first().waitFor();
  assert.equal(await page.getByText(/^From Field Notes 1\.0\.0\./).count(), 2);
  await page.locator('details', { hasText: 'stops.filter' }).locator('summary').click();
  await page.getByText('stops.filter').waitFor();
  await checkAccessibility(page);
  await shot('theme-publish-scripts');
  await page.getByRole('button', { name: 'Open Home' }).first().click();
  await canvas.waitFor();

  // A newer version shows what it changes before it goes into the draft, and there is a way back.
  await page.locator('.tabs').getByRole('button', { name: 'Theme' }).click();
  service.say.used = [{ id: 'a', name: 'Kyoto Walks', live: true, version: '1.0.0' }];
  await click('Change theme');
  await inside('Install a theme').click();
  await inside('Try Field Notes 1.3.0').click();
  await dialog.getByText('Newer than your version 1.0.0').waitFor();
  await dialog.getByText('1 website stays on 1.0.0').waitFor();
  await checkAccessibility(page);
  await shot('theme-install-newer');
  await inside('Install').click();
  await inside('Done').click();
  await gallery.getByText('Version 1.3.0 is ready').waitFor();
  await inside('Close').click();
  await choice.getByText('Version 1.3.0 is ready').waitFor();
  await checkEditor();
  await shot('theme-update-ready');
  await choice.getByRole('button', { name: 'See what changes' }).click();
  await dialog.getByText('Visitors can tick off the stops of an itinerary').waitFor();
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
  await inside('Use 1.3.0 in my draft').click();
  const asks = page.getByRole('dialog', { name: 'Scripts in the update' });
  await asks.getByText('The same as before. It stays allowed.').waitFor();
  await asks.getByText('ticked.length').first().waitFor();
  await checkAccessibility(page);
  await shot('theme-update-scripts');
  await asks.getByRole('button', { name: 'Keep it off' }).click();
  await dialog.waitFor({ state: 'detached' });
  await choice.getByText('Version 1.3.0, by Contentera').waitFor();
  await choice.getByText('You updated from 1.0.0 on').waitFor();
  await scripts.getByText('1 of 2 allowed').waitFor();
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
  await choice.getByText('Version 1.3.0 is ready').waitFor();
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
  await authorsFlow(page, shot, service);
  await service.stop();
  await stopWebsite();
  // Autosave may have been faster.
  const save = btn('Save draft').first();
  if (await save.count()) await save.click({ timeout: 2000 }).catch(() => undefined);
  await page.getByText(/^(Draft saved|Saved )/).first().waitFor();
  await btn('Back to websites').click();
}
