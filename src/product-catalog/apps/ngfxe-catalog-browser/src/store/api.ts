// SPDX-License-Identifier: MPL-2.0
// The server's API as the store uses it. The page sends only GETs, and only to its own server. Each answer names the
// reading it was made from (`Catalog-Reading`).

import { type Key, type ValueOf, urlOf } from "../model/keys.ts";
import type { CatalogIndex, Reload } from "../model/wire.ts";

/** An answer and the reading it is of. */
export interface Got<T> {
  reading: string;
  value: T;
}

/** What the event stream says: a reading on connecting (`hello`) or after a change (`reload`), or that it is down. */
export type StreamEvent = { kind: "hello" | "reload"; reading: string } | { kind: "connecting" } | { kind: "down" };

export interface Api {
  index: () => Promise<Got<CatalogIndex>>;
  get: <K extends Key>(key: K) => Promise<Got<ValueOf<K>>>;
  /** Follows the event stream; returns the function that stops it. */
  events: (on: (e: StreamEvent) => void) => () => void;
}

/** An answer of `url`; a refusal throws, in the server's words where it gave some. */
async function getJson<T>(url: string): Promise<Got<T>> {
  // the default mode and no header of its own, so the index's fetch takes the page's preload
  const res = await fetch(url);
  if (!res.ok) {
    let why = `the server answered ${res.status}`;
    try {
      why = ((await res.json()) as { error?: string }).error ?? why;
    } catch {
      // not JSON: the status says it
    }
    throw new Error(why);
  }
  return { reading: res.headers.get("Catalog-Reading") ?? "", value: (await res.json()) as T };
}

/** A stream that ends for good (refused, not dropped) is opened again after this long. */
const REOPEN_MS = 5000;

/** Follows `/api/events` while the page is visible. A browser allows a site six connections, so a stream held by
 *  every hidden tab would starve the seventh; on showing again, `hello` names the server's reading. */
function follow(on: (e: StreamEvent) => void): () => void {
  if (typeof EventSource === "undefined") return () => undefined;
  let stream: EventSource | null = null;
  let again: ReturnType<typeof setTimeout> | null = null;
  const heard = (e: MessageEvent<string>) => {
    let reading = "";
    try {
      reading = (JSON.parse(e.data) as Reload).reading;
    } catch {
      // not a reading: a refresh still follows a reload
    }
    on({ kind: e.type === "reload" ? "reload" : "hello", reading });
  };
  const close = () => {
    if (again !== null) clearTimeout(again);
    again = null;
    stream?.close();
    stream = null;
  };
  const open = () => {
    if (stream !== null || document.visibilityState === "hidden") return;
    on({ kind: "connecting" });
    const s = new EventSource("/api/events");
    stream = s;
    s.addEventListener("hello", heard);
    s.addEventListener("reload", heard);
    s.onerror = () => {
      on({ kind: "down" });
      // the browser retries a dropped stream itself, not a refused one
      if (s.readyState === EventSource.CLOSED) {
        close();
        again = setTimeout(open, REOPEN_MS);
      }
    };
  };
  const onVisibility = () => {
    if (document.visibilityState === "hidden") close();
    else open();
  };
  document.addEventListener("visibilitychange", onVisibility);
  window.addEventListener("pagehide", close);
  window.addEventListener("pageshow", open);
  open();
  return () => {
    document.removeEventListener("visibilitychange", onVisibility);
    window.removeEventListener("pagehide", close);
    window.removeEventListener("pageshow", open);
    close();
  };
}

/** The page's own server. */
export const httpApi: Api = {
  index: () => getJson<CatalogIndex>("/api/catalog"),
  get: <K extends Key>(key: K) => getJson<ValueOf<K>>(urlOf(key)),
  events: follow,
};
