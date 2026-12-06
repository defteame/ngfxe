// SPDX-License-Identifier: MPL-2.0
// Values kept in this browser, each under a prefix the caller names, in the kit's storage: without it (a private
// window, site data blocked) values last for the session. A write shows at once in the site's other tabs, by the
// `storage` event.

import { type KeyStore, pageStorage } from "@ngfxe/ui-kit/storage";

/** How a tab keeps values and hears the other tabs' writes: the browser's (`browserTab`) or a test's. */
export interface Tab {
  /** The tab's storage, every call guarded (the kit's `storageOf`): refused, a read finds nothing and a write keeps
   *  nothing. */
  storage: Pick<KeyStore, "get" | "set">;
  /** Hears the other tabs' writes by storage key (the store's prefix and the key): the new text, or null if removed.
   *  A null key means everything was cleared. */
  listen: (heard: (key: string | null, raw: string | null) => void) => void;
}

/** The page's kept values, shared with the other tabs. */
export interface Store {
  read: <T>(key: string, fallback: T) => T;
  write: (key: string, value: unknown) => void;
  subscribe: (listener: () => void) => () => void;
  /** Forgets what this session read and wrote; a test calls it after clearing the browser's storage. */
  forget: () => void;
}

/** A store over `tab` whose keys are kept under `prefix`; other keys are another app's. */
export function createStore(tab: Tab, prefix: string): Store {
  const listeners = new Set<() => void>();
  /** Values read, written or heard this session, so a read is a stable snapshot and works without storage. */
  const memory = new Map<string, unknown>();
  let listening = false;
  const notify = () => {
    for (const l of listeners) l();
  };

  const heard = (key: string | null, raw: string | null) => {
    if (key === null) memory.clear();
    else if (!key.startsWith(prefix)) return;
    else {
      const own = key.slice(prefix.length);
      let value: unknown = undefined;
      try {
        if (raw !== null) value = JSON.parse(raw);
      } catch {
        // not JSON: the next read goes to storage, else the default
      }
      if (value === undefined) memory.delete(own);
      else memory.set(own, value);
    }
    notify();
  };

  const read = <T>(key: string, fallback: T): T => {
    if (memory.has(key)) return memory.get(key) as T;
    let value = fallback;
    const raw = tab.storage.get(prefix + key);
    if (raw !== null) {
      try {
        value = JSON.parse(raw) as T;
      } catch {
        // not JSON: the default
      }
    }
    memory.set(key, value);
    return value;
  };

  const write = (key: string, value: unknown) => {
    memory.set(key, value);
    tab.storage.set(prefix + key, JSON.stringify(value));
    notify();
  };

  const subscribe = (listener: () => void) => {
    if (!listening) {
      listening = true;
      tab.listen(heard);
    }
    listeners.add(listener);
    return () => listeners.delete(listener);
  };

  const forget = () => {
    memory.clear();
    notify();
  };

  return { read, write, subscribe, forget };
}

/** The browser's tab: the page's storage (the kit's `pageStorage`) and its `storage` event. */
export const browserTab: Tab = {
  storage: pageStorage,
  listen: (heard) => {
    window.addEventListener("storage", (e) => heard(e.key, e.newValue));
  },
};
