// SPDX-License-Identifier: MPL-2.0
// An answer that stops coming, in the core's worker and for the modules the page fetches: a fetch whose headers or body bytes stop arriving, the connection
// still open. A browser can leave a body's last part with its network service and never hand it to the page's reader
// [C:run: NetLog, four stalls: the whole body read off the network, the worker answering every ping, its reader never
// given the last part], and a read without a limit then waits for good. So every fetch here is read against a stall's
// time (`STALL_MS`): no headers, or no new bytes, for that long and the fetch is aborted and asked again, a download
// from where its part stopped (../images/layer.ts, within its attempts), a small file whole and once more
// (`fetchWhole`: the images' manifest and stamps, a built-in sound's file); a second stall of a small file fails with a
// message. A slow answer that keeps coming never trips it: the time is a stretch with no byte at all.

/** How long an answer may send nothing (no headers, or no new body byte) before it counts as stalled, ms. A paced test
 *  download (a chunk every 60 to 80 ms) is far inside it, and a host too loaded to read its socket for half a minute
 *  has no live transfer either. */
export const STALL_MS = 30_000;

/** An answer that sent nothing for the stall's time. */
export class Stalled extends Error {}

/** `promise`, or `Stalled` if `ms` pass first; `stall()` is called then (it aborts the fetch the promise waits on,
 *  which may fail it first: a failure after the stall counts as the stall). */
export async function within<T>(promise: Promise<T>, ms: number, stall: () => void, what: string): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const seen: { stalled: Stalled | null } = { stalled: null };
  const late = new Promise<never>((_, fail) => {
    timer = setTimeout(() => {
      const stalled = new Stalled(`${what}: nothing for ${stallWords(ms)}`);
      seen.stalled = stalled;
      fail(stalled);
      stall();
    }, ms);
  });
  try {
    return await Promise.race([promise, late]);
  } catch (e) {
    throw seen.stalled ?? e;
  } finally {
    clearTimeout(timer);
  }
}

/** The next read of `reader`, or `Stalled` when no byte comes for `ms` (`stall()` called, the reader let go). */
export async function readWithin(
  reader: ReadableStreamDefaultReader<Uint8Array>,
  ms: number,
  stall: () => void,
  what: string,
): Promise<ReadableStreamReadResult<Uint8Array>> {
  return within(
    reader.read(),
    ms,
    () => {
      stall();
      void reader.cancel().catch(() => undefined);
    },
    what,
  );
}

/** A response's whole body, read as it comes, each read within `ms` (`readWithin`). */
export async function bodyWithin(resp: Response, ms: number, stall: () => void, what: string): Promise<Uint8Array> {
  if (resp.body === null) {
    return new Uint8Array(0);
  }
  const reader = resp.body.getReader();
  const parts: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const r = await readWithin(reader, ms, stall, what);
    if (r.done) {
      break;
    }
    parts.push(r.value);
    size += r.value.length;
  }
  const out = new Uint8Array(size);
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

/**
 * A small file asked with `init` and read whole, its headers and each body read within `ms`. A stall aborts it and asks
 * once more; a second stall fails. `judge(resp)` sees the answer before its body is read and throws to refuse it (a
 * status the caller does not take); any other failure is the fetch's own, thrown as it came.
 */
export async function fetchWhole(
  fetchFn: typeof fetch,
  url: string,
  init: RequestInit,
  ms: number,
  judge: (resp: Response) => void = () => undefined,
): Promise<Uint8Array> {
  for (let attempt = 1; ; attempt++) {
    const ctrl = new AbortController();
    const stall = () => ctrl.abort();
    try {
      const resp = await within(fetchFn(url, { ...init, signal: ctrl.signal }), ms, stall, url);
      judge(resp);
      return await bodyWithin(resp, ms, stall, url);
    } catch (e) {
      if (!(e instanceof Stalled)) {
        throw e;
      }
      if (attempt >= 2) {
        throw stalledTwice(url, ms, e);
      }
    }
  }
}

/** A module's `.wasm` at `url`, compiled; read as a small file is (`fetchWhole`). */
export async function fetchModule(
  url: URL,
  fetchFn: typeof fetch = (input, init) => globalThis.fetch(input, init),
  ms: number = STALL_MS,
): Promise<WebAssembly.Module> {
  const bytes = await fetchWhole(fetchFn, url.href, {}, ms, (r) => {
    if (!r.ok) throw new Error(`${url.pathname.split("/").at(-1) ?? ""}: HTTP ${String(r.status)}`);
  });
  return WebAssembly.compile(bytes as Uint8Array<ArrayBuffer>);
}

/** The failure a small file's second stall ends in. */
export function stalledTwice(url: string, ms: number, cause: Stalled): Stalled {
  return new Stalled(`${url}: nothing came for ${stallWords(ms)}, twice: the server or the network stalls`, { cause });
}

/** A stall's time as text (`30 s`; a test's `100 ms`). */
export function stallWords(ms: number): string {
  return ms >= 1000 ? `${String(ms / 1000)} s` : `${String(ms)} ms`;
}
