// SPDX-License-Identifier: MPL-2.0
// The installable page's service worker, `sw.js` beside the page (built by `vite.config.ts`'s `pwa` plugin, which
// writes the build's description in place of its placeholder: `../model/pwa/build.ts`). Its scope is the page's folder
// (the site's root where the app is hosted, `/app/` under a local preview), on the site's origin alone, dev's apart
// from prod's. The desktop app never registers it.
//
// - **Install**: the build's shell kept in a cache of its version, each file asked again of the server (`no-cache`: a
//   copy the browser holds is revalidated, not fetched twice), all or nothing. A file that does not come whole (the
//   gate's refusal, a redirect, a failing server), or a page naming a file of another build (`foreignFiles`; what the
//   worker keeps on use, a development build's themes, is never another build's), leaves nothing kept and the worker
//   not installed. A first install takes over at once; a later one waits for the page's word (*A new version is ready*
//   › *Reload*: `../store/install.ts`), so no page runs on with another build's files under it.
// - **Activate**: the other builds' caches dropped; the scope's pages taken over.
// - **Fetch**: as `../model/pwa/routes.ts` says: the page from the network first, the kept page offline; the build's
//   files and the skins' pictures from the cache first, kept as they come where the storage takes them (a full storage
//   leaves them unkept, never unanswered); the rest never touched.
// - **Messages**: `activate` (the page's Reload) takes over now; `owns` answers whether a page's script is of this
//   build (a page newer than the worker that serves it is not stale).
//
// A classic script with no import left in it: the build bundles the rules into this one file. Written by hand, not
// with Workbox, which would need plugins for the gate's refusals.

import { BUILD_PLACEHOLDER, PAGE, readBuild } from "../model/pwa/build";
import {
  cacheName,
  foreignFiles,
  keepable,
  keptAs,
  networkAnswers,
  routeOf,
  staleCache,
  type Route,
} from "../model/pwa/routes";

/** What a service worker's scope gives it (the DOM's types know only the page's side). */
interface WaitUntil extends Event {
  waitUntil(p: Promise<unknown>): void;
}
interface FetchEventLike extends WaitUntil {
  readonly request: Request;
  respondWith(r: Response | Promise<Response>): void;
}
interface MessageEventLike extends WaitUntil {
  readonly data: unknown;
  readonly ports: readonly MessagePort[];
}
interface WorkerScope {
  readonly registration: { readonly scope: string };
  readonly location: { readonly origin: string };
  skipWaiting(): Promise<void>;
  readonly clients: { claim(): Promise<void> };
  addEventListener(type: "install" | "activate", f: (e: WaitUntil) => void): void;
  addEventListener(type: "fetch", f: (e: FetchEventLike) => void): void;
  addEventListener(type: "message", f: (e: MessageEventLike) => void): void;
}

const scope = globalThis as unknown as WorkerScope;
/** The build's description: the build writes it here, as JSON in this string. */
const BUILD = readBuild(BUILD_PLACEHOLDER);
const CACHE = cacheName(BUILD.version);
/** How long a visit waits for the network before the kept page stands in, ms. */
const PAGE_WAIT_MS = 4000;
/** Files fetched at once while installing. */
const AT_ONCE = 6;

/** A path from the scope's folder, or null outside it. */
function inScope(url: URL): string | null {
  const base = new URL(scope.registration.scope);
  if (url.origin !== base.origin || !url.pathname.startsWith(base.pathname)) return null;
  return url.pathname.slice(base.pathname.length);
}

const at = (path: string) => new URL(path, scope.registration.scope).href;

/** The shell, kept. */
async function install(): Promise<void> {
  const cache = await caches.open(CACHE);
  try {
    const queue = [...BUILD.shell];
    const work = async () => {
      for (let path = queue.shift(); path !== undefined; path = queue.shift()) {
        const r = await fetch(
          new Request(at(path), { cache: "no-cache", credentials: "same-origin", redirect: "error" }),
        );
        if (!keepable(r)) throw new Error(`${path}: ${r.status}`);
        if (path === PAGE) {
          const foreign = foreignFiles(await r.clone().text(), BUILD);
          if (foreign.length > 0) throw new Error(`the page names files of another build: ${foreign.join(", ")}`);
        }
        await cache.put(at(path), r);
      }
    };
    await Promise.all(Array.from({ length: AT_ONCE }, work));
  } catch (e) {
    await caches.delete(CACHE);
    throw e;
  }
  // a first worker takes over at once; a later one waits for the page's word
  if (!(await hasOther())) await scope.skipWaiting();
}

/** Whether another build's cache is here (a worker before this one). */
async function hasOther(): Promise<boolean> {
  return (await caches.keys()).some((k) => staleCache(k, BUILD.version));
}

async function activate(): Promise<void> {
  for (const k of await caches.keys()) if (staleCache(k, BUILD.version)) await caches.delete(k);
  await scope.clients.claim();
}

/** The kept page, or null. */
async function keptPage(): Promise<Response | null> {
  return (await (await caches.open(CACHE)).match(at(PAGE))) ?? null;
}

/** A visit to the page: the network first. */
async function page(req: Request): Promise<Response> {
  const kept = keptPage();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<null>((ok) => {
    timer = setTimeout(() => {
      ok(null);
    }, PAGE_WAIT_MS);
  });
  const net = fetch(req).then(
    (r) => (networkAnswers(r) ? r : null),
    () => null,
  );
  try {
    const first = await Promise.race([net, late]);
    if (first !== null) return first;
    return (await kept) ?? (await net) ?? Response.error();
  } finally {
    clearTimeout(timer);
  }
}

/** The installed app's start on a gated site: the access link's page; offline, the kept page. */
async function start(req: Request): Promise<Response> {
  try {
    const r = await fetch(req);
    if (r.status < 500) return r;
  } catch {
    // offline: the kept page below
  }
  return (await keptPage()) === null ? Response.error() : Response.redirect(at(PAGE), 302);
}

/** A file of the build or a skin's picture: the copy kept under `name` (`keptAs`) first, else fetched, and kept if
 *  whole and if the storage takes it. */
async function file(req: Request, name: string): Promise<Response> {
  const cache = await caches.open(CACHE);
  const kept = await cache.match(at(name));
  if (kept) return kept;
  const r = await fetch(req);
  if (keepable(r)) {
    try {
      await cache.put(at(name), r.clone());
    } catch {
      // the storage refusing it (the origin's quota spent): the file answers all the same, fetched again next time
    }
  }
  return r;
}

scope.addEventListener("install", (e) => {
  e.waitUntil(install());
});
scope.addEventListener("activate", (e) => {
  e.waitUntil(activate());
});
scope.addEventListener("fetch", (e) => {
  const req = e.request;
  const url = new URL(req.url);
  const path = inScope(url);
  const route: Route =
    path === null
      ? "network"
      : routeOf(
          {
            path,
            search: url.search,
            navigate: req.mode === "navigate",
            method: req.method,
            range: req.headers.has("range"),
            authorized: req.headers.has("authorization"),
            sameOrigin: url.origin === scope.location.origin,
          },
          BUILD,
        );
  if (route === "page") e.respondWith(page(req));
  else if (route === "start") e.respondWith(start(req));
  else if (route === "file" && path !== null) e.respondWith(file(req, keptAs(path, url.search, BUILD)));
});
scope.addEventListener("message", (e) => {
  const m = e.data as { type?: unknown; url?: unknown } | null;
  if (m?.type === "activate") {
    e.waitUntil(scope.skipWaiting());
  } else if (m?.type === "owns" && typeof m.url === "string") {
    const path = inScope(new URL(m.url));
    e.ports[0]?.postMessage({ version: BUILD.version, owns: path !== null && BUILD.shell.includes(path) });
  }
});
