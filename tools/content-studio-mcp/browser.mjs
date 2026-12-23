import { chromium } from 'playwright-core';
import { existsSync } from 'node:fs';
import { randomUUID } from 'node:crypto';

export const origin = 'http://localhost:8081';
export const button = (scope, name) => scope.getByRole('button', { name, exact: true });
export const widths = { desktop: 1440, tablet: 768, phone: 390 };
export function permitted(url, method) {
  const u = new URL(url);
  if (u.origin !== origin || u.username || u.password) return false;
  if (method === 'POST')
    return ['/api/auth/login', '/api/auth/logout', '/api/auth/refresh', '/api/agent/model'].includes(
      u.pathname
    );
  if (method !== 'GET') return false;
  return (
    [
      '/',
      '/website',
      '/login',
      '/home',
      '/favicon.ico',
      '/api/users/me',
      '/api/schema',
      '/api/agent/model',
      '/api/items/studio_sites',
      '/api/change-sets/events'
    ].includes(u.pathname) || u.pathname.startsWith('/_app/')
  );
}
export function fixture(body, invalid) {
  const data = JSON.parse(body.messages[0].content[0].text);
  const output = !data.page
    ? {
        name: 'Studio fixture',
        theme: { accent: '#245340' },
        pages: ['Home', 'Tours', 'About'].map((name) => ({ name, goal: 'Explore ' + name }))
      }
    : invalid
      ? { rows: [] }
      : {
          headline: 'Welcome to ' + data.page.name,
          intro: data.page.goal,
          width: 7,
          next: data.destinations[0],
          rows: [
            {
              spans: [6, 6],
              widgets: ['Mountains', 'Rivers'].map((heading) => ({
                kind: 'Card',
                heading,
                text: 'A local guide'
              }))
            }
          ]
        };
  return [
    { type: 'content_block_delta', delta: { type: 'text_delta', text: JSON.stringify(output) } },
    { type: 'message_stop' }
  ]
    .map((e) => 'data: ' + JSON.stringify(e) + '\n\n')
    .join('');
}
export class DriverError extends Error {}
export function ensure(ok, message) {
  if (!ok) throw new DriverError(message);
}
export function note(s, type, detail = {}) {
  s.events.push({ id: ++s.seq, ms: Date.now() - s.started, type, ...detail });
  if (s.events.length > 200) s.events.shift();
}
export async function launch(mode) {
  const { STUDIO_EMAIL: email, STUDIO_PASSWORD: password } = process.env;
  ensure(email && password, 'Set STUDIO_EMAIL and STUDIO_PASSWORD in the server environment.');
  const browser = await openChrome();
  try {
    const context = await browser.newContext({
      viewport: { width: 1440, height: 940 },
      serviceWorkers: 'block',
      acceptDownloads: false
    });
    const page = await context.newPage();
    page.setDefaultTimeout(6000);
    const s = {
      browser,
      page,
      mode,
      id: randomUUID(),
      revision: 0,
      events: [],
      seq: 0,
      started: Date.now(),
      last: Date.now(),
      phase: 'starting',
      operations: new Map(),
      blocked: 0,
      errors: 0,
      requests: 0,
      completed: 0,
      labels: [],
      view: 'wizard',
      current: 0
    };
    context.on('page', (popup) => void popup.close().catch(() => {}));
    await context.routeWebSocket('**/*', (ws) => ws.close());
    await context.route('**/*', async (route) => {
      const req = route.request(),
        url = new URL(req.url());
      if (!permitted(url.href, req.method())) {
        if (req.method() !== 'GET') {
          s.blocked++;
          note(s, 'blocked_request');
        }
        return route.abort();
      }
      if (url.pathname === '/api/agent/model') {
        if (req.method() === 'POST') {
          note(s, 'inference_request', { number: ++s.requests });
          if (mode !== 'live')
            return route.fulfill({
              contentType: 'text/event-stream',
              body: fixture(req.postDataJSON(), mode === 'retry-fixture' && [2, 3].includes(s.requests))
            });
        } else if (mode !== 'live') return route.fulfill({ json: { model: mode } });
      }
      return route.continue();
    });
    page.on('pageerror', () => {
      s.errors++;
      note(s, 'browser_error');
    });
    page.on('response', (res) => {
      if (res.url() === origin + '/api/agent/model' && res.request().method() === 'POST')
        note(s, 'model_http', { status: res.status() });
    });
    page.on('dialog', (d) => void (d.type() === 'confirm' ? d.accept() : d.dismiss()).catch(() => {}));
    await page.goto(origin + '/website', { waitUntil: 'domcontentloaded' });
    ensure(new URL(page.url()).origin === origin, 'Unexpected login origin.');
    await page.getByLabel('Email', { exact: true }).fill(email);
    await page.getByLabel('Password', { exact: true }).fill(password);
    await page.getByTestId('login-submit').click();
    await page.locator('#brief,[data-testid=login-error]').first().waitFor();
    ensure(await page.locator('#brief').isVisible(), 'Login failed or Studio is not enabled.');
    await page.locator('.wizard .banner small').filter({ hasNotText: 'Checking' }).waitFor();
    s.available = await button(page, 'Create site plan').isVisible();
    s.model = (await page.locator('.wizard .banner small').innerText()).slice(0, 120);
    return s;
  } catch (e) {
    await browser.close();
    throw e;
  }
}
export async function snapshot(s) {
  if (s.view !== 'wizard') return;
  const data = await s.page.locator('.wizard').evaluate((el) => {
    const read = (q) => el.querySelector(q);
    const has = (t) => [...el.querySelectorAll('button')].some((b) => b.textContent.trim() === t);
    const plan = [...el.querySelectorAll('.node')].map((n, i) => ({
      page: i + 1,
      name: n.querySelectorAll('input')[0].value,
      goal: n.querySelectorAll('input')[1].value,
      destination: n.querySelector('select').selectedOptions[0]?.textContent.trim()
    }));
    const progress = read('progress');
    return {
      plan,
      brand: plan.length ? read('input').value : undefined,
      completed: progress?.value ?? 0,
      total: progress?.max ?? plan.length,
      phase: read('[role=alert]')
        ? 'failed'
        : has('Open in Studio')
          ? 'ready'
          : has('Resume generation')
            ? 'paused'
            : has('Pause')
              ? 'generating'
              : plan.length
                ? 'awaiting_approval'
                : 'planning',
      status: read('[role=status]')?.textContent.trim().slice(0, 140)
    };
  });
  if (data.plan.length) {
    s.labels = data.plan.map((p) => p.name);
    s.plan = data.plan;
    s.brand = data.brand;
  }
  if (data.phase !== s.phase || s.completed !== data.completed) {
    note(s, data.phase, { completed: data.completed, requests: s.requests });
    if (data.phase === 'failed') s.failures = (s.failures ?? 0) + 1;
    s.phase = data.phase;
    s.completed = data.completed;
  }
  s.status = data.status;
}
export async function inspect(s, viewport) {
  const p = s.page;
  await p.setViewportSize({ width: widths[viewport], height: 900 });
  if (s.view === 'editor')
    await button(
      p.locator('.canvas'),
      { desktop: 'Desktop', tablet: 'Tablet', phone: 'Phone' }[viewport]
    ).click();
  if (s.view === 'wizard') {
    const toggle = button(p, viewport === 'phone' ? 'Phone preview' : 'Desktop preview');
    if (await toggle.isVisible()) await toggle.click();
  }
  const scope = p.locator(
    {
      wizard: '.wizard .preview .site',
      editor: '.canvas .site',
      storyboard: '.board',
      visitor: '.visit .site'
    }[s.view]
  );
  await scope.waitFor();
  const info = await scope.evaluate((root) => {
    const all = (q) => [...root.querySelectorAll(q)];
    return {
      width: root.clientWidth,
      overflow:
        root.scrollWidth > root.clientWidth + 1 ||
        all('.cell:not(:has(> .grip)),section').some((e) => e.scrollWidth > e.clientWidth + 1),
      text: root.innerText.slice(0, 3000),
      buttons: all('button')
        .filter((b) => b.offsetWidth)
        .map((b) => b.textContent.trim())
        .slice(0, 80),
      widgets: all('section .selector').map((b, i) => ({ widget: i + 1, label: b.innerText })),
      cells: all('.cell').map((el, i) => ({ cell: i + 1, label: el.querySelector('.slot')?.innerText })),
      dividers: all('.grip').map((el, i) => ({ divider: i + 1, label: el.getAttribute('aria-label') })),
      grids: all('.site .grid').map((g) => ({
        tracks: getComputedStyle(g).gridTemplateColumns.split(' ').length,
        spans: [...g.children].map((c) => Number(c.style.getPropertyValue('--span')))
      }))
    };
  });
  return { scope, info };
}

async function openChrome() {
  const { CHROME_PATH } = process.env;
  const executablePath = [
    CHROME_PATH,
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    '/usr/bin/google-chrome',
    '/usr/bin/chromium',
    process.env.PROGRAMFILES + '\\Google\\Chrome\\Application\\chrome.exe'
  ].find((p) => p && existsSync(p));
  ensure(executablePath, 'Set CHROME_PATH to an installed Chrome or Chromium executable.');
  return chromium.launch({
    executablePath,
    headless: true,
    env: Object.fromEntries(
      Object.entries(process.env).filter(([k]) =>
        ['HOME', 'PATH', 'TMPDIR', 'TEMP', 'TMP', 'SystemRoot', 'LANG', 'USERPROFILE'].includes(k)
      )
    )
  });
}

export async function inspectLive({ path, viewport, screenshot }) {
  const url = 'http://localhost:8082' + path;
  const browser = await openChrome();
  try {
    const page = await browser.newPage({
      viewport: { width: widths[viewport], height: 940 },
      javaScriptEnabled: false,
      serviceWorkers: 'block',
      acceptDownloads: false
    });
    await page.route('**/*', (route) => {
      const req = route.request();
      return req.method() === 'GET' &&
        req.url() === url &&
        req.isNavigationRequest() &&
        req.frame() === page.mainFrame()
        ? route.continue()
        : route.abort();
    });
    const response = await page.goto(url, { timeout: 8000, waitUntil: 'domcontentloaded' });
    ensure(response?.ok() && response.headers()['x-contentera-release'], 'No local release at this path.');
    return {
      path,
      viewport,
      release: response.headers()['x-contentera-release'],
      title: await page.title(),
      headings: (await page.locator('main h1,main h2').allTextContents())
        .slice(0, 30)
        .map((x) => x.trim().slice(0, 240)),
      image: screenshot
        ? (await page.screenshot({ type: 'jpeg', quality: 75 })).toString('base64')
        : undefined
    };
  } finally {
    await browser.close();
  }
}
