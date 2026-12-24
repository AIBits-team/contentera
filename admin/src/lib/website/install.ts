/**
 * What an installable website does in the browser: it saves pages for later, offers to install itself, and
 * lists the saved pages when there is no connection. Published pages load this as their own small script.
 */
type Prompt = Event & { prompt: () => Promise<{ outcome: string }> };
/** Files with a digest in their name. Everything else that is saved is a page. */
export const lasting = /^\/(?:img|icon|font|site|studio|box)-[a-f0-9]{16,64}\.\w+$/;
/** The caches of our websites. Those of the owner's own code have other names. */
export const prefix = 'contentera-';

/** The worker starts after the first page was loaded, so that page and its files are sent to it. */
async function begin() {
  const { serviceWorker } = navigator;
  const first = !serviceWorker.controller;
  await serviceWorker.register('/sw.js');
  const { active } = await serviceWorker.ready;
  if (!first || document.querySelector('[data-offline]')) return;
  const files = performance
    .getEntriesByType('resource')
    .map((r) => new URL(r.name))
    .filter((u) => u.origin === location.origin && lasting.test(u.pathname))
    .map((u) => u.pathname);
  active?.postMessage({ page: location.pathname, files: [...new Set(files)] });
}

/** Only Safari's engine runs on an iPhone, and it has no prompt. An iPad says that it is a Mac. */
const apple = () => /iPhone|iPad|iPod/.test(navigator.userAgent) || (/Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);
const installed = () =>
  matchMedia('(display-mode: standalone)').matches || !!(navigator as { standalone?: boolean }).standalone;

export function offer(node: HTMLElement, steps: HTMLDialogElement | null) {
  if (installed()) return;
  let waiting: Prompt | null = null;
  addEventListener('beforeinstallprompt', (e) => {
    e.preventDefault();
    waiting = e as Prompt;
    node.hidden = false;
  });
  addEventListener('appinstalled', () => (node.hidden = true));
  if (apple()) node.hidden = false;
  node.querySelector('[data-install-now]')?.addEventListener('click', async () => {
    if (!waiting) return steps?.showModal();
    // The browser accepts each prompt only once, and sends a new one if the visitor may be asked again.
    const { prompt } = waiting;
    const asked = waiting;
    waiting = null;
    node.hidden = true;
    await prompt.call(asked);
  });
  steps?.addEventListener('click', (e) => {
    if (e.target === steps) steps.close();
  });
}

const name = (html: string) => new DOMParser().parseFromString(html, 'text/html').title;
/** The saved pages, newest first, by their address. */
export async function savedPages(most = 8) {
  const found = new Map<string, string>();
  for (const key of (await caches.keys()).filter((k) => k.startsWith(prefix)).sort()) {
    const cache = await caches.open(key);
    for (const request of [...(await cache.keys())].reverse()) {
      const { pathname } = new URL(request.url);
      if (found.size >= most || lasting.test(pathname) || found.has(pathname)) continue;
      const page = await cache.match(request);
      if (page) found.set(pathname, name(await page.text()) || pathname);
    }
  }
  return found;
}
async function stand(node: HTMLElement) {
  const again = () => location.reload();
  node.querySelector('[data-again]')?.addEventListener('click', again);
  addEventListener('online', again);
  const pages = await savedPages();
  const list = node.querySelector('nav');
  if (!pages.size || !list) return;
  for (const [path, title] of pages) {
    const link = document.createElement('a');
    link.href = path;
    link.textContent = title;
    list.append(link);
  }
  node.querySelector<HTMLElement>('[data-saved]')!.hidden = false;
}

export function start() {
  const node = document.querySelector<HTMLElement>('[data-install]');
  if (node) offer(node, document.querySelector<HTMLDialogElement>('[data-install-steps]'));
  const page = document.querySelector<HTMLElement>('[data-offline]');
  if (page) void stand(page).catch(() => {});
  // Private windows and plain HTTP have no worker. The website then works as usual.
  if ('serviceWorker' in navigator) void begin().catch(() => {});
}
