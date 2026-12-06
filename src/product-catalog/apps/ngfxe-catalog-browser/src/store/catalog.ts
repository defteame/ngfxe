// SPDX-License-Identifier: MPL-2.0
// The server's data as the page holds it: one reading (its index's lookups) and an entry for each key read under it.
//
// A new reading swaps in whole: a refresh gets the index, then every wanted key under it, and publishes them in one
// `set`, so the page never shows two readings mixed. An answer of another reading than the one asked is dropped; one
// of a newer reading starts a refresh. Keys are wanted by the hooks that show them (counted); at a refresh the
// unwanted go, and at most 32 searches are kept.

import { createStore, type StoreApi } from "zustand/vanilla";

import { errorText } from "@ngfxe/host-web/text";

import { type Key, isNewer, isSearch } from "../model/keys.ts";
import { type Lookups, lookupsOf } from "../model/lookups.ts";
import type { CatalogIndex } from "../model/wire.ts";
import type { Api, Got, StreamEvent } from "./api.ts";

export type Entry<T = unknown> =
  { status: "loading" } | { status: "ready"; value: T } | { status: "error"; error: string };

/** A reading of the catalog: its id, and what pages look up in its index. */
export interface Reading {
  id: string;
  lookups: Lookups;
}

export interface CatalogState {
  phase: "starting" | "ready" | "failed";
  /** Why the first index could not be read. */
  startError: string | null;
  reading: Reading | null;
  /** The event stream: following the server's changes, connecting, or down (a reopen stays down until its hello). */
  live: "live" | "connecting" | "off";
  /** A newer reading is being read. */
  refreshing: boolean;
  /** Why the last refresh failed; the reading shown stays. */
  refreshError: string | null;
  entries: ReadonlyMap<Key, Entry>;
}

export interface CatalogActions {
  /** Reads the first index (unless preset) and follows the event stream; returns the function that stops it. */
  start: () => () => void;
  refresh: () => Promise<void>;
  /** Reads a failed key again. */
  retry: (key: Key) => void;
  want: (key: Key) => void;
  release: (key: Key) => void;
  /** Reads a key ahead of a page that will want it. */
  prefetch: (key: Key) => void;
}

export type Catalog = CatalogState & CatalogActions;
export type CatalogStore = StoreApi<Catalog>;

/** The most searches kept; the oldest unwanted go first. */
export const SEARCHES_KEPT = 32;

function readingOf(index: CatalogIndex, id: string): Reading {
  return { id: id === "" ? index.reading : id, lookups: lookupsOf(index) };
}

/** A store over `api`; `preset` starts it ready on an index (a test's). */
export function createCatalog(api: Api, preset?: { index: CatalogIndex }): CatalogStore {
  /** How many hooks want each key. */
  const wants = new Map<Key, number>();
  /** The refresh running, by number; a newer one supersedes it. */
  let seq = 0;
  let running = false;
  /** The newest reading heard of while a refresh ran: if the refresh got an older one, another follows. */
  let heard: string | null = null;

  const wanted = () => [...wants].filter(([, n]) => n > 0).map(([k]) => k);
  const takeHeard = (): string | null => {
    const id = heard;
    heard = null;
    return id;
  };

  return createStore<Catalog>()((set, get) => {
    const putEntry = (key: Key, entry: Entry) => {
      const entries = new Map(get().entries);
      entries.set(key, entry);
      if (isSearch(key)) {
        // past the limit, the oldest unwanted searches go
        let over = [...entries.keys()].filter(isSearch).length - SEARCHES_KEPT;
        for (const k of entries.keys()) {
          if (over <= 0) break;
          if (isSearch(k) && k !== key && (wants.get(k) ?? 0) === 0) {
            entries.delete(k);
            over--;
          }
        }
      }
      set({ entries });
    };

    /** Starts a refresh for reading `id`, unless it is shown or one is running (which then checks again). */
    const follow = (id: string) => {
      const shown = get().reading?.id ?? null;
      if (id !== "" && id === shown) return;
      if (running) {
        if (heard === null || id === "" || isNewer(id, heard)) heard = id;
        return;
      }
      void refresh();
    };

    /** Reads `key` under the reading shown. */
    const load = (key: Key) => {
      const asked = get().reading?.id ?? null;
      if (asked === null) return;
      putEntry(key, { status: "loading" });
      api.get(key).then(
        (got) => {
          if (get().reading?.id !== asked) return;
          if (got.reading !== "" && got.reading !== asked) {
            // another reading's answer: a newer one is read whole, and this key with it
            if (isNewer(got.reading, asked)) follow(got.reading);
            return;
          }
          putEntry(key, { status: "ready", value: got.value });
        },
        (e: unknown) => {
          if (get().reading?.id === asked) putEntry(key, { status: "error", error: errorText(e) });
        },
      );
    };

    const refresh = async (): Promise<void> => {
      const mine = ++seq;
      running = true;
      heard = null;
      // a Try again after a failed start shows the start again
      const phase = get().phase;
      if (phase === "ready") set({ refreshing: true });
      else if (phase === "failed") set({ phase: "starting", startError: null });
      let reading: Reading;
      const entries = new Map<Key, Entry>();
      try {
        const got = await api.index();
        if (mine !== seq) return;
        reading = readingOf(got.value, got.reading);
        const keys = wanted();
        const answers = await Promise.all(
          keys.map((k) =>
            api.get(k).then(
              (a: Got<unknown>) => ({ ok: true as const, a }),
              (e: unknown) => ({ ok: false as const, e }),
            ),
          ),
        );
        if (mine !== seq) return;
        for (const [i, key] of keys.entries()) {
          const answer = answers[i];
          if (answer === undefined) continue;
          if (!answer.ok) entries.set(key, { status: "error", error: errorText(answer.e) });
          else if (answer.a.reading === "" || answer.a.reading === reading.id)
            entries.set(key, { status: "ready", value: answer.a.value });
          else if (isNewer(answer.a.reading, reading.id)) {
            // the server moved on while this one was read: read the newer one whole
            running = false;
            void refresh();
            return;
          }
        }
      } catch (e) {
        if (mine !== seq) return;
        running = false;
        if (get().phase === "ready") set({ refreshing: false, refreshError: errorText(e) });
        else set({ phase: "failed", startError: errorText(e) });
        return;
      }
      running = false;
      set({ phase: "ready", startError: null, reading, entries, refreshing: false, refreshError: null });
      // a key wanted after the refresh began is read under the new reading
      for (const key of wanted()) if (!entries.has(key)) load(key);
      const next = takeHeard();
      if (next !== null && next !== reading.id && (next === "" || isNewer(next, reading.id))) void refresh();
    };

    const onEvent = (e: StreamEvent) => {
      if (e.kind === "connecting") {
        if (get().live === "live") set({ live: "connecting" });
      } else if (e.kind === "down") set({ live: "off" });
      else {
        if (get().live !== "live") set({ live: "live" });
        follow(e.reading);
      }
    };

    const index = preset?.index;
    return {
      phase: index === undefined ? "starting" : "ready",
      startError: null,
      reading: index === undefined ? null : readingOf(index, index.reading),
      live: "connecting",
      refreshing: false,
      refreshError: null,
      entries: new Map(),

      start: () => {
        if (get().reading === null && !running) void refresh();
        return api.events(onEvent);
      },
      refresh,
      retry: (key) => {
        if (get().entries.get(key)?.status === "error") load(key);
      },
      want: (key) => {
        wants.set(key, (wants.get(key) ?? 0) + 1);
        if (!get().entries.has(key)) load(key);
      },
      release: (key) => {
        const n = (wants.get(key) ?? 0) - 1;
        if (n > 0) wants.set(key, n);
        else wants.delete(key);
      },
      prefetch: (key) => {
        if (!get().entries.has(key)) load(key);
      },
    };
  });
}
