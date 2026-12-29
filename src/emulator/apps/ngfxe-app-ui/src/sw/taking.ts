// SPDX-License-Identifier: MPL-2.0
// The service worker's takeover, its `activate` event: the other builds' caches dropped, then the scope's pages taken
// over. Bundled into the worker (`./sw.ts`); here apart from it for its test.

import { staleCache } from "../model/pwa/routes";

/** Drops the caches of the builds other than `version` and asks for the pages (`claim`). The takeover does not wait
 *  for the claim to end: until `activate` is over, the browser holds back every file a page asks for, and in Firefox
 *  the claim does not end while a worker that the page has just made waits for its file. Each would wait for the
 *  other: Firefox ends both after a minute, and the phone that was starting does not load. */
export async function takeOver(
  caches: Pick<CacheStorage, "keys" | "delete">,
  version: string,
  claim: () => Promise<void>,
): Promise<void> {
  for (const k of await caches.keys()) if (staleCache(k, version)) await caches.delete(k);
  claim().catch(() => {
    // a browser that gives no page to this worker: each asks for it at its next load
  });
}
