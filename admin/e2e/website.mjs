import assert from 'node:assert/strict';
export async function websiteFlow(page, shot) {
  const btn = (name) => page.getByRole('button', { name, exact: true });
  const click = (name) => btn(name).first().click();
  await click('Preview setup');
  await click('Create website collection');
  await click('＋ Start manually');
  await click('Open storyboard');
  await btn('Open Home').waitFor();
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
  await click('✦ Ask AI');
  await page.getByLabel('Ask AI',{exact:true}).waitFor();
  await click('Close assistant');

  await click('Theme');
  await page.getByLabel('Heading font').selectOption('Verdana');
  await page.getByLabel('Body font').selectOption('Inter');
  await click('Layout');
  await click('Dark');
  await page.locator('.canvas .band').nth(1).evaluate((el) => {
    if (getComputedStyle(el).color === getComputedStyle(el.nextElementSibling).color)
      throw Error('The dark section keeps dark text');
  });
  await btn(/^Hero · /).first().click();
  await click('⚙ Settings');
  await page.getByLabel('Opens').first().selectOption('email');
  await page.getByText('Enter an email address.').waitFor();
  await page.locator('.options input[type=email]').fill('hello@example.com');
  await page.locator('.options input[type=email]').press('Tab');
  await page.getByText('Enter an email address.').waitFor({ state: 'detached' });
  await click('Use page links');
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
  await click('JSON');
  await click('Preview widget');
  await click('Insert widget');
  await page.getByRole('heading', {name:'What we offer'}).waitFor();
  await click('Undo');
  await click('Starters');
  await click('Company');
  await page.getByText('Choose a response collection in Settings.').waitFor();
  await click('Undo');
  await click('Header');
  await click('Header · 3');
  await click('⚙ Settings');
  await click('Share across pages');
  await click('Apply shared component');
  await click('Detach');
  await click('Undo');
  await click('Undo');
  await click('Undo');
  await click('Signup');
  await click('Signup · 3');
  await click('⚙ Settings');
  await page.getByLabel('Response collection').selectOption({label:'articles'});
  await click('Done');
  await page.locator('.canvas input[type=email]').fill('reader@example.com');
  await page.locator('.canvas input[type=checkbox]').check();
  await page.locator('.canvas form button').click();
  await page.getByText('Preview only. No response was sent.').waitFor();
  await click('Undo');
  await click('Undo');
  await click('Collection list');
  await click('Collection list · 3');
  await click('⚙ Settings');
  await page.getByLabel('Title field').waitFor();
  await click('Done');
  await page.getByLabel('Search content').fill('Kyoto');
  await page.locator('.canvas form button').click();
  await click('Undo');
  await click('HTML and CSS');
  await page.frameLocator('.canvas iframe').getByText('Studio notes').waitFor();
  assert.equal(await page.locator('.canvas iframe').getAttribute('sandbox'), '');
  await click('Undo');
  await shot('catalog');

  const mode = page.getByLabel('Editing tools');
  assert.equal(await mode.inputValue(), 'A');
  await click('Layout');
  await page.getByLabel('Column widths').fill('3 6 3');
  await click('Add grid');
  await btn('Heading').dragTo(page.locator('.grid .cell').nth(3));
  await click('⚙ Settings');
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
  await btn('Heading · 3').dragTo(page.locator('.grid .cell').nth(4));
  await page.locator('.grid .cell').nth(4).getByText('A new day').waitFor();
  await click('Move section 3 up');
  await click('Undo');
  await click('Layout');
  await click('Move grid up');
  await click('Undo');
  await click('Heading · 3');
  await click('⚙ Settings');
  await page.getByLabel('Template name').fill('Story heading');
  await click('Save to library');
  await click('Layout');
  await btn('6 / 6').dragTo(page.locator('.grid .cell').nth(3));
  const nested = page.locator('.grid .grid');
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
  await click('← Map');
  await click('▷ Test flow');
  for (const label of ['Explore guides', 'Read article', 'Join newsletter', 'Continue']) await page.locator('.visit').getByRole('button', { name: label, exact: true }).first().click();
  await page.getByRole('heading', { name: 'Thank you', exact: true }).waitFor();
  await click('Exit preview');
  await click('Save draft');
  await click('Review');
  await click('Publish website');
  await page.getByRole('link', { name: 'Public site' }).waitFor();
  await click('Back to websites');
  await page
    .getByRole('button', { name: /My website/ })
    .first()
    .click();
  await click('Open Home');
  await page.locator('.grid .grid').getByText('A new day').waitFor();
  await btn('Story heading').waitFor();
  await click('Phone');
  assert.equal(await heading.evaluate(el=>getComputedStyle(el).fontSize),'29px');
  await click('Desktop');
  assert.equal(await page.getByRole('textbox', { name: 'Heading 2' }).innerText(), 'Spring in Kyoto');
  await page.getByRole('textbox', { name: 'Heading 2' }).fill('Changed draft');
  await page.getByText(/^Saved \d/).waitFor({timeout:10000});
  await page.getByLabel('Autosave').uncheck();
  await click('Undo');
  assert.equal(await page.getByRole('textbox', { name: 'Heading 2' }).innerText(), 'Spring in Kyoto');
  await click('Redo');
  await click('Review');
  await page.getByRole('dialog').getByText('Changed draft', { exact: true }).waitFor();
  await page.getByRole('dialog').getByText('Spring in Kyoto', { exact: true }).waitFor();
  await page.keyboard.press('Escape');
  await click('Back to websites');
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
      headline: 'Welcome to '+context.page.name, intro: context.page.goal, width: 8,
      rows:[{spans:[6,6],widgets:['City','Forest'].map(heading=>({kind:'Card',heading,text:'A local guide'}))}]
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
    await btn('← Map').click();
    await btn('▷ Test flow').click();
    await page.locator('.visit').getByRole('button',{name:'About',exact:true}).first().click();
    await page.getByRole('heading',{name:'Welcome to About'}).waitFor();
    const visitor = page.locator('.visit');
    const originalSize = page.viewportSize();
    await page.setViewportSize({width:390,height:660});
    for (const action of ['← Back', 'Start over']) {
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
