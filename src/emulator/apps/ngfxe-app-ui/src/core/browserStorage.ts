// SPDX-License-Identifier: MPL-2.0
// What the page keeps in the browser beside its core (*Storage…*): the browser's count and quota
// (`navigator.storage.estimate()`), the origin's file system outside the core's folder (`ngfxe/`, which the core lists
// itself), and the service worker's caches (the app's offline files); and *Clear all data*'s page side once the core
// has removed its own files: the rest of the file system, the caches, this page's local storage, the databases, the
// service worker, then the site asked to clear the origin's storage outright (`CLEAR_PATH`, where it serves one), which
// also resets the browser's count.

import { clearStorage } from "@ngfxe/ui-kit/storage";

import type { BrowserUse } from "./types";

/** The core's folder in the origin's file system (its `store.rs`'s `ROOT`): the core lists it. */
const CORE_ROOT = "ngfxe";
/** The built-in sounds' folder (`@ngfxe/core`'s `sounds/load.ts`). */
const SOUNDS = "ngfxe-sounds";

/** The path beside the page where the site answers a same-origin `POST` with `Clear-Site-Data: "storage"` (the app's
 *  Worker, `deploy/workers/app/worker.mjs`, and `npm run preview`), asked with `CLEAR_HEADER`; a site that serves none
 *  answers 404 and nothing more is cleared. */
export const CLEAR_PATH = "clear-data";
/** The request header that path asks for: a link or a form of another site cannot send it. */
export const CLEAR_HEADER = "x-ngfxe-clear";

/** A folder's entries (the File System Standard's, as far as this reads them). */
interface Dir {
  entries(): AsyncIterable<[string, Dir | FileEntry]>;
  removeEntry(name: string, options?: { recursive?: boolean }): Promise<void>;
  readonly kind: "directory";
}
interface FileEntry {
  readonly kind: "file";
  getFile(): Promise<File>;
}

/** The bytes of every file under `d` (a file another context holds counts nothing). */
async function bytesOf(d: Dir): Promise<number> {
  let n = 0;
  for await (const [, h] of d.entries()) {
    if (h.kind === "directory") n += await bytesOf(h);
    else
      n += await h.getFile().then(
        (f) => f.size,
        () => 0,
      );
  }
  return n;
}

/** The origin's file system root, or null where the page has none. */
async function opfsRoot(): Promise<Dir | null> {
  try {
    return await navigator.storage.getDirectory();
  } catch {
    return null;
  }
}

/** The service worker's caches, bytes: the browser's own figure where it gives one, else every kept answer's body. */
async function offlineBytes(details: Record<string, number> | undefined): Promise<number> {
  if (details?.caches !== undefined) return details.caches;
  if (typeof caches === "undefined") return 0;
  let n = 0;
  try {
    for (const name of await caches.keys()) {
      const c = await caches.open(name);
      for (const req of await c.keys()) n += (await (await c.match(req))?.blob())?.size ?? 0;
    }
  } catch {
    // a browser that refuses (a private window): nothing counted
  }
  return n;
}

/** What the browser holds of the page beside its core (module head); null where the page cannot ask. */
export async function browserUse(): Promise<BrowserUse | null> {
  const st = (navigator as { storage?: StorageManager }).storage;
  if (!st?.estimate) return null;
  const e: (StorageEstimate & { usageDetails?: Record<string, number> }) | null = await st.estimate().catch(() => null);
  const out: BrowserUse = {
    usage: e?.usage ?? null,
    quota: e?.quota ?? null,
    sounds: 0,
    offline: await offlineBytes(e?.usageDetails),
    other: 0,
  };
  const root = await opfsRoot();
  if (root !== null) {
    for await (const [name, h] of root.entries()) {
      if (name === CORE_ROOT) continue;
      const n =
        h.kind === "directory"
          ? await bytesOf(h)
          : await h.getFile().then(
              (f) => f.size,
              () => 0,
            );
      if (name === SOUNDS) out.sounds += n;
      else out.other += n;
    }
  }
  return out;
}

/** A promise given up after `ms` (an answer that never comes holds nothing up). */
function within<T>(p: Promise<T>, ms: number): Promise<T | null> {
  return Promise.race([p, new Promise<null>((ok) => setTimeout(() => ok(null), ms))]);
}

/** *Clear all data*'s page side (module head), after the core has removed its own files: what the page keeps, then the
 *  site's clearing of the origin's storage, which resets the browser's count. Whether the site cleared it. */
export async function clearBrowser(): Promise<boolean> {
  const root = await opfsRoot();
  if (root !== null) {
    const names: string[] = [];
    for await (const [name] of root.entries()) names.push(name);
    // the core's folder is empty now; the rest (the sounds) was written whole, so removing it keeps the count right
    for (const name of names) await root.removeEntry(name, { recursive: true }).catch(() => undefined);
  }
  if (typeof caches !== "undefined") {
    for (const k of await caches.keys().catch(() => [])) await caches.delete(k).catch(() => false);
  }
  clearStorage();
  clearStorage("session");
  const idb = (globalThis as { indexedDB?: IDBFactory }).indexedDB;
  const dbs = (await within(idb?.databases() ?? Promise.resolve([]), 2000)) ?? [];
  for (const d of dbs) {
    if (d.name === undefined || idb === undefined) continue;
    const name = d.name;
    await within(
      new Promise<void>((ok) => {
        const r = idb.deleteDatabase(name);
        r.onsuccess = r.onerror = r.onblocked = () => ok();
      }),
      2000,
    );
  }
  const sw = (navigator as { serviceWorker?: ServiceWorkerContainer }).serviceWorker;
  for (const r of (await sw?.getRegistrations().catch(() => [])) ?? []) await r.unregister().catch(() => false);
  try {
    const r = await fetch(new URL(CLEAR_PATH, document.baseURI), {
      method: "POST",
      headers: { [CLEAR_HEADER]: "storage" },
      cache: "no-store",
    });
    return r.ok;
  } catch {
    return false;
  }
}
