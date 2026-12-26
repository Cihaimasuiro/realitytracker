const CACHE = "realitytracker-v1";
const SHELL = ["./", "./index.html", "./manifest.webmanifest", "./realitytracker.js", "./realitytracker_bg.wasm"];

self.addEventListener("install", (ev) => {
  ev.waitUntil(caches.open(CACHE).then((c) => c.addAll(SHELL)).catch(() => {}));
  self.skipWaiting();
});

self.addEventListener("activate", (ev) => {
  ev.waitUntil(
    caches.keys().then((keys) =>
      Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k)))
    )
  );
  self.clients.claim();
});

self.addEventListener("fetch", (ev) => {
  const url = new URL(ev.request.url);
  if (url.origin !== self.location.origin) return;
  if (url.pathname.includes("/packed_maps/") || url.pathname.includes("/examples/")) {
    ev.respondWith(
      caches.open(CACHE).then(async (cache) => {
        const hit = await cache.match(ev.request);
        if (hit) return hit;
        const resp = await fetch(ev.request);
        if (resp.ok) cache.put(ev.request, resp.clone());
        return resp;
      })
    );
    return;
  }
  ev.respondWith(fetch(ev.request).catch(() => caches.match(ev.request)));
});
