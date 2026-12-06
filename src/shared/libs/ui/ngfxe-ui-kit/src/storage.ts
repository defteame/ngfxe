// SPDX-License-Identifier: MPL-2.0
// The page's storage (`localStorage`), every call guarded: where the browser refuses it (site data blocked, some
// private windows) a read finds nothing and a write keeps nothing. No imports, so the smallest page can use it.

/** A page's preferences, kept by key. */
export interface KeyStore {
  get(key: string): string | null;
  set(key: string, value: string): void;
  remove(key: string): void;
}

/** The storage `get` gives (a window's `localStorage`), every call guarded: a getter that throws is a refused one. */
export function storageOf(get: () => Storage): KeyStore {
  return {
    get(key) {
      try {
        return get().getItem(key);
      } catch {
        return null;
      }
    },
    set(key, value) {
      try {
        get().setItem(key, value);
      } catch {
        // refused: the value lasts the page's life
      }
    },
    remove(key) {
      try {
        get().removeItem(key);
      } catch {
        // refused: nothing kept to remove
      }
    },
  };
}

/** The page's `localStorage`. */
export const pageStorage: KeyStore = storageOf(() => globalThis.localStorage);

/** Forgets every value the page keeps: its `localStorage`, and with `session` its `sessionStorage`; a refused one
 *  keeps nothing anyway. */
export function clearStorage(which: "local" | "session" = "local"): void {
  try {
    (which === "session" ? globalThis.sessionStorage : globalThis.localStorage).clear();
  } catch {
    // refused: nothing kept to forget
  }
}

/** The value kept at `key` as JSON; null where none is kept or it does not parse. */
export function getJson(key: string, store: Pick<KeyStore, "get"> = pageStorage): unknown {
  const text = store.get(key);
  if (text === null) return null;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return null;
  }
}

/** Keeps `value` at `key` as JSON. */
export function setJson(key: string, value: unknown, store: Pick<KeyStore, "set"> = pageStorage): void {
  store.set(key, JSON.stringify(value));
}
