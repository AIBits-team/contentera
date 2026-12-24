/**
 * The service worker of an installable website. With a connection, visitors always get the newest page. Without
 * one they get the copy that was saved. installable.mjs puts the facts of the website in front of this script.
 */
import { lasting, prefix } from '../src/lib/website/install';
const { site, version, pages, files, pictures, sizes, offline } = self.app;
/** Pages that were chosen to work offline, with their files. Each version has its own. */
const chosen = prefix + site + '-1-' + version;
/** Pages that the visitor opened. */
const seen = prefix + site + '-2';
const kept = prefix + site + '-3';
const most = { [seen]: 60, [kept]: 400 };

/** A browser refuses a saved answer that was forwarded, and some hosts forward /guides to /guides/. */
const plain = async (r) => (r.redirected ? new Response(await r.blob(), { headers: r.headers }) : r);
/** Storage can be full or blocked. The website works without it. */
async function keep(name, path, response) {
  try {
    const cache = await caches.open(name);
    // The newest stand last.
    if (name !== chosen) await cache.delete(path);
    await cache.put(path, await plain(response));
    const all = most[name] ? await cache.keys() : [];
    for (const old of all.slice(0, Math.max(0, all.length - most[name]))) await cache.delete(old);
  } catch {
    // Next time.
  }
}
const isPage = (r) => r.ok && /^text\/html/.test(r.headers.get('content-type') ?? '');
const place = (path) => (pages.includes(path) ? chosen : seen);
/** Astro loads the scripts of a widget when it comes into view. By then the connection can be gone. */
async function scripts(text, done = new Set()) {
  for (const [, name] of text.matchAll(/(site-[a-f0-9]{16}\.js)/g)) {
    if (done.has(name) || (await caches.match('/' + name))) continue;
    done.add(name);
    const response = await fetch('/' + name).catch(() => null);
    if (!response?.ok) continue;
    await keep(kept, '/' + name, response.clone());
    await scripts(await response.text(), done);
  }
}
async function keepPage(path, response) {
  const copy = response.clone();
  await keep(place(path), path, response);
  await scripts(await copy.text());
}
const tidy = (path) => path.replace(/\/+$/, '') || '/';

async function fill() {
  const cache = await caches.open(chosen);
  const get = async (path) => {
    const response = await fetch(path, { cache: 'no-cache' });
    if (!response.ok) throw Error(path);
    await cache.put(path, await plain(response));
  };
  await Promise.all([offline, ...pages, ...files].map(get));
  // A missing picture must not stop the rest.
  await Promise.allSettled(pictures.map(get));
}
self.addEventListener('install', (e) => {
  self.skipWaiting();
  e.waitUntil(fill());
});
self.addEventListener('activate', (e) =>
  e.waitUntil(
    (async () => {
      const mine = [chosen, seen, kept];
      for (const name of await caches.keys()) if (name.startsWith(prefix) && !mine.includes(name)) await caches.delete(name);
      await self.registration.navigationPreload?.enable();
      await self.clients.claim();
    })()
  )
);

async function file(e, path) {
  const saved = await caches.match(path);
  if (saved) return saved;
  try {
    const response = await fetch(e.request);
    if (response.ok) e.waitUntil(keep(kept, path, response.clone()));
    return response;
  } catch (reason) {
    // Another size of the same picture is better than none.
    for (const other of sizes.find((set) => set.includes(path)) ?? []) {
      const found = await caches.match(other);
      if (found) return found;
    }
    throw reason;
  }
}
async function page(e, path) {
  try {
    const response = (await e.preloadResponse) ?? (await fetch(e.request));
    if (isPage(response)) e.waitUntil(keepPage(path, response.clone()));
    else if ([404, 410].includes(response.status)) e.waitUntil(caches.open(seen).then((c) => c.delete(path)));
    return response;
  } catch {
    return (await caches.match(path)) ?? (await caches.match(offline)) ?? Response.error();
  }
}
self.addEventListener('fetch', (e) => {
  const { method, mode, url } = e.request;
  const { origin, pathname } = new URL(url);
  // Answers to forms are sent with POST and never saved.
  if (method !== 'GET' || origin !== location.origin || pathname.startsWith('/_')) return;
  if (lasting.test(pathname)) e.respondWith(file(e, pathname));
  else if (mode === 'navigate') e.respondWith(page(e, tidy(pathname)));
});
self.addEventListener('message', (e) => {
  const { page: opened, files: used } = e.data ?? {};
  if (typeof opened !== 'string' || !Array.isArray(used)) return;
  const path = tidy(new URL(opened, location.origin).pathname);
  const save = async (path, good, store) => {
    if (await caches.match(path)) return;
    const response = await fetch(path);
    if (good(response)) await store(path, response);
  };
  e.waitUntil(
    Promise.allSettled([
      save(path, isPage, keepPage),
      ...used.filter((f) => lasting.test(f)).map((f) => save(f, (r) => r.ok, (name, r) => keep(kept, name, r)))
    ])
  );
});
