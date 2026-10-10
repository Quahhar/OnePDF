/*
 * OnePDF's service worker: the app kept on the device, so it opens at once,
 * and opens with no network at all.
 *
 * The build writes `self.__BUILD__` above this (vite.config.ts):
 *   version   - this build, from the files it is made of
 *   shell     - what the app starts with, and every page (scripts/build-site.mjs),
 *               kept when the worker installs
 *   assets    - every file of this build under assets/
 *   models    - the recognition models' version
 *
 * Pages come from the network, so a new version is there the moment it is
 * published; when the network fails or stalls, the copy kept here opens
 * instead. Files under assets/ are named
 * by their contents, so a copy kept here is never out of date. Recognition
 * models are kept once used. The fonts are left to the browser: the engine
 * reads them with a synchronous request, which not every browser lets a
 * service worker answer.
 */

/* global self, caches, fetch, URL */

const BUILD = self.__BUILD__;
const SCOPE = new URL(self.registration.scope).pathname;
const SHELL = `onepdf-shell-${BUILD.version}`;
const ASSETS = "onepdf-assets";
const MODELS = `onepdf-models-${BUILD.models}`;

/** How long a page waits for the network before the kept copy opens instead. */
const PAGE_PATIENCE = 3000;

const at = (path) => new URL(path, self.registration.scope).href;

self.addEventListener("install", (event) => {
  event.waitUntil(
    (async () => {
      const shell = await caches.open(SHELL);
      const assets = await caches.open(ASSETS);
      await Promise.all(
        BUILD.shell.map(async (path) => {
          const url = at(path);
          const isAsset = path.startsWith("assets/");
          // An asset kept from the build before is the same file: not fetched again.
          if (isAsset && (await assets.match(url))) return;
          try {
            const response = await fetch(url, { cache: isAsset ? "default" : "no-cache" });
            if (response.ok) await (isAsset ? assets : shell).put(url, response);
          } catch {
            // Kept the next time it is fetched instead.
          }
        }),
      );
      await self.skipWaiting();
    })(),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      for (const name of await caches.keys()) {
        if ((name.startsWith("onepdf-shell-") && name !== SHELL) || (name.startsWith("onepdf-models-") && name !== MODELS)) {
          await caches.delete(name);
        }
      }
      // Assets no build uses any more.
      const current = new Set(BUILD.assets.map(at));
      const assets = await caches.open(ASSETS);
      for (const request of await assets.keys()) {
        if (!current.has(request.url)) await assets.delete(request);
      }
      await self.clients.claim();
    })(),
  );
});

self.addEventListener("fetch", (event) => {
  const { request } = event;
  if (request.method !== "GET") return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin || !url.pathname.startsWith(SCOPE)) return;
  const path = url.pathname.slice(SCOPE.length);
  // OnePDF's server: signing in, and the account's files. Never answered from
  // what is kept here — a kept list or file would be somebody's, from before,
  // and the server decides on every request who may have what.
  if (path === "api" || path.startsWith("api/")) return;
  if (request.mode === "navigate") event.respondWith(page(event));
  else if (path.startsWith("assets/")) event.respondWith(kept(event, ASSETS));
  else if (path.startsWith("models/")) event.respondWith(kept(event, MODELS));
  else if (!path.startsWith("fonts/") || path === "fonts/manifest.json") event.respondWith(kept(event, SHELL));
});

/**
 * A page: the network's, unless it fails or stalls; then the copy of that page
 * kept from the last visit, else the home page, which opens the app at any
 * address.
 */
async function page(event) {
  const url = new URL(event.request.url);
  const own = url.origin + url.pathname;
  const network = fetch(event.request);
  // Every answer is kept, as that address's copy, for the next time. Copied
  // the moment it arrives: once the page starts reading it, it cannot be.
  event.waitUntil(
    network
      .then((response) => {
        if (!response.ok) return;
        const copy = response.clone();
        return caches.open(SHELL).then((shell) => shell.put(own, copy));
      })
      .catch(() => {}),
  );
  const kept = (await caches.match(own, { cacheName: SHELL })) ?? (await caches.match(at(""), { cacheName: SHELL }));
  if (!kept) return network;
  const stalled = new Promise((settle) => setTimeout(() => settle(null), PAGE_PATIENCE));
  try {
    const answer = await Promise.race([network, stalled]);
    if (answer && answer.status < 500) return answer;
  } catch {
    // Offline: the kept copy below.
  }
  return kept;
}

/**
 * A file that never changes under its name: the copy kept here, else the
 * network's, kept as it streams in. Not waited for: the engine compiles its
 * WebAssembly as it downloads, which a wait for the copy would stop.
 */
async function kept(event, name) {
  const { request } = event;
  const cache = await caches.open(name);
  const hit = await cache.match(request, { ignoreSearch: true });
  if (hit) return hit;
  const response = await fetch(request);
  if (response.status === 200) event.waitUntil(cache.put(request, response.clone()).catch(() => {}));
  return response;
}
