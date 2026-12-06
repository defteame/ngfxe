// SPDX-License-Identifier: MPL-2.0
// The page's address on the History API, read with `useSyncExternalStore`. The address is the state, so a view can be
// bookmarked and Back works. `navigate` pushes a new entry or replaces the current one; `beforeNavigate` runs first (a
// draft writes itself to the address).
//
// Each entry keeps where its scrollers stood (`data-scroller="<name>"`): written when it is left, put back after Back
// or Forward once the page is drawn. An entry also says whether it was pushed to open the side panel, so closing the
// panel can go back.

import { useSyncExternalStore } from "react";

/** How the address last changed: the page loaded, a push, a replace, or Back or Forward. */
export type NavKind = "load" | "push" | "replace" | "pop";

export interface Address {
  path: string;
  /** The query, with its `?` (empty without one). */
  search: string;
  /** The fragment, with its `#` (empty without one). */
  hash: string;
  kind: NavKind;
  /** Counts the changes, so each is told apart. */
  n: number;
}

/** What the page keeps in a history entry. */
interface Entry {
  key: string;
  scroll?: Record<string, number>;
  /** Pushed to open the side panel. */
  panel?: boolean;
}

const listeners = new Set<() => void>();
const before = new Set<() => void>();
/** Where each entry's scrollers stood when it was left, by its key. */
const places = new Map<string, Record<string, number>>();
let flushing = false;
let made = 0;
let shown: Address | null = null;
let shownKey = "";

const newKey = () => `${Date.now().toString(36)}-${(made++).toString(36)}`;

function entry(): Entry {
  const state: unknown = window.history.state;
  if (typeof state === "object" && state !== null && typeof (state as Entry).key === "string") return state as Entry;
  const fresh: Entry = { key: newKey() };
  window.history.replaceState(fresh, "");
  return fresh;
}

function read(kind: NavKind): Address {
  const { pathname, search, hash } = window.location;
  shownKey = entry().key;
  return { path: pathname, search, hash, kind, n: (shown?.n ?? 0) + 1 };
}

function emit(kind: NavKind): void {
  shown = read(kind);
  for (const l of listeners) l();
}

/** Where the page's scrollers stand now, by name. */
function scrollers(): Record<string, number> {
  const out: Record<string, number> = {};
  for (const el of document.querySelectorAll<HTMLElement>("[data-scroller]")) {
    const name = el.dataset.scroller;
    if (name !== undefined && name !== "") out[name] = Math.round(el.scrollTop);
  }
  return out;
}

/** Puts the scrollers back once the page is drawn tall enough, trying for a few frames. */
function restore(scroll: Record<string, number>): void {
  let left = Object.entries(scroll).filter(([, top]) => top > 0);
  let frames = 30;
  const step = () => {
    left = left.filter(([name, top]) => {
      const el = document.querySelector<HTMLElement>(`[data-scroller="${CSS.escape(name)}"]`);
      if (el === null || el.scrollHeight - el.clientHeight < top) return true;
      el.scrollTop = top;
      return false;
    });
    if (left.length > 0 && --frames > 0) requestAnimationFrame(step);
  };
  if (left.length > 0) requestAnimationFrame(step);
}

function popped(): void {
  places.set(shownKey, scrollers());
  emit("pop");
  const back = places.get(shownKey) ?? entry().scroll;
  if (back !== undefined) restore(back);
}

function subscribe(listener: () => void): () => void {
  if (listeners.size === 0) window.addEventListener("popstate", popped);
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) window.removeEventListener("popstate", popped);
  };
}

function snapshot(): Address {
  const { pathname, search, hash } = window.location;
  // an address set from outside (a test's) reads as a load
  if (shown?.path !== pathname || shown.search !== search || shown.hash !== hash) shown = read("load");
  return shown;
}

/** Runs `fn` before each navigation; returns the function that stops it. */
export function beforeNavigate(fn: () => void): () => void {
  before.add(fn);
  return () => before.delete(fn);
}

/** Goes to an address in the page: `replace` within a view (a filter, a sort, typing), else a new entry. `panel`
 *  marks the entry as the one that opened the side panel. */
export function navigate(to: string, opts: { replace?: boolean; panel?: boolean } = {}): void {
  if (!flushing) {
    flushing = true;
    try {
      for (const fn of [...before]) fn();
    } finally {
      flushing = false;
    }
  }
  const { pathname, search, hash } = window.location;
  const replace = opts.replace === true;
  if (to === pathname + search + hash && (replace || opts.panel === undefined)) return;
  const now = entry();
  if (replace) {
    window.history.replaceState({ ...now, panel: opts.panel ?? false } satisfies Entry, "", to);
  } else {
    const scroll = scrollers();
    places.set(now.key, scroll);
    window.history.replaceState({ ...now, scroll } satisfies Entry, "");
    window.history.pushState({ key: newKey(), panel: opts.panel === true } satisfies Entry, "", to);
  }
  emit(replace ? "replace" : "push");
}

/** Whether the shown entry was pushed to open the side panel. */
export function panelPushed(): boolean {
  return entry().panel === true;
}

/** Back one entry. */
export function goBack(): void {
  window.history.back();
}

/** The address, kept current. */
export function useAddress(): Address {
  return useSyncExternalStore(subscribe, snapshot);
}

/** Whether a click asks the browser itself to follow the link (a new tab, a download). */
export function forBrowser(e: {
  defaultPrevented: boolean;
  button: number;
  metaKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}): boolean {
  return e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey;
}
