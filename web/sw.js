const SHELL_CACHE = "realitytracker-shell-v2-1-1";
const DATA_CACHE = "realitytracker-data-v2";
const SHELL_ASSETS = [
  "./",
  "./index.html",
  "./manifest.webmanifest",
  "./favicon.ico",
  "./icon-192.png",
  "./icon-512.png",
  "./apple-touch-icon.png",
  "./realitytracker.js",
  "./realitytracker_bg.wasm",
];

self.addEventListener("install", (ev) => {
  ev.waitUntil(
    caches
      .open(SHELL_CACHE)
      .then((cache) => cache.addAll(SHELL_ASSETS))
      .catch(() => {})
  );
  self.skipWaiting();
});

self.addEventListener("activate", (ev) => {
  ev.waitUntil(
    caches.keys().then((keys) =>
      Promise.all(
        keys
          .filter((k) => k !== SHELL_CACHE && k !== DATA_CACHE)
          .map((k) => caches.delete(k))
      )
    )
  );
  self.clients.claim();
});

self.addEventListener("fetch", (ev) => {
  if (ev.request.method !== "GET") return;
  const url = new URL(ev.request.url);
  if (url.origin !== self.location.origin) return;

  const scopePath = new URL("./", self.registration.scope).pathname;
  if (!url.pathname.startsWith(scopePath)) return;
  const relPath = url.pathname.slice(scopePath.length);

  // Cache-first for visited WebP minimaps and bundled example replays under any subpath.
  if (relPath.startsWith("packed_maps/") || relPath.startsWith("examples/")) {
    ev.respondWith(
      caches.open(DATA_CACHE).then(async (cache) => {
        const hit = await cache.match(ev.request);
        if (hit) return hit;
        const resp = await fetch(ev.request);
        if (resp.ok) cache.put(ev.request, resp.clone());
        return resp;
      })
    );
    return;
  }

  // Network-first for app shell (.html/.js/.wasm) so new releases never hit stale WASM/JS mismatches,
  // while still serving the cached shell offline.
  ev.respondWith(
    caches.open(SHELL_CACHE).then(async (cache) => {
      try {
        const resp = await fetch(ev.request, { cache: "no-cache" });
        if (resp.ok) cache.put(ev.request, resp.clone());
        return resp;
      } catch (_err) {
        const hit = await cache.match(ev.request);
        if (hit) return hit;
        if (ev.request.mode === "navigate") {
          return cache.match(new URL("./index.html", self.registration.scope));
        }
        throw _err;
      }
    })
  );
});
