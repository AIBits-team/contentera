import { launch, button, ensure, note, snapshot, inspect, origin, DriverError } from './browser.mjs';
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const summary = (s, after = 0) => ({
  runId: s.id,
  revision: s.revision,
  mode: s.mode,
  phase: s.phase,
  view: s.view,
  brand: s.brand,
  pages: s.plan,
  completed: s.completed,
  status: s.status,
  modelRequests: s.requests,
  failedStages: s.failures ?? 0,
  blockedWrites: s.blocked,
  browserErrors: s.errors,
  lastEvent: s.seq,
  events: s.events.filter((e) => e.id > after).slice(-30)
});
function pageIndex(s, n) {
  ensure(n >= 1 && n <= s.labels.length, 'Unknown page number.');
  return n - 1;
}
async function board(s) {
  if (s.view === 'visitor') {
    await button(s.page, 'Exit preview').click();
    s.view = s.previous;
  }
  if (s.view === 'editor') {
    await button(s.page, '← Map').click();
    s.view = 'storyboard';
  }
  ensure(s.view === 'storyboard', 'Open Studio first.');
}
async function control(s, a) {
  const p = s.page;
  switch (a.action) {
    case 'cancel':
      await s.browser.close();
      s.phase = 'canceled';
      s.view = 'closed';
      return;
    case 'pause':
      ensure(s.phase === 'generating', 'Expected a generating run.');
      await button(p, 'Pause').click();
      break;
    case 'resume':
      ensure(['paused', 'failed'].includes(s.phase), 'Expected paused or failed.');
      await button(p, s.labels.length ? 'Resume generation' : 'Create site plan').click();
      break;
    case 'regenerate':
    case 'preview':
      ensure(s.phase === 'ready', 'Wait for completed pages.');
      s.current = pageIndex(s, a.page);
      await p.locator('.wizard button[aria-pressed]').nth(s.current).click();
      if (a.action === 'regenerate') await button(p, 'Regenerate this page').click();
      break;
    case 'openStudio':
      ensure(s.phase === 'ready', 'Wait for completed pages.');
      await button(p, 'Open in Studio').click();
      await p.locator('.board').waitFor();
      s.view = 'storyboard';
      s.phase = 'editing';
      break;
    case 'board':
      await board(s);
      break;
    case 'editPage': {
      const i = pageIndex(s, a.page);
      await board(s);
      await button(p.locator('.board'), 'Open ' + s.labels[i]).click();
      await p.locator('.canvas .site').waitFor();
      s.view = 'editor';
      s.current = i;
      break;
    }
    case 'visit':
      ensure(['storyboard', 'editor'].includes(s.view), 'Open Studio first.');
      s.previous = s.view;
      if (s.view === 'storyboard') s.current = 0;
      await button(p, '▷ Test flow').click();
      await p.locator('.visit .site').waitFor();
      s.view = 'visitor';
      break;
  }
}
async function plan(s, a) {
  ensure(s.phase === 'awaiting_approval', 'Wait for the editable plan.');
  const w = s.page.locator('.wizard');
  if (a.name) await w.getByLabel('Website name').fill(a.name);
  for (const patch of a.changes ?? []) {
    const node = w.locator('.node').nth(pageIndex(s, patch.page));
    if (patch.name) await node.getByLabel('Page name').fill(patch.name);
    if (patch.goal) await node.getByLabel('Purpose').fill(patch.goal);
    if (patch.destination) {
      ensure(patch.destination !== patch.page, 'Choose another page.');
      const idx = pageIndex(s, patch.destination);
      await node.locator('select').selectOption({ index: idx + (patch.destination < patch.page ? 1 : 0) });
    }
  }
  if (a.accent) {
    if (!(await w.locator('details input[type=color]').first().isVisible()))
      await w.locator('summary').click();
    await w.locator('details input[type=color]').first().fill(a.accent);
  }
  await snapshot(s);
  if (a.approve) {
    const labels = s.labels.map((n) => n.trim().toLowerCase());
    ensure(new Set(labels).size === labels.length && labels.every(Boolean), 'Use distinct page names.');
    await button(w, 'Generate website').click();
  }
}
async function edit(s, a) {
  ensure(s.view === 'editor', 'Select editPage first.');
  const canvas = s.page.locator('.canvas');
  const at = async (q, n) => {
    const loc = canvas.locator(q);
    ensure(n >= 1 && n <= (await loc.count()), 'Inspect the desktop editor for valid element numbers.');
    return loc.nth(n - 1);
  };
  if (a.action === 'undo') {
    await button(s.page, 'Undo').click();
    return;
  }
  if (a.action === 'resize') {
    ensure(a.tracks, 'Specify a nonzero track count.');
    const grip = await at('.grip', a.divider);
    for (let i = 0; i < Math.abs(a.tracks); i++) await grip.press(a.tracks > 0 ? 'ArrowRight' : 'ArrowLeft');
    return;
  }
  const selector = await at('section .selector', a.widget);
  if (a.action === 'drag') {
    await selector.dragTo(await at('.cell', a.cell));
    return;
  }
  ensure(a.text, 'Specify text to enter.');
  const box = selector
    .locator('..')
    .getByRole('textbox', {
      name: a.action === 'heading' ? 'Heading ' + a.widget : 'Description ' + a.widget,
      exact: true
    });
  ensure((await box.count()) === 1, 'This widget has no matching inline field.');
  await box.fill(a.text);
  await box.blur();
  ensure((await box.innerText()).trim() === a.text.trim(), 'The editor did not accept this value.');
}
async function follow(s, a) {
  ensure(s.view === 'visitor', 'Use visit first.');
  const name = s.labels[pageIndex(s, a.page)];
  const visit = s.page.locator('.visit');
  if (a.via === 'menu') {
    const menu = visit
      .locator('summary')
      .filter({ hasText: /^Menu$/ })
      .first();
    if ((await menu.isVisible()) && !(await button(visit, name).first().isVisible())) await menu.click();
  }
  const target = button(visit, name + (a.via === 'button' ? ' →' : ''))
    .filter({ visible: true })
    .first();
  ensure(await target.isVisible(), 'No matching visible destination.');
  await target.click();
  const trail = await visit.locator('.tools small').innerText();
  ensure(trail.endsWith(' → ' + name), 'Visitor did not reach the requested page.');
  s.current = a.page - 1;
  return { trail };
}
export class Sessions {
  constructor() {
    this.queue = Promise.resolve();
    this.timer = setInterval(() => {
      const s = this.run;
      if (s && Date.now() - s.last > 900000) void this.close();
    }, 30000);
    this.timer.unref();
  }
  async close() {
    const s = this.run;
    this.run = null;
    if (s) await s.browser.close().catch(() => {});
  }
  call(name, args) {
    const task = this.queue.then(() => this.execute(name, args));
    this.queue = task.catch(() => {});
    return task;
  }
  async execute(name, a) {
    if (name === 'studio_preflight') {
      const s = await launch('live');
      try {
        return {
          target: origin,
          studio: true,
          model: s.model,
          localAI: s.available,
          canPersist: false,
          profiles: ['live', 'fixture', 'retry-fixture']
        };
      } finally {
        await s.browser.close();
      }
    }
    if (name === 'studio_start') {
      if (this.run?.startId === a.operationId) {
        ensure(this.run.startArgs === JSON.stringify(a), 'Operation ID conflict.');
        return this.run.initial;
      }
      ensure(!this.run, 'Finish the active run first.');
      const s = await launch(a.mode);
      try {
        ensure(s.available, 'Local AI unavailable. Check the configured model and test user.');
        await s.page.locator('#brief').fill(a.brief);
        await button(s.page, 'Create site plan').click();
        s.startId = a.operationId;
        s.startArgs = JSON.stringify(a);
        this.run = s;
        await snapshot(s);
        s.initial = summary(s);
        return s.initial;
      } catch (e) {
        this.run = null;
        await s.browser.close();
        throw e;
      }
    }
    if (name === 'studio_finish' && this.report?.runId === a.runId) return this.report;
    const s = this.run;
    ensure(s && s.id === a.runId, 'Unknown or expired run.');
    s.last = Date.now();
    if (name === 'studio_finish') {
      note(s, 'finished');
      this.report = summary(s);
      await this.close();
      return this.report;
    }
    if (a.operationId) {
      const cached = s.operations.get(a.operationId);
      if (cached) {
        ensure(cached.key === JSON.stringify([name, a]), 'Operation ID conflict.');
        if (cached.error) throw cached.error;
        return cached.result;
      }
      ensure(s.revision === a.expectedRevision, 'Stale revision. Call studio_status first.');
    }
    ensure(s.view !== 'closed' && s.browser.isConnected(), 'Session lost or canceled. Finish the run.');
    await snapshot(s);
    if (name === 'studio_status') {
      const end = Date.now() + a.waitMs;
      while (s.seq <= a.afterEvent && Date.now() < end) {
        await sleep(200);
        await snapshot(s);
      }
      return summary(s, a.afterEvent);
    }
    if (name === 'studio_inspect' || name === 'studio_check') {
      ensure(s.view !== 'wizard' || s.completed > 0, 'No completed preview yet.');
      const { info, scope } = await inspect(s, a.viewport);
      if (name === 'studio_inspect') {
        const image = a.screenshot
          ? (await scope.screenshot({
              type: 'jpeg',
              quality: 72,
              // A full site capture must escape the Studio scroll panes and sticky controls.
              style: `
                :is(.visit,.canvas,.wizard .preview):has(.site),
                :has(:is(.visit,.canvas,.wizard .preview) .site) { overflow: visible !important; }
                :is(.visit,.canvas) > .tools { visibility: hidden !important; }
              `
            })).toString('base64')
          : undefined;
        return { ...summary(s, s.seq), viewport: a.viewport, info, image };
      }
      const checks = {
        noOverflow: !info.overflow,
        noBrowserErrors: s.errors === 0,
        noBlockedWrites: s.blocked === 0,
        gridTotals: info.grids.length
          ? info.grids.every(
              (g) =>
                g.spans.every((v) => Number.isInteger(v) && v > 0) &&
                g.spans.reduce((x, y) => x + y, 0) === 12
            )
          : null
      };
      if (a.contains) checks.contains = info.text.includes(a.contains);
      if (a.pageCount) checks.pageCount = s.labels.length === a.pageCount;
      return {
        revision: s.revision,
        viewport: a.viewport,
        checks,
        passed: Object.values(checks).every((v) => v === true)
      };
    }
    ensure(s.operations.size < 300, 'Run operation limit reached. Finish the run.');
    const cache = { key: JSON.stringify([name, a]) };
    s.operations.set(a.operationId, cache);
    s.revision++;
    try {
      let extra = {};
      if (name === 'studio_plan') await plan(s, a);
      else if (name === 'studio_control') await control(s, a);
      else if (name === 'studio_follow') extra = await follow(s, a);
      else if (name === 'studio_edit') {
        const before = await s.page.locator('.canvas .site').innerText();
        await edit(s, a);
        extra = { changed: before !== (await s.page.locator('.canvas .site').innerText()) };
      } else throw new DriverError('Unknown tool.');
      note(s, a.action ?? name);
      await snapshot(s);
      cache.result = { ...summary(s, s.seq - 1), ...extra };
      return cache.result;
    } catch (e) {
      cache.error =
        e instanceof DriverError ? e : new DriverError('UI operation failed. Inspect the current state.');
      throw cache.error;
    }
  }
}
