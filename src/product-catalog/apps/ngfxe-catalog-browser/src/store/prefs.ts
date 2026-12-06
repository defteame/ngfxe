// SPDX-License-Identifier: MPL-2.0
// Conveniences kept in this browser, the same in each of its tabs: one typed row a key, with its default and its
// parser (stored text is untrusted). A view's state is in its URL, and the appearance is the kit's (`ThemeProvider`).

import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useSyncExternalStore } from "react";

import { COMPARE_MAX, followed, moved, toggled } from "../model/compare.ts";
import { DEFAULT_DETAILS } from "../model/details.ts";
import { productKey } from "../model/keys.ts";
import { DEFAULT_THUMB, type ThumbSize, readThumb } from "../model/thumbs.ts";
import type { SavedView } from "../model/views.ts";
import { type Store, browserTab, createStore } from "../shared/lib/storage.ts";
import { useCatalogStoreOrNull } from "./context.tsx";

/** The side panel's and the facet column's usual widths, in pixels. */
export const PANEL_WIDTH = 560;
export const FILTERS_WIDTH = 256;

interface Row<T> {
  fallback: T;
  parse: (raw: unknown) => T;
}

const row = <T>(fallback: T, parse: (raw: unknown) => T | undefined): Row<T> => ({
  fallback,
  parse: (raw) => parse(raw) ?? fallback,
});

const isText = (x: unknown): x is string => typeof x === "string";
const texts = (raw: unknown) => (Array.isArray(raw) ? raw.filter(isText) : undefined);
const text = (raw: unknown) => (isText(raw) ? raw : undefined);
const textOrNull = (raw: unknown) => (raw === null || isText(raw) ? raw : undefined);
const views = (raw: unknown): SavedView[] | undefined =>
  Array.isArray(raw)
    ? raw.filter(
        (v): v is SavedView =>
          typeof v === "object" &&
          v !== null &&
          isText((v as SavedView).name) &&
          isText((v as SavedView).query) &&
          isText((v as SavedView).list),
      )
    : undefined;
const width = (raw: unknown) => (typeof raw === "number" && Number.isFinite(raw) ? raw : undefined);
const widths = (raw: unknown): Record<string, number> | undefined =>
  typeof raw === "object" && raw !== null && !Array.isArray(raw)
    ? Object.fromEntries(Object.entries(raw).filter((e): e is [string, number] => Number.isFinite(e[1])))
    : undefined;

const ROWS = {
  thumb: row<ThumbSize>(DEFAULT_THUMB, (raw) => readThumb(text(raw)) ?? undefined),
  compare: row<string[]>([], (raw) => texts(raw)?.slice(0, COMPARE_MAX)),
  "details.gallery": row<string>(DEFAULT_DETAILS, text),
  "details.timeline": row<string>(DEFAULT_DETAILS, text),
  /** The facets shown open; null: the list's usual ones. */
  "facets.products": row<string[] | null>(null, texts),
  "facets.hardware": row<string[] | null>(null, texts),
  "views.products": row<SavedView[]>([], views),
  "views.hardware": row<SavedView[]>([], views),
  /** The query a bare address opens in; null: the app's. */
  "opening.products": row<string | null>(null, textOrNull),
  "opening.hardware": row<string | null>(null, textOrNull),
  "widths.products": row<Record<string, number>>({}, widths),
  "widths.hardware": row<Record<string, number>>({}, widths),
  "panel.width": row<number>(PANEL_WIDTH, width),
  /** The docked facet column: its width, and whether it shows. */
  "filters.width": row<number>(FILTERS_WIDTH, width),
  "filters.shown": row<boolean>(true, (raw) => (typeof raw === "boolean" ? raw : undefined)),
};

export type PrefName = keyof typeof ROWS;
export type PrefValue<N extends PrefName> = (typeof ROWS)[N]["fallback"];

/** The page's store: its keys under `ngfxe.catalog.`. */
export const browserStore: Store = createStore(browserTab, "ngfxe.catalog.");

/** Forgets what this session read and wrote; a test calls it after clearing the browser's storage. */
export function forgetStored(): void {
  browserStore.forget();
}

/** The parsed values a store's raw ones gave, so a read stays the same object until its raw value changes. */
const parsed = new WeakMap<object, unknown>();

function read<N extends PrefName>(store: Store, name: N): PrefValue<N> {
  const r: Row<PrefValue<N>> = ROWS[name];
  const raw: unknown = store.read<unknown>(name, undefined);
  if (raw === undefined) return r.fallback;
  if (typeof raw !== "object" || raw === null) return r.parse(raw);
  if (!parsed.has(raw)) parsed.set(raw, r.parse(raw));
  return parsed.get(raw) as PrefValue<N>;
}

/** A kept value and its setter; the same in every tab of the site. */
export function usePref<N extends PrefName>(
  name: N,
  store: Store = browserStore,
): [PrefValue<N>, (next: PrefValue<N> | ((before: PrefValue<N>) => PrefValue<N>)) => void] {
  const value = useSyncExternalStore(store.subscribe, () => read(store, name));
  const set = useCallback(
    (next: PrefValue<N> | ((before: PrefValue<N>) => PrefValue<N>)) => {
      store.write(name, typeof next === "function" ? next(read(store, name)) : next);
    },
    [name, store],
  );
  return [value, set];
}

/** The product types ticked for compare, kept across pages and tabs, in the compare page's column order. */
export interface CompareSet {
  ids: string[];
  has: (id: string) => boolean;
  /** Adds or removes a type; one added is read ahead for the compare page. */
  toggle: (id: string) => void;
  /** Moves the product type at `from` to `to`; the others keep their order. */
  move: (from: number, to: number) => void;
  /** Replaces the set with these, in this order. */
  replace: (ids: readonly string[]) => void;
  clear: () => void;
}

export function useCompare(store: Store = browserStore): CompareSet {
  const [ids, set] = usePref("compare", store);
  const catalog = useCatalogStoreOrNull();
  return {
    ids,
    has: (id) => ids.includes(id),
    toggle: (id) => {
      if (!ids.includes(id)) catalog?.getState().prefetch(productKey(id));
      set((before) => toggled(before, id));
    },
    move: (from, to) => set((before) => moved(before, from, to)),
    replace: (next) => set([...new Set(next)].slice(0, COMPARE_MAX)),
    clear: () => set([]),
  };
}

/** The names a compare page shows: those its address asks for (`asked`), else the compare set. A page showing the set
 *  (the same names, in any order) follows it as it changes in any tab, and a page with no names takes the set's:
 *  `follow` writes them to its address. A page opened on other names keeps them until they are changed there. */
export function useComparedIds(asked: readonly string[] | null, follow: (ids: string[]) => void): readonly string[] {
  const compare = useCompare();
  const key = compare.ids.join(",");
  const set = useMemo(() => (key === "" ? [] : key.split(",")), [key]);
  const was = useRef(set);
  const onFollow = useEffectEvent(follow);
  useEffect(() => {
    const before = was.current;
    was.current = set;
    const next = asked === null ? (set.length > 0 ? set : null) : followed(asked, before, set);
    if (next !== null) onFollow(next);
  }, [set, asked]);
  return asked ?? set;
}
