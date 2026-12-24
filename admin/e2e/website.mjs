import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { appFlow, appOffFlow } from './app.mjs';
import { checkAccessibility } from './browser-checks.mjs';
import { cloudFlow, cloudStandIn } from './cloud.mjs';
import { codeFlow } from './code.mjs';
import { formFlow } from './forms.mjs';
import { serverFlow, serverStandIn } from './server.mjs';

// A real font file, as the library would send it and as somebody would upload it.
const fontFile = readFileSync(
  new URL('../node_modules/@fontsource-variable/lexend/files/lexend-latin-wght-normal.woff2', import.meta.url)
);
const libraryFont = {
  name: 'Inter Tight',
  kind: 'sans-serif',
  vietnamese: true,
  licence: 'OFL',
  files: [{ weight: '100 900', parts: [{ range: 'U+0000-00FF', data: fontFile.toString('base64') }] }]
};

// The website service runs beside a real server. Here a small stand-in keeps one version live.
export async function websiteService(page) {
  const url = /:8083\//;
  const headers = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': '*' };
  const status = { targets: [], active: '', live: null, other: null, history: [], updates: {} };
  let document;
  // The test page is a page of the website service, so this one only reports what the real one would.
  const frames = /:8082\/_test\//;
  await page.route(frames, (route) => {
    const [, key] = new URL(route.request().url()).pathname.match(/_test\/([^/]+)/);
    const chat = document.code?.find((s) => s.name === 'Opening hours');
    const said = [
      { kind: 'ready' },
      { kind: 'choice', choice: { statistics: true, marketing: false } },
      { kind: 'error', id: chat.id, line: 2, text: 'ReferenceError: hours is not defined' }
    ];
    for (const b of document.pages[0].blocks) {
      if (b.code?.js && b.kind !== 'Code') said.push({ kind: 'ran', id: b.nodeId });
      for (const e of b.events ?? []) said.push({ kind: 'sent', name: e.name, to: ['ga'] });
    }
    return route.fulfill({
      contentType: 'text/html',
      body: `<title>Test</title><h1>A walk in Kyoto</h1><script>for (const m of ${JSON.stringify(said).replaceAll('</', '<\\/')}) parent.postMessage({ test: '${key}', ...m }, '*')</script>`
    });
  });
  await page.route(url, async (route) => {
    if (route.request().method() === 'OPTIONS') return route.fulfill({ status: 204, headers });
    const action = new URL(route.request().url()).pathname.slice(1);
    if (action === 'font') return route.fulfill({ headers, json: libraryFont });
    if (action === 'form-address') return route.fulfill({ headers, json: {} });
    const build = { files: { '/': '<h1>Built page</h1>' }, assets: {} };
    if (action === 'check' || action === 'test') document = route.request().postDataJSON().document;
    if (action === 'test') return route.fulfill({ headers, json: { key: 'one' } });
    if (action === 'quiet') {
      document = { ...status.live.document };
      for (const part of ['connections', 'banner', 'code']) delete document[part];
    }
    const { options } = action === 'update' || action === 'updates' ? route.request().postDataJSON() : {};
    if (action === 'updates') status.updates[options.place] = { on: options.on, when: options.when };
    // The real service does this alone, a while after a change.
    if (action === 'update') {
      const auto = [{ name: 'Stories', added: 2, edited: 1, gone: 0 }];
      const at = new Date().toISOString();
      const release = { id: 'v' + (status.live.number + 1), number: status.live.number + 1, at, auto };
      status.history.unshift(release);
      Object.assign(status.live, release);
      status.active = release.id;
      status.updates[options.place] = { on: true, when: 'soon', last: { at, news: auto } };
      status.asked = options;
      return route.fulfill({ headers, json: { ...status, sent: true } });
    }
    if (action.startsWith('deploy') || action === 'quiet') {
      const release = { id: 'one', number: 1, at: new Date().toISOString(), pages: document.pages.length };
      status.live = { ...release, refresh: true, document };
      status.history = [release];
      status.active = 'one';
    }
    if (/^(server|cloud)-/.test(action)) {
      const json = (action.startsWith('cloud') ? cloudStandIn : serverStandIn)(status, action, route.request().postDataJSON().options);
      return route.fulfill({ headers, json });
    }
    const json = action === 'check' ? build : action === 'review' ? { ...build, digest: 'one', active: status.active } : status;
    await route.fulfill({ headers, json });
  });
  const stop = async () => {
    await page.unroute(url);
    await page.unroute(frames);
  };
  return Object.assign(stop, { status });
}

/** Deletes a website that is online in three places. One stays online, and one refuses at first. */
async function deleteFlow(page, shot) {
  const url = /:8083\//;
  const headers = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': '*' };
  const place = { events: [{ id: 'a', state: 'Verified' }], live: null, revision: 'one' };
  const status = {
    live: { id: 'one' },
    history: [],
    targets: [
      { ...place, name: 'cloud-one', provider: 'pages', owner: 'Me', domain: 'walks.pages.dev' },
      { ...place, name: 'server-one', provider: 'remote', server: 'deploy.example.com', domain: 'www.example.com' },
      { ...place, name: 'settings-one', provider: 'vps', domain: 'old.example.com' }
    ]
  };
  const asked = [];
  let down = true;
  await page.route(url, async (route) => {
    if (route.request().method() === 'OPTIONS') return route.fulfill({ status: 204, headers });
    if (down) return route.abort();
    if (!route.request().url().endsWith('/site-remove')) return route.fulfill({ headers, json: status });
    asked.push(route.request().postDataJSON().options);
    if (asked.length > 1) return route.fulfill({ headers, json: {} });
    await route.fulfill({ status: 422, headers, json: { error: 'Cloudflare does not accept this key.' } });
  });
  const dialog = page.getByRole('dialog', { name: 'Delete My website?' });
  const open = page.getByRole('button', { name: 'Delete My website', exact: true });
  await open.first().waitFor();
  const count = await open.count();
  await shot('website-list');
  await open.first().click();
  await dialog.getByText('cannot tell whether this website is online').waitFor();
  await checkAccessibility(page);
  down = false;
  await dialog.getByRole('button', { name: 'Check again' }).click();
  await dialog.getByText('It goes offline at').waitFor();
  await dialog.getByText('old.example.com stays online.').waitFor();
  await dialog.getByRole('checkbox', { name: /^www/ }).uncheck();
  await dialog.getByText('Stays online, but').waitFor();
  await checkAccessibility(page);
  await shot('website-delete');
  await dialog.getByRole('button', { name: 'Delete website' }).click();
  await dialog.getByText('Cloudflare does not accept this key.').waitFor();
  assert.equal(await dialog.getByRole('checkbox', { name: /^www/ }).isChecked(), false);
  await dialog.getByRole('button', { name: 'Delete website' }).click();
  await page.getByText('My website was deleted.').waitFor();
  assert.deepEqual(asked, Array(2).fill({ offline: ['cloud-one'], keep: ['server-one', 'settings-one'] }));
  await page.waitForFunction((n) => document.querySelectorAll('[aria-label="Delete My website"]').length === n, count - 1);
  await page.unroute(url);
}

/** Connects two services, changes the banner and answers it as a visitor. */
async function connectionsFlow(page, shot) {
  const click = (name) => page.getByRole('button', { name, exact: true }).first().click();
  await click('Connections');
  await page.getByText('Not needed yet').waitFor();
  await click('Connect Google Tag Manager');
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Container ID').fill('G-ABC1234567');
  await dialog.getByLabel('Container ID').press('Enter');
  await dialog.getByText('This is a Google Analytics ID. A container ID starts with GTM-.').waitFor();
  await checkAccessibility(page);
  await shot('website-connect');
  await dialog.getByLabel('Container ID').fill('gtm-abc1234');
  await dialog.getByRole('button', { name: 'Connect', exact: true }).click();
  await page.getByText('GTM-ABC1234').waitFor();
  await click('Connect Meta Pixel');
  await dialog.getByLabel('Pixel ID').fill('123456789012345');
  await dialog.getByRole('button', { name: 'Connect', exact: true }).click();
  await page.getByText('Visits may be counted twice.').waitFor();
  await click('Edit banner');
  await dialog.getByLabel('Refuse button').fill('No, thanks');
  await checkAccessibility(page);
  await shot('website-banner');
  await dialog.getByRole('button', { name: 'Save', exact: true }).click();
  await checkAccessibility(page);
  await shot('website-connections');
  await click('Try it as a visitor');
  const loads = page.getByRole('region', { name: 'What loads now' });
  assert.equal(await loads.getByText('Waits', { exact: true }).count(), 2);
  // The suggested words follow the language of the website, which is Vietnamese since the search settings.
  await click('Tùy chọn');
  await page.getByLabel(/Thống kê/).check();
  await checkAccessibility(page);
  await shot('website-visitor');
  await click('Lưu lựa chọn');
  await loads.getByText('Loads', { exact: true }).waitFor();
  assert.equal(await loads.getByText('Waits', { exact: true }).count(), 1);
  await click('Start again');
  await click('No, thanks');
  assert.equal(await loads.getByText('Waits', { exact: true }).count(), 2);
  await click('Back to connections');
  await click('Storyboard');
}

/** Adds custom code, meets its checks, and tries it on the test page. */
async function customCodeFlow(page, shot, live) {
  const click = (name) => page.getByRole('button', { name, exact: true }).first().click();
  const dialog = page.getByRole('dialog');
  await click('Connections');
  await page.getByText('Paste the code its provider gave you.').waitFor();
  await click('Add code');
  const add = dialog.getByRole('button', { name: 'Add code', exact: true });
  await dialog.getByLabel('Name').fill('Live chat');
  await dialog.getByLabel('Code', { exact: true }).fill("<script>\nload('https://www.googletagmanager.com/gtm.js', 'GTM-ABC1234');\n</script>");
  await dialog.getByText('This is Google Tag Manager.').waitFor();
  assert.equal(await add.isDisabled(), true);
  await shot('website-code-known');
  await dialog.getByLabel('Code', { exact: true }).fill('<script>\nchat.open();');
  await dialog.getByText('The script tag on line 1 has no end. Add </script> after the code.').waitFor();
  assert.equal(await add.isDisabled(), true);
  await checkAccessibility(page);
  await shot('website-code-broken');
  await dialog.getByLabel('Code', { exact: true }).fill('<script src="https://chat.example/widget.js"></script>\n<script>\n  chat.open();\n</script>');
  await checkAccessibility(page);
  await shot('website-code-add');
  await add.click();
  await page.getByText('Whole website, end of the page, after marketing is accepted').waitFor();
  await click('Add code');
  await dialog.getByLabel('Name').fill('Opening hours');
  await dialog.getByLabel('Code', { exact: true }).fill('<script>\nhours.show();\n</script>');
  await dialog.getByLabel('Chosen pages').check();
  assert.equal(await add.isDisabled(), true);
  await dialog.getByLabel('Home').check();
  await dialog.getByLabel('When it loads').selectOption('necessary');
  await dialog.getByText('Choose this only for code that the website cannot work without.').waitFor();
  await add.click();
  await page.getByText('Home, end of the page, right away').waitFor();
  await page.getByLabel('Run Live chat').uncheck();
  await page.getByText('Off', { exact: true }).waitFor();
  await page.getByLabel('Run Live chat').check();
  await checkAccessibility(page);
  await shot('website-code');
  if (live) {
    await click('Open test page');
    const result = page.getByRole('region', { name: 'What happened' });
    await result.getByText('Line 2: hours.show();').waitFor();
    assert.equal(await result.getByText('Waits', { exact: true }).count(), 2);
    assert.equal(await result.getByText('Ran', { exact: true }).count(), 1);
    // The test page is a website at another address.
    await checkAccessibility(page, 'test page', { iframes: false });
    await shot('website-code-test');
    await click('Edit code');
    assert.equal(await dialog.getByLabel('Name').inputValue(), 'Opening hours');
    await dialog.getByRole('button', { name: 'Cancel' }).click();
  }
  await click('Storyboard');
}

/** A font from the library, a text style, an uploaded font, and removing a font that is in use. */
async function fontFlow(page, shot) {
  const click = (name) => page.getByRole('button', { name, exact: true }).first().click();
  const dialog = page.getByRole('dialog');
  const title = page.locator('.canvas .hero .heading').first();
  const look = () => title.evaluate((e) => {
    const { fontFamily, fontWeight, fontSize } = getComputedStyle(e);
    return [fontFamily.split(',')[0].replaceAll('"', ''), fontWeight, fontSize].join(' ');
  });
  await page.getByRole('button', { name: 'Lexend with Inter' }).click();
  await click('Add font');
  await dialog.getByRole('button', { name: 'Set up font storage' }).click();
  await dialog.getByRole('button', { name: 'Create the font storage' }).click();
  await dialog.getByLabel('Search').fill('inter t');
  await dialog.getByRole('button', { name: 'Add Inter Tight', exact: true }).click();
  await dialog.getByText('Added', { exact: true }).waitFor();
  await shot('fontLibrary');
  await checkAccessibility(page, 'website add font');
  await dialog.getByRole('button', { name: 'Upload your own' }).click();
  await dialog.getByLabel('Font files').setInputFiles([
    { name: 'BrandSans-Light.woff2', mimeType: 'font/woff2', buffer: fontFile },
    { name: 'BrandSans-Bold.woff2', mimeType: 'font/woff2', buffer: fontFile }
  ]);
  assert.equal(await dialog.getByLabel('Font name').inputValue(), 'Brand Sans');
  assert.equal(await dialog.getByLabel('Thickness of BrandSans-Light.woff2').inputValue(), '300');
  // The test file has English letters only.
  await dialog.getByText('This font has no Vietnamese letters.').waitFor();
  const add = dialog.getByRole('button', { name: 'Add font', exact: true });
  assert.equal(await add.isDisabled(), true);
  await dialog.getByLabel('I have a licence').check();
  await shot('fontUpload');
  await add.click();
  await dialog.waitFor({ state: 'detached' });
  await page.getByRole('button', { name: /^Page title/ }).click();
  await page.getByLabel('Font', { exact: true }).selectOption('Brand Sans');
  await page.getByLabel('Thickness').selectOption('300');
  await page.getByLabel('Size, desktop').fill('64');
  await page.getByLabel('Size, desktop').press('Tab');
  assert.equal(await look(), 'Brand Sans 300 64px');
  await page.waitForFunction(() => [...document.fonts].some((f) => /Brand Sans/.test(f.family) && f.status === 'loaded'));
  await shot('fontStyle');
  await click('All fonts');
  await click('Remove Brand Sans');
  await dialog.getByLabel('Use this font instead').selectOption('Inter Tight');
  await dialog.getByRole('button', { name: 'Replace and remove' }).click();
  assert.match(await look(), /^Inter Tight .* 64px$/);
  await shot('fontPanel');
}

/** A row where elements stand anywhere: drop, drag, resize, and an arrangement for one screen. */
async function freeformFlow(page, shot) {
  const click = (name) => page.getByRole('button', { name, exact: true }).first().click();
  const row = page.locator('.canvas .free');
  const element = (kind) => row.locator('.el', { has: page.locator(`> section .selector:text("${kind} ·")`) }).first();
  const box = async (kind) => {
    const [r, b] = [await row.boundingBox(), await element(kind).boundingBox()];
    return { x: b.x - r.x, y: b.y - r.y, w: b.width, h: b.height, row: r.width };
  };
  const pull = async (from, dx, dy) => {
    await row.evaluate((e) => e.scrollIntoView({ block: 'center' }));
    const b = await from.boundingBox();
    const [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx / 2, y + dy / 2);
    await page.mouse.move(x + dx, y + dy);
    await page.mouse.up();
  };
  await click('Add content');
  await page.getByRole('button', { name: /^Freeform/ }).first().click();
  await row.getByText('Drag a widget here').waitFor();
  // From the library to a place in the row.
  for (const [kind, x, y] of [['Heading', 0.25, 60], ['Image', 0.75, 75]]) {
    await click('Widgets');
    const size = await row.boundingBox();
    await page.locator('button.add[draggable]').filter({ hasText: new RegExp(kind + '$') }).first()
      .dragTo(row, { targetPosition: { x: size.width * x, y } });
    await element(kind).waitFor();
  }
  const [heading, picture] = [await box('Heading'), await box('Image')];
  assert.ok(picture.x > heading.x + heading.w, 'both stand where they were dropped');
  await element('Image').click();
  await shot('website-freeform');
  await pull(row.getByRole('button', { name: 'Resize from the left side' }), -picture.row * 0.22, 0);
  await page.waitForFunction((w) => document.querySelector('.canvas .el.fill').offsetWidth > w + 20, picture.w);
  const [beside, wider] = [await box('Heading'), await box('Image')];
  assert.ok(beside.w < heading.w, 'the heading made room');
  assert.ok(beside.x + beside.w <= wider.x + 1, 'nothing overlaps');
  await click('Undo');
  await element('Image').locator('.selector').press('ArrowLeft');
  assert.ok((await box('Image')).x < picture.x - 4, 'arrow keys move');
  // The phone stacks the elements until someone moves one there.
  await click('Phone');
  assert.ok((await box('Image')).y > (await box('Heading')).h, 'stacked');
  await element('Heading').click({ position: { x: 5, y: 5 } });
  await click('Layout');
  await page.getByText('Automatic on phone').waitFor();
  await page.getByRole('button', { name: 'Right', exact: true }).click();
  await page.getByText('Your own arrangement for phone').waitFor();
  await shot('website-freeform-phone');
  await click('Back to automatic');
  await click('Desktop');
  assert.ok(Math.abs((await box('Heading')).x - heading.x) < 2, 'the desktop arrangement stayed');
  // Automatic, right, arrow key, two drops and the row.
  for (let i = 0; i < 6; i++) await click('Undo');
  await row.waitFor({ state: 'detached' });
  await click('Widgets');
}

/** The engine is chosen on the Publish view, and the draft keeps the choice. */
async function engineFlow(page, shot) {
  const card = page.getByRole('region', { name: 'Website engine' });
  const dialog = page.getByRole('dialog', { name: 'Choose the website engine' });
  for (const [name, other] of [['Astro', 'Svelte'], ['Svelte', 'Astro']]) {
    await card.getByText(other, { exact: true }).waitFor();
    await card.getByRole('button', { name: 'Change engine' }).click();
    await dialog.getByRole('radio', { name: other }).and(page.locator(':checked')).waitFor();
    await dialog.getByRole('radio', { name }).check();
    if (name === 'Astro') {
      await checkAccessibility(page);
      await shot('website-engine');
    }
    await dialog.getByRole('button', { name: 'Use ' + name }).click();
    await card.getByText(name, { exact: true }).waitFor();
  }
}
/** `live`: the build can reach the website service. Elsewhere the Publish view only approves changes. */
export async function websiteFlow(page, shot, live = false) {
  const btn = (name) => page.getByRole('button', { name, exact: true });
  const click = (name) => btn(name).first().click();
  await click('Preview setup');
  await click('Create website collection');
  await click('Start manually');
  // The engine is chosen before the first page, and changed from the Storyboard.
  await page.getByRole('radio', { name: 'Astro' }).check();
  await checkAccessibility(page);
  await shot('website-start');
  await click('Open storyboard');
  await btn('Open Home').waitFor();
  await click('Engine: Astro');
  const engines = page.getByRole('dialog', { name: 'Choose the website engine' });
  await engines.getByRole('radio', { name: 'Svelte' }).check();
  await engines.getByRole('button', { name: 'Use Svelte' }).click();
  await btn('Engine: Svelte').waitFor();
  const dismiss = btn('Dismiss');
  if (await dismiss.first().isVisible()) await dismiss.first().click();
  await shot('pbBoard');
  await btn('Connect from Article').dragTo(btn('Open Newsletter'));
  await page.getByLabel('Navigation label').fill('Join newsletter');
  await click('Add connection');
  const edge = btn('Edit Article → Newsletter: Join newsletter');
  // The arrow itself is a mouse target: click a point on the curve, clear of its label and cards.
  const [lineX, lineY] = await page.locator('path.hit').evaluateAll((paths) => {
    for (const path of paths)
      for (const t of [0.2, 0.3, 0.7, 0.8]) {
        const at = path.getPointAtLength(path.getTotalLength() * t).matrixTransform(path.getScreenCTM());
        if (document.elementFromPoint(at.x, at.y) === path) return [at.x, at.y];
      }
    throw Error('No connection line can be clicked');
  });
  await page.mouse.click(lineX, lineY);
  await page.getByRole('dialog', { name: /^Edit connection from/ }).waitFor();
  await page.keyboard.press('Escape');
  await page.locator('dialog').waitFor({ state: 'detached' });
  await edge.press('Enter');
  await page.getByLabel('Navigation label').fill('Get the newsletter');
  await click('Update link');
  // Removal asks first: cancelling keeps the link, accepting drops it.
  const renamed = btn('Edit Article → Newsletter: Get the newsletter');
  await renamed.press('Enter');
  // smoke.mjs accepts every confirm, so answer "Cancel" once from inside the page.
  await page.evaluate(() => {
    const real = window.confirm;
    window.confirm = () => ((window.confirm = real), false);
  });
  await click('Remove link');
  await page.keyboard.press('Escape');
  // CSS, not getByRole: a closed dialog is already "gone" to roles before Studio unmounts it.
  await page.locator('dialog').waitFor({ state: 'detached' });
  await renamed.press('Enter');
  await click('Remove link');
  await renamed.waitFor({ state: 'detached' });
  await click('Undo');
  await renamed.waitFor();
  // Undo the rename too: the test flow below follows "Join newsletter".
  await click('Undo');
  await edge.waitFor();
  await click('Open Home');
  await click('Phone');
  await page.getByRole('button', { name: 'Desktop', exact: true }).click();
  await page.getByText('Loading stories…').waitFor({ state: 'hidden' });
  await shot('pbEditor');
  await click('Templates');
  await click('Three experiences');
  await click('Insert section');
  await page.locator('.canvas').getByText('Tea and craft',{exact:true}).waitFor();
  await click('Undo');
  await click('Redo');
  await page.locator('.canvas').getByText('First light',{exact:true}).waitFor();
  await click('Undo');
  await click('Templates');
  await page.getByRole('dialog').getByRole('button',{name:'Pages',exact:true}).click();
  await shot('website-templates');
  await click('Create connected page');
  await page.locator('.canvas').getByText('Walk the river before breakfast.').waitFor();
  await click('Undo');
  await click('Checks');
  await page.getByRole('heading',{name:'Accessibility'}).waitFor();
  await page.keyboard.press('Escape');
  await click('Zoom out');
  assert.equal(await btn('Reset zoom').innerText(),'90%');
  await click('Fit');
  await click('Reset zoom');
  await click('Fullscreen');
  await click('Exit fullscreen');

  await click('Pages and layers');
  await page.locator('.work .pages').waitFor({state:'hidden'});
  await click('Pages and layers');
  await btn(/^Hero · /).first().click();
  await click('Phone');
  await page.locator('.tabs').getByRole('button',{name:'Design',exact:true}).click();
  const size=page.getByLabel('Heading size (px)');
  await size.fill('31');
  await size.press('Tab');
  const heading=page.locator('.canvas .heading').first();
  assert.equal(await heading.evaluate(el=>getComputedStyle(el).fontSize),'31px');
  await click('Desktop');
  assert.equal(await size.inputValue(),'');
  await click('Phone');
  assert.equal(await size.inputValue(),'31');
  await click('Reset Phone styles');
  await click('Desktop');
  await click('Ask AI');
  await page.getByLabel('Ask AI',{exact:true}).waitFor();
  await click('Close assistant');

  await click('Theme');
  const stopFonts = await websiteService(page);
  await fontFlow(page, shot);
  await stopFonts();
  const width = () => page.locator('.canvas .site').first().evaluate((el) => el.offsetWidth);
  await page.getByLabel('Page width').selectOption('fixed');
  await page.locator('.canvas .site.own-width').waitFor();
  await page.getByLabel('Page width').selectOption('grow');
  await page.locator('.canvas .site:not(.own-width)').first().waitFor();
  await click('Wide');
  assert.equal(await width(), 1920);
  assert.equal(await btn('Desktop').getAttribute('aria-pressed'), 'false');
  await shot('pbWide');
  await click('Sideways');
  assert.equal(await width(), 844);
  await page.locator('.canvas .site.sideways').waitFor();
  await shot('pbSideways');
  await click('Desktop');
  assert.equal(await btn('Reset zoom').innerText(), '100%');
  await click('Search and sharing');
  await page.getByLabel('Search title').fill('Walks in Kyoto');
  await page.getByLabel('Search title').press('Tab');
  await page.getByRole('group', { name: 'Search result preview' }).getByText('Walks in Kyoto').waitFor();
  const address = page.getByLabel('Web address');
  await address.fill('example.com/shop');
  await address.press('Tab');
  await page.getByRole('alert').getByText('web address without a path').waitFor();
  await address.fill('https://example.com');
  await address.press('Tab');
  await page.getByRole('alert').waitFor({ state: 'detached' });
  await page.getByLabel('Language').selectOption('vi');
  await shot('website-search');
  await checkAccessibility(page);
  await btn('Done').last().click();
  await click('Layout');
  await click('Dark');
  await page.locator('.canvas .band').nth(1).evaluate((el) => {
    if (getComputedStyle(el).color === getComputedStyle(el.nextElementSibling).color)
      throw Error('The dark section keeps dark text');
  });
  await btn(/^Hero · /).first().click();
  await click('Settings');
  await page.getByLabel('Opens').first().selectOption('email');
  await page.getByText('Enter an email address.').waitFor();
  await page.locator('.options input[type=email]').fill('hello@example.com');
  await page.locator('.options input[type=email]').press('Tab');
  await page.getByText('Enter an email address.').waitFor({ state: 'detached' });
  await click('Use page links');
  await page.getByLabel('Banner style').selectOption('cover');
  await page.locator('.canvas .hero.poster').waitFor();
  await shot('website-hero');
  await page.getByLabel('Banner style').selectOption('split');
  await click('Done');
  await click('Reset section style');
  await click('Widgets');
  const category = page.getByLabel('Widget category');
  await category.selectOption('Marketing');
  await click('Favorite FAQ');
  await category.selectOption('Favorites');
  await click('FAQ');
  await page.getByText('How do I get started?', {exact:true}).click();
  await page.getByText('Choose a guide and plan your trip.', {exact:true}).waitFor();
  await click('Undo');
  await category.selectOption('All');
  await click('Flash banner');
  await btn(/^Flash banner · /).first().click();
  await click('Settings');
  const settings = page.locator('.options');
  await settings.getByLabel('Starts (your local time)').fill('2099-01-01T09:00');
  await settings.getByLabel('Starts (your local time)').press('Tab');
  await page.getByText(/^Visitors see this from/).waitFor();
  await settings.getByLabel('Phone', { exact: true }).uncheck();
  await page.getByText(/Hidden on phone/).waitFor();
  await shot('website-flash-banner');
  await click('Undo');
  await click('Undo');
  await click('Undo');
  await click('YouTube');
  await btn(/^YouTube · /).first().click();
  await click('Settings');
  const video = settings.getByLabel('YouTube address');
  await video.fill('https://example.com/film');
  await video.press('Tab');
  await settings.getByRole('alert').waitFor();
  await video.fill('https://youtu.be/dQw4w9WgXcQ');
  await video.press('Tab');
  await page.locator('.canvas .player').waitFor();
  assert.equal(await page.locator('.canvas iframe').count(), 0);
  await click('Undo');
  await click('Undo');
  await click('Undo');
  await click('Carousel');
  await page.locator('.canvas').getByRole('button', { name: 'Next slide' }).click();
  await page.locator('.canvas [data-dot][aria-current]').and(page.getByLabel('Slide 2: Osaka')).waitFor();
  await click('Undo');
  const canvas = page.locator('.canvas');
  await click('Comparison table');
  await btn(/^Comparison table · /).first().click();
  await click('Settings');
  await settings.getByLabel('Columns, one per line').fill('Basic\nPlus\nFull');
  await settings.getByLabel('Columns, one per line').press('Tab');
  await canvas.getByRole('columnheader', { name: 'Full' }).waitFor();
  await shot('website-comparison');
  await click('Undo');
  await click('Undo');
  // The way back to the storyboard has the same name.
  await page.getByRole('button', { name: 'Map', exact: true }).last().click();
  await btn(/^Map · /).first().click();
  await click('Settings');
  await settings.getByLabel('Map link or coordinates').fill('somewhere');
  await settings.getByLabel('Map link or coordinates').press('Tab');
  await page.getByText('Error: Paste a map link').waitFor();
  await click('Dismiss');
  await settings.getByLabel('Map link or coordinates').fill('35.0116, 135.7681');
  await settings.getByLabel('Map link or coordinates').press('Tab');
  await canvas.getByText('Show map', { exact: true }).waitFor();
  assert.equal(await page.locator('.canvas iframe').count(), 0);
  await click('Undo');
  await click('Undo');
  await click('Popup');
  await btn(/^Popup · /).first().click();
  await click('Settings');
  await settings.getByLabel('Opens after (seconds)').fill('5');
  await settings.getByLabel('Opens after (seconds)').press('Tab');
  await canvas.getByText(/after 5 seconds/).waitFor();
  await shot('website-popup');
  await click('Undo');
  await click('Undo');
  await btn(/^Hero · /).first().click();
  await btn('Copy').hover();
  await shot('website-toolbar');
  await click('Animate');
  const quick = page.getByRole('group', { name: 'Animate', exact: true });
  await quick.getByRole('button', { name: 'Zoom', exact: true }).click();
  await page.waitForFunction(() => document.querySelector('.canvas section.active')?.getAnimations().length);
  await quick.getByText('Zoom in when it scrolls into view.').waitFor();
  await quick.getByRole('button', { name: 'Slow', exact: true }).click();
  await quick.getByLabel('Starts when').selectOption('load');
  await quick.getByText('Zoom in when the page opens.').waitFor();
  await shot('website-animate');
  await quick.getByRole('button', { name: 'None', exact: true }).click();
  await quick.getByText('Choose an effect to see it on the page.').waitFor();
  await click('Settings');
  await click('Done');
  assert.equal(await quick.count(), 0, 'settings replace the animation popup');
  await click('Animate');
  await page.keyboard.press('Escape');
  assert.equal(await quick.count(), 0, 'Escape closes the popup');
  for (let i = 0; i < 4; i++) await click('Undo');
  const roots = await page.locator('.canvas .band').count();
  await click('Add content');
  await shot('website-add-content');
  await click('Two columns');
  assert.equal(await page.locator('.canvas .band').count(), roots + 1);
  assert.equal(await page.locator('.canvas .band').last().getByText('Add widget').count(), 0, 'the footer stays last');
  await click('Undo');
  await freeformFlow(page, shot);
  await click('Stats');
  await btn(/^Stats · /).first().click();
  await btn('Animation').click();
  await click('Add animation');
  const moves = page.getByRole('region', { name: 'Animation 1' });
  await moves.getByText('Count up when it scrolls into view.').waitFor();
  await moves.getByLabel('Effect').selectOption('slide');
  await moves.getByLabel('Direction').selectOption('left');
  await shot('website-animation');
  await moves.getByText('Timing').click();
  await moves.getByLabel('Duration (seconds)').fill('3');
  await moves.getByLabel('Duration (seconds)').press('Tab');
  await moves.getByRole('button', { name: 'Play', exact: true }).click();
  await page.waitForFunction(() => document.querySelector('.canvas section.active')?.getAnimations().length);
  await page.getByText('Show only if', { exact: true }).click();
  await page.getByLabel('Computers').last().uncheck();
  await page.getByText('Shown only on phones and tablets.').waitFor();
  await page.getByLabel('Remember returning visitors').last().check();
  await click('Test flow');
  const stats = page.locator('.visit section', { hasText: 'Local guides' });
  await stats.waitFor({ state: 'hidden' });
  const tester = page.getByRole('group', { name: 'View as' });
  await tester.getByLabel('Visitor').selectOption('returning');
  await tester.getByLabel('Less motion').uncheck();
  await tester.getByLabel('Screen').selectOption('Phone');
  await stats.scrollIntoViewIfNeeded();
  await page.waitForFunction(() =>
    [...document.querySelectorAll('.visit section')].some((s) => s.getAnimations().length)
  );
  await shot('website-view-as');
  await tester.getByLabel('Less motion').check();
  await stats.waitFor();
  assert.equal(await stats.evaluate((s) => s.getAnimations().length), 0);
  await click('Exit preview');
  // Widget, animation, effect, direction, duration, condition and marker.
  for (let i = 0; i < 7; i++) await click('Undo');
  await click('Widgets');
  await click('JSON');
  await click('Preview widget');
  await click('Insert widget');
  await page.getByRole('heading', {name:'What we offer'}).waitFor();
  await click('Undo');
  await click('Starters');
  await click('Company');
  await page.locator('.canvas [data-form]').waitFor();
  await click('Undo');
  await click('Header');
  await click('Header · 3');
  await click('Settings');
  await click('Share across pages');
  await click('Apply shared component');
  await click('Detach');
  await click('Undo');
  await click('Undo');
  await click('Undo');
  await click('Signup');
  await click('Signup · 3');
  await click('Settings');
  await click('Done');
  await page.locator('.canvas input[type=email]').fill('reader@example.com');
  await page.locator('.canvas form button').click();
  await page.getByText('Preview only. Nothing was sent.').waitFor();
  await click('Undo');
  await click('Collection list');
  await click('Collection list · 3');
  await click('Settings');
  await page.getByLabel('Title field').waitFor();
  await click('Done');
  await page.getByLabel('Search content').fill('Kyoto');
  await page.locator('.canvas form button').click();
  await click('Undo');
  await click('HTML and CSS');
  await page.frameLocator('.canvas iframe').getByText('Studio notes').waitFor();
  assert.equal(await page.locator('.canvas iframe').getAttribute('sandbox'), '');
  await click('Undo');
  await click('Animated drawing');
  const drawn = page.getByRole('img', { name: 'Animated drawing', exact: true });
  await drawn.waitFor();
  assert.ok(await drawn.evaluate((img) => img.decode().then(() => img.naturalWidth > 0)));
  await click('Animated drawing · 3');
  await click('Settings');
  await shot('drawing-settings');
  const source = page.getByLabel('SVG source');
  await source.fill('<svg viewBox="0 0 9 9"><script>alert(1)</script></svg>');
  await source.blur();
  await page.getByRole('alert').filter({ hasText: 'script' }).waitFor();
  await shot('drawing-refused');
  await source.fill('<svg viewBox="0 0 9 3"><title>Bar</title><rect width="9" height="3"/></svg>');
  await source.blur();
  await page.getByRole('alert').filter({ hasText: 'script' }).waitFor({ state: 'detached' });
  assert.equal(await drawn.evaluate((img) => img.decode().then(() => img.naturalWidth / img.naturalHeight)), 3);
  await click('Done');
  await click('Undo');
  await click('Undo');
  await shot('catalog');

  const mode = page.getByLabel('Editing tools');
  assert.equal(await mode.inputValue(), 'A');
  await click('Layout');
  await page.getByLabel('Column widths').fill('3 6 3');
  await click('Add grid');
  await btn('Heading').dragTo(page.locator('.site .grid .cell').nth(3));
  await click('Settings');
  await page.locator('.options input').first().fill('A new day');
  await click('Done');
  await mode.selectOption('C');
  await click('Heading · 3');
  assert.equal(await btn('Copy').count(), 0);
  await mode.selectOption('B');
  await click('Heading · 3');
  await page.locator('.options').waitFor();
  await shot('lwSettings');
  await page.keyboard.press('Escape');
  await mode.selectOption('A');
  await btn('Heading · 3').dragTo(page.locator('.site .grid .cell').nth(4));
  await page.locator('.site .grid .cell').nth(4).getByText('A new day').waitFor();
  await click('Move section 3 up');
  await click('Undo');
  await click('Layout');
  await click('Move grid up');
  await click('Undo');
  await click('Heading · 3');
  await click('Settings');
  await page.getByText('Position and library', { exact: true }).click();
  await page.getByLabel('Template name').fill('Story heading');
  await click('Save to library');
  await click('Layout');
  await btn('6 / 6').dragTo(page.locator('.site .grid .cell').nth(3));
  const nested = page.locator('.site .grid .grid');
  const grip = nested.locator('.grip');
  await grip.press('ArrowRight');
  assert.match(await nested.locator('.slot').first().innerText(), /7\/12/);
  const box = await grip.boundingBox();
  assert.ok(box);
  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - 25, y, { steps: 4 });
  await page.mouse.up();
  const widths = await nested.locator('.slot').allInnerTexts();
  const tracks = widths.map(t => Number(t.match(/(\d+)\/12/)[1]));
  assert.ok(tracks[0] < 7);
  assert.equal(tracks[0] + tracks[1], 12);
  await click('Widgets');
  await btn('Story heading').dragTo(nested.locator('.cell').first());
  await nested.getByText('A new day').waitFor();
  await shot('lwNested');
  await page.getByRole('textbox', { name: 'Heading 2' }).fill('Spring in Kyoto');
  await click('Move section 3 up');
  await click('Undo');
  await btn(/^Hero · /).first().click();
  await click('Phone');
  await page.locator('.tabs').getByRole('button',{name:'Design'}).click();
  await size.fill('29');
  await size.press('Tab');
  await click('Desktop');
  await click('Map');
  await click('Test flow');
  for (const label of ['Explore guides', 'Read article', 'Join newsletter', 'Continue']) await page.locator('.visit').getByRole('button', { name: label, exact: true }).first().click();
  await page.getByRole('heading', { name: 'Thank you', exact: true }).waitFor();
  await click('Exit preview');
  await connectionsFlow(page, shot);
  await click('Save draft');
  const stop = live && (await websiteService(page));
  await customCodeFlow(page, shot, live);
  await codeFlow(page, shot, live);
  await click('Save draft');
  await click('Publish');
  await page.getByRole('heading', { name: 'Publish My website', level: 1 }).waitFor();
  await page.getByRole('region', { name: 'Checks' }).getByText('Pages and links').waitFor();
  await page.getByText('Checking as a visitor…').waitFor({ state: 'detached' });
  await checkAccessibility(page);
  await shot('pbPublish');
  await engineFlow(page, shot);
  await appFlow(page, shot);
  if (live) await serverFlow(page, shot);
  if (live) await cloudFlow(page, shot);
  // Lists that visitors cannot read stop publishing until they are allowed or removed.
  const drop = page.getByRole('button', { name: /^Remove the widget/ });
  if (await drop.count()) {
    if (live) await page.getByRole('button', { name: /^Fix \d+ items? to publish$/ }).waitFor();
    await drop.first().click();
    await page.getByText('Removed from the website.').first().waitFor();
  }
  // A browser loads the fonts that the owner added, so visitors need them too.
  if (live) {
    await click('Let visitors load fonts');
    await page.getByText('Visitors can load your fonts.').waitFor();
  }
  // Outside code waits for someone who can publish.
  const code = page.getByRole('region', { name: 'Checks' });
  if (live) {
    await btn('Review 1 item to publish').waitFor();
    await code.getByText('Code address').last().click();
    assert.equal(await code.getByText('New', { exact: true }).count(), 6);
    await code.getByText('Home, end of the page, right away.').waitFor();
    await code.getByText('Code', { exact: true }).last().click();
    await code.getByText('https://connect.facebook.net/en_US/fbevents.js').waitFor();
    await checkAccessibility(page);
    await shot('website-outside-code');
    await code.getByLabel(/I know this code/).check();
    await click('Publish without outside code');
    await page.getByRole('dialog', { name: 'Publish without outside code?' }).getByRole('button', { name: 'Cancel' }).click();
  } else await code.getByText('An administrator reviews this before it goes live.').waitFor();
  await click(live ? 'Publish website' : 'Approve changes');
  await page.getByText(live ? 'Version 1 is published.' : /^Approved\. Visitors see it/).waitFor();
  await page.getByRole('link', { name: live ? 'Open website' : 'Public site' }).waitFor();
  await checkAccessibility(page);
  await shot('pbLive');
  await click('Back to websites');
  await page
    .getByRole('button', { name: /My website/ })
    .first()
    .click();
  await click('Open Home');
  await page.locator('.site .grid .grid').getByText('A new day').waitFor();
  await btn('Story heading').waitFor();
  await click('Phone');
  assert.equal(await heading.evaluate(el=>getComputedStyle(el).fontSize),'29px');
  await click('Desktop');
  assert.equal(await page.getByRole('textbox', { name: 'Heading 4' }).innerText(), 'Spring in Kyoto');
  await page.getByRole('textbox', { name: 'Heading 4' }).fill('Changed draft');
  await page.getByText(/^Saved \d/).waitFor({timeout:10000});
  await page.getByLabel('Autosave').uncheck();
  await click('Undo');
  assert.equal(await page.getByRole('textbox', { name: 'Heading 4' }).innerText(), 'Spring in Kyoto');
  await click('Redo');
  await click('Publish');
  if (live) {
    await page.getByRole('region', { name: 'Changes' }).getByText('1 change to publish').waitFor();
    await appOffFlow(page, shot);
    // Outside code can go off without the changes in the draft.
    await click('Turn off now');
    await shot('website-code-off');
    await page.getByRole('dialog', { name: 'Turn off outside code now?' }).getByRole('button', { name: 'Turn off' }).click();
    await page.getByText('Outside code is off. Visitors get the website without it from now on.').waitFor();
    await checkAccessibility(page);
    await page.getByLabel(/I know this code/).check();
  }
  await btn(live ? 'Publish changes' : 'Approve changes').waitFor();
  if (live) await formFlow(page, shot);
  if (stop) await stop();
  await click('Back to websites');
  if (live) await deleteFlow(page, shot);
  await page.getByRole('link', { name: /Contentera/ }).click();
  await page.getByRole('group', { name: 'Portal' }).waitFor();
}

// Exercise the generation wizard with deterministic local-model frames and real site storage.
export async function generatorFlow(page, origin) {
  const endpoint = '**/agent/model';
  const btn = (name) => page.getByRole('button', {name,exact:true}).first();
  let requests = 0;
  const headers = { 'Access-Control-Allow-Origin': origin, 'Access-Control-Allow-Headers': 'authorization,content-type' };
  await page.route(endpoint, async route => {
    const method = route.request().method();
    if (method === 'OPTIONS') return route.fulfill({status:204,headers});
    if (method === 'GET') return route.fulfill({headers,json:{model:'website fixture'}});
    const input = route.request().postDataJSON();
    const context = JSON.parse(input.messages[0].content[0].text);
    requests++;
    const data = context.page ? {
      headline: 'Welcome to '+context.page.name, intro: context.page.goal, style: 'reverse',
      rows:[{background:'surface',spans:[6,6],widgets:['City','Forest'].map(heading=>({kind:'Card',heading,text:'A local guide'}))}]
    } : {name:'Cedar Trails',pages:['Home','Guides','About'].map(name=>({name,goal:'Explore '+name}))};
    const frames = [{type:'content_block_delta',delta:{type:'text_delta',text:JSON.stringify(data)}},{type:'message_stop'}];
    await route.fulfill({headers,contentType:'text/event-stream',body:frames.map(e=>'data: '+JSON.stringify(e)+'\n\n').join('')});
  });
  try {
    await page.getByRole('link',{name:'Website Studio'}).click();
    await page.locator('#brief').fill('Build a walking guide.');
    await btn('Create site plan').click();
    await page.getByLabel('Main button').first().selectOption({label:'About'});
    await btn('Generate website').click();
    await btn('Open in Studio').waitFor();
    await btn('Phone preview').click();
    await page.locator('.preview .phone').waitFor();
    await btn('Regenerate this page').click();
    await btn('Open in Studio').waitFor();
    assert.equal(requests,5);
    await btn('Open in Studio').click();
    await btn('Open Home').click();
    await page.getByRole('textbox',{name:'Heading 2',exact:true}).fill('A hand-edited headline');
    await btn('Map').click();
    await btn('Test flow').click();
    await page.locator('.visit').getByRole('button',{name:'About',exact:true}).first().click();
    await page.getByRole('heading',{name:'Welcome to About'}).waitFor();
    const visitor = page.locator('.visit');
    const originalSize = page.viewportSize();
    await page.setViewportSize({width:390,height:660});
    for (const action of ['Back', 'Start over']) {
      await visitor.evaluate(el => el.scrollTop = el.scrollHeight);
      assert.ok(await visitor.evaluate(el => el.scrollTop > 0));
      await btn(action).click();
      assert.equal(await visitor.evaluate(el => el.scrollTop), 0, action);
      await page.locator('.visit').getByRole('button',{name:'About',exact:true}).first().click();
    }
    await page.setViewportSize(originalSize);
    await btn('Exit preview').click();
    await btn('Save draft').click();
    await btn('Back to websites').click();
    await page.getByRole('button',{name:/Cedar Trails/}).first().click();
    await btn('Open Home').click();
    await page.getByText('A hand-edited headline',{exact:true}).waitFor();
    await btn('Back to websites').click();
    await page.getByRole('link',{name:/Contentera/}).click();
    await page.getByRole('group',{name:'Portal'}).waitFor();
  } finally {
    await page.unroute(endpoint);
  }
}
