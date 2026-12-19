/* global self, caches */
// Dedicated example origin. Only the shell and one anonymous, public list are eligible.
const cacheName = 'contentera-reader-v1';
const shell = ['/', '/index.html', '/contentera.global.js', '/manifest.webmanifest', '/icon.svg'];
self.addEventListener('install', event => {
  event.waitUntil(caches.open(cacheName).then(cache => cache.addAll(shell)));
});
self.addEventListener('activate', event => event.waitUntil(self.clients.claim()));
self.addEventListener('fetch', event => {
  const request = event.request;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin || request.method !== 'GET' || request.headers.has('authorization')) return;
  if (shell.includes(url.pathname) && !url.search) {
    event.respondWith(caches.open(cacheName).then(async cache => (await cache.match(request)) || fetch(request)));
    return;
  }
  if (request.credentials !== 'omit' || url.pathname !== '/api/items/web_posts' ||
      url.search !== '?fields=title&limit=20') return;
  event.respondWith(publicArticles(request));
});

async function publicArticles(request) {
  const cache = await caches.open(cacheName);
  let response;
  try {
    response = await fetch(request);
  } catch (error) {
    const saved = await cache.match(request);
    if (saved) return saved;
    throw error;
  }
  if (response.ok && !/private|no-store/i.test(response.headers.get('cache-control') || '')) {
    await cache.put(request, response.clone());
  } else {
    await cache.delete(request);
  }
  return response;
}
