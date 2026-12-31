// SPDX-License-Identifier: MPL-2.0
// What the service worker answers from the browser's storage, with the network behind it: a storage that refuses, to
// open, to look or to keep, never leaves a file or the page unanswered while the site can still give it. Bundled into
// the worker (`./sw.ts`), which imports nothing when it runs; here apart from it for its test.

import { keepable, networkAnswers } from "../model/pwa/routes";

/** The part of the browser the worker keeps and fetches with (a test gives its own). */
export interface Keeping {
  /** The build's cache, opened. */
  open(): Promise<Pick<Cache, "match" | "put">>;
  fetch(req: Request): Promise<Response>;
}

/** Keeps `r` under `key`, its body read to its end first. With less than about 4 GB free on the computer's disk, Chrome
 *  refuses a large file whose body still arrives ("Cache.put() encountered a network error"), and takes the same bytes
 *  at once. */
export async function keep(cache: Pick<Cache, "put">, key: string, r: Response): Promise<void> {
  const body = await r.arrayBuffer();
  await cache.put(key, new Response(body, { status: r.status, statusText: r.statusText, headers: r.headers }));
}

/** A file of the build or a skin's picture: the copy kept under `key` first, else fetched, and kept if whole and if the
 *  storage takes it. The answer waits for the keeping, and comes whole where that breaks off half way: the network's
 *  bytes go both ways. */
export async function fileFrom(k: Keeping, req: Request, key: string): Promise<Response> {
  let cache: Pick<Cache, "match" | "put"> | null = null;
  try {
    cache = await k.open();
    const kept = await cache.match(key);
    if (kept) return kept;
  } catch {
    // the storage refuses: the site has the file
  }
  const r = await k.fetch(req);
  if (cache !== null && keepable(r)) {
    try {
      await keep(cache, key, r.clone());
    } catch {
      // the storage refusing it (the origin's quota spent): the file answers all the same, fetched again next time
    }
  }
  return r;
}

/** The page kept under `key`, or null: none is kept, or the storage refuses. */
export async function keptUnder(k: Pick<Keeping, "open">, key: string): Promise<Response | null> {
  try {
    return (await (await k.open()).match(key)) ?? null;
  } catch {
    return null;
  }
}

/** A visit to the page: the network first; the page kept under `key` where the network fails or takes longer than
 *  `waitMs`; the network still, however long it takes, where none is kept. */
export async function pageFrom(k: Keeping, req: Request, key: string, waitMs: number): Promise<Response> {
  const kept = keptUnder(k, key);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<null>((ok) => {
    timer = setTimeout(() => {
      ok(null);
    }, waitMs);
  });
  const net = k.fetch(req).then(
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
