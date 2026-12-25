// SPDX-License-Identifier: MPL-2.0
// A page its browser closed while a phone ran (a tab put away for its memory, a browser ended and started again, a page
// that crashed): the next load in that tab says so once, at the head of Home, with the phone's Start
// (`../features/home/ClosedLine.tsx`). A phone starts there as at any Start, from its memory as last written.
//
// The page notes the phone that runs, for its own tab, and takes the note away when the phone stops. A note found by the
// next load is of a page that was closed, or that was left (a reload, another address). A page that is left is told so
// (`pagehide`), one that its browser closes by itself is not: so the left page says that it was, by its note's name
// (`LEFT_KEY`).
//
// The note is kept twice, for neither is there each time: the tab's storage outlives the page's process, and the state
// of the tab's history entry comes back with a tab opened again from the browser's saved session. [C] WebKitGTK 2.52.6.
// The left page's word is kept apart from both, in the storage every tab reads, for the next load may already have
// read the note: the entry's state is not written any more as the page is left, and a page loaded in another process
// starts before the one it follows is told. [C] Chrome 153. So the next load looks for that word once the phone's lock
// is free, which the left page lets go of when it is told.
//
// A page left for the back-forward cache says that too: Back loads it again (`../app/leave.ts`), and Home then has the
// line; the app's address opened anew in that tab does not.

import { getJson, setJson, storageOf, type KeyStore } from "@ngfxe/ui-kit/storage";
import type { StoreApi } from "zustand/vanilla";

import { freeWithin, lockOfKey } from "../core/owner";
import { cardOf } from "./phones";
import type { AppState, ClosedPageSlice } from "./state";

/** The note's key, in the tab's storage and in its history entry's state. */
export const RUNNING_KEY = "ngfxe.running";

/** How long the phone's lock may still be held by the page that was closed, ms; past it another tab runs the phone. */
export const CLOSED_LOCK_MS = 5000;

/** The last left page's word, in the storage every tab reads. */
export const LEFT_KEY = "ngfxe.left";

/** How long a left page's word may take to be read here once the phone's lock is free, ms. */
export const LEFT_WORD_MS = 300;

/** The phone that runs, by its key, and the note's own name. */
interface RunningNote {
  key: string;
  id: string;
}

/** A note that the last page of this tab left behind; `anew`: this page was not loaded for Back or as a reload. */
export interface FoundNote extends RunningNote {
  anew: boolean;
}

/** The page the note is kept for, its tab's storage and the storage of every tab. */
export interface NotedPage {
  win: Window;
  tab: KeyStore;
  tabs: KeyStore;
}

/** This page. */
export function thisPage(): NotedPage {
  return {
    win: window,
    tab: storageOf(() => window.sessionStorage),
    tabs: storageOf(() => window.localStorage),
  };
}

function noteOf(x: unknown): RunningNote | null {
  if (typeof x !== "object" || x === null || !("key" in x) || !("id" in x)) return null;
  return typeof x.key === "string" && typeof x.id === "string" ? { key: x.key, id: x.id } : null;
}

/** Whether the page of `note` was left, and not to come back to it: a page closed by its browser was not. */
function wasLeft(note: FoundNote, tabs: KeyStore): boolean {
  const word = getJson(LEFT_KEY, tabs);
  if (typeof word !== "object" || word === null || !("id" in word) || word.id !== note.id) return false;
  return note.anew || !("kept" in word) || word.kept !== true;
}

/** The history entry's state as an object (the app keeps no other state there; an object's other fields stay). */
function entryState(win: Window): Record<string, unknown> {
  const state: unknown = win.history.state;
  return typeof state === "object" && state !== null ? { ...state } : {};
}

function keep({ win, tab }: NotedPage, note: RunningNote | null): void {
  if (note === null) tab.remove(RUNNING_KEY);
  else setJson(RUNNING_KEY, note, tab);
  const { [RUNNING_KEY]: had, ...rest } = entryState(win);
  if (note === null && had === undefined) return;
  const state = note === null ? rest : { ...rest, [RUNNING_KEY]: note };
  try {
    win.history.replaceState(Object.keys(state).length === 0 ? null : state, "");
  } catch {
    // a page that may not touch its history: the tab's storage has the note
  }
}

/** The note this tab's last page left behind, or null; it is taken away, so it is looked at once. */
export function takeNote(page: NotedPage = thisPage()): FoundNote | null {
  const note = noteOf(getJson(RUNNING_KEY, page.tab)) ?? noteOf(entryState(page.win)[RUNNING_KEY]);
  keep(page, null);
  if (note === null) return null;
  const how = page.win.performance.getEntriesByType("navigation")[0] as PerformanceNavigationTiming | undefined;
  return { ...note, anew: how?.type === "navigate" };
}

let notes = 0;

/** Keeps the note while a phone runs, and says it when the page is left; a phone started takes Home's line away. */
export function watchRunning(store: StoreApi<AppState>, page: NotedPage = thisPage()): void {
  let noted: RunningNote | null = null;
  const say = (note: RunningNote, kept: boolean) => {
    setJson(LEFT_KEY, { id: note.id, kept }, page.tabs);
  };
  const off = store.subscribe((s) => {
    const key = s.phone?.key ?? null;
    if (key === (noted?.key ?? null)) return;
    // a stop's word too: a tab copied from this one has the note
    if (noted !== null) say(noted, false);
    notes += 1;
    noted = key === null ? null : { key, id: `${String(page.win.performance.timeOrigin)}/${String(notes)}` };
    keep(page, noted);
    if (key !== null) s.dismissClosed();
  });
  const left = (e: PageTransitionEvent) => {
    // once: a page back from the cache loads again at once, and that leaving is not the person's
    page.win.removeEventListener("pagehide", left);
    off();
    if (noted !== null) say(noted, e.persisted);
  };
  page.win.addEventListener("pagehide", left);
}

/** Has Home say that the page was closed while the phone of `note` ran, once the library lists it as one that can run and
 *  no other tab runs it; nothing said where that page was left, or where a phone was started meanwhile. */
export async function sayClosed(
  store: StoreApi<AppState>,
  note: FoundNote,
  page: NotedPage = thisPage(),
): Promise<void> {
  const { key } = note;
  const listed = await new Promise<boolean>((done) => {
    const look = (s: AppState): boolean => {
      const here = cardOf(s, key);
      if (here === undefined && s.phase !== "failed" && (s.library === null || s.scanning)) return false;
      done(here?.why === null);
      return true;
    };
    if (look(store.getState())) return;
    const off = store.subscribe((s) => {
      if (look(s)) off();
    });
  });
  if (!listed) return;
  const busy = () => store.getState().phone !== null;
  const lock = lockOfKey(key);
  if (lock !== null && !(await freeWithin(lock, CLOSED_LOCK_MS, busy))) return;
  await new Promise((ok) => setTimeout(ok, LEFT_WORD_MS));
  if (!busy() && !wasLeft(note, page.tabs)) store.setState({ closedPhone: key });
}

export function closedPageSlice(set: (patch: Pick<ClosedPageSlice, "closedPhone">) => void): ClosedPageSlice {
  return {
    closedPhone: null,
    dismissClosed() {
      set({ closedPhone: null });
    },
  };
}
