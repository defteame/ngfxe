// SPDX-License-Identifier: MPL-2.0
// The catalog's data in a component: the reading shown, and what a page reads besides it, each with its state.

import { useEffect, useMemo } from "react";
import { useShallow } from "zustand/react/shallow";

import type { Key, ValueOf } from "../model/keys.ts";
import type { Lookups } from "../model/lookups.ts";
import type { CatalogState, Entry, Reading } from "./catalog.ts";
import { useCatalog, useCatalogStore } from "./context.tsx";

/** A key's state in a component: `idle` for no key. */
export interface Resource<T> {
  status: "idle" | "loading" | "ready" | "error";
  value: T | null;
  error: string | null;
  retry: () => void;
}

/** The reading shown. Pages render only once there is one (`app/App.tsx`). */
export function useReading(): Reading {
  const reading = useCatalog((s) => s.reading);
  if (reading === null) throw new Error("no reading yet");
  return reading;
}

/** What pages look up in the reading shown. */
export function useLookups(): Lookups {
  return useReading().lookups;
}

export const usePhase = (): CatalogState["phase"] => useCatalog((s) => s.phase);

export const useLive = (): CatalogState["live"] => useCatalog((s) => s.live);

function resourceOf<T>(entry: Entry | undefined, idle: boolean, retry: () => void): Resource<T> {
  if (idle) return { status: "idle", value: null, error: null, retry };
  if (entry === undefined || entry.status === "loading") return { status: "loading", value: null, error: null, retry };
  if (entry.status === "error") return { status: "error", value: null, error: entry.error, retry };
  return { status: "ready", value: entry.value as T, error: null, retry };
}

/** Wants each key while mounted (the store reads it, and keeps it at a refresh). */
function useWanted(keys: readonly Key[]): void {
  const store = useCatalogStore();
  const joined = keys.join("\n");
  useEffect(() => {
    if (joined === "") return;
    const list = joined.split("\n") as Key[];
    const { want, release } = store.getState();
    for (const k of list) want(k);
    return () => {
      for (const k of list) release(k);
    };
  }, [store, joined]);
}

/** A key's value; a null key reads nothing. */
export function useResource<K extends Key>(key: K | null): Resource<ValueOf<K>> {
  const store = useCatalogStore();
  useWanted(key === null ? [] : [key]);
  const entry = useCatalog((s) => (key === null ? undefined : s.entries.get(key)));
  return useMemo(
    () => resourceOf<ValueOf<K>>(entry, key === null, () => (key === null ? undefined : store.getState().retry(key))),
    [entry, key, store],
  );
}

/** Each key's value, by key, in the keys' order; stable until one of them changes. */
export function useResources<K extends Key>(keys: readonly K[]): Map<K, Resource<ValueOf<K>>> {
  const store = useCatalogStore();
  useWanted(keys);
  const entries = useCatalog(useShallow((s) => keys.map((k) => s.entries.get(k))));
  const joined = keys.join("\n");
  return useMemo(() => {
    const list = (joined === "" ? [] : joined.split("\n")) as K[];
    return new Map(
      list.map((k, i) => [k, resourceOf<ValueOf<K>>(entries[i], false, () => store.getState().retry(k))] as const),
    );
  }, [joined, entries, store]);
}
