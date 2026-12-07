/* Relax™ service worker. Caches APP SHELL only. Honest: does NOT cache provider audio/streams
   (licensing), and does not strip ads. Offline shell + legal cached tracks handled separately.
   Network-first so app updates arrive; falls back to cache when offline. */
const CACHE = 'relax-shell-v3';
const SHELL = ['/', '/app.css', '/app.js', '/icons.js', '/manifest.webmanifest'];

self.addEventListener('install', (e) => {
  e.waitUntil(caches.open(CACHE).then(c => c.addAll(SHELL)).then(() => self.skipWaiting()));
});
self.addEventListener('activate', (e) => {
  e.waitUntil((async () => {
    const keys = await caches.keys();
    await Promise.all(keys.filter(k => k !== CACHE).map(k => caches.delete(k)));
    await self.clients.claim();
  })());
});
self.addEventListener('fetch', (e) => {
  const url = new URL(e.request.url);
  // never cache API or cross-origin provider traffic
  if (url.pathname.startsWith('/api/') || url.origin !== location.origin) return;
  // Network-first for the app shell so a rebuilt UI is never stuck behind a stale cache.
  e.respondWith((async () => {
    try {
      const res = await fetch(e.request, { cache: 'no-store' });
      const copy = res.clone();
      caches.open(CACHE).then(c => c.put(e.request, copy)).catch(() => {});
      return res;
    } catch (_) {
      const cached = await caches.match(e.request);
      return cached || caches.match('/');
    }
  })());
});
