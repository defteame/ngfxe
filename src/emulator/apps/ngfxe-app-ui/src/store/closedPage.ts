// SPDX-License-Identifier: MPL-2.0
// A page its browser closed while a phone ran (a tab put away for its memory, a browser ended and started again, a page
// that crashed): the next load in that tab starts that phone again by itself, as its Start would, from its memory as last
// written, and says so for a moment (`../features/phone/stage/BackNote.tsx`). Its view is Fit then, whatever size it had:
// a large one may be what the browser had no memory for. Where it is closed again within `AGAIN_MS` of that, or the phone
// keeps no memory, nothing starts by itself: Home says so once, at its head, with the phone's Start
// (`../features/home/ClosedLine.tsx`).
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
// A page left for the back-forward cache says that too: Back loads it again (`../app/leave.ts`), and its phone runs again
// then, each time, said without that reason; not at the app's address opened anew in that tab.

import { getJson, setJson, storageOf, type KeyStore } from "@ngfxe/ui-kit/storage";
import type { StoreApi } from "zustand/vanilla";

import { freeWithin, lockOfKey } from "../core/owner";
import { CAME_BACK, CAME_BACK_SHORT, failed } from "../model/status/status";
import { cardOf, startsAsSaved } from "./phones";
import type { AppState, ClosedPageSlice } from "./state";

/** The note's key, in the tab's storage and in its history entry's state. */
export const RUNNING_KEY = "ngfxe.running";

/** How long the phone's lock may still be held by the page that was closed, ms; past it another tab runs the phone. */
export const CLOSED_LOCK_MS = 5000;

/** The last left page's word, in the storage every tab reads. */
export const LEFT_KEY = "ngfxe.left";

/** How long a left page's word may take to be read here once the phone's lock is free, ms. */
export const LEFT_WORD_MS = 300;

/** The start's view waits no longer than this for a phone that comes back, ms. */
const BACK_VIEW_MS = 8000;

/** A phone started by itself is not started so again within this long, ms: a page that its browser closes each time would
 *  never come to rest. */
export const AGAIN_MS = 10 * 60_000;

/** The phone that runs, by its key, and the note's own name; `back`: when it was started by itself (none: a person
 *  started it), ms since 1970. */
interface RunningNote {
  key: string;
  id: string;
  back?: number;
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
  if (typeof x.key !== "string" || typeof x.id !== "string") return null;
  return { key: x.key, id: x.id, ...("back" in x && typeof x.back === "number" ? { back: x.back } : {}) };
}

/** How a page with a note ended: `closed` by its browser, `left`, or left and come `back` to. */
type End = "closed" | "left" | "back";

/** How the page of `note` ended, by the left page's word: a page closed by its browser has none. */
function endOf(note: FoundNote, tabs: KeyStore): End {
  const word = getJson(LEFT_KEY, tabs);
  if (typeof word !== "object" || word === null || !("id" in word) || word.id !== note.id) return "closed";
  return !note.anew && "kept" in word && word.kept === true ? "back" : "left";
}

/** Whether the phone of `note` may be started by itself at `now`: after a closed page not so soon after the last time. */
function mayComeBack({ back }: RunningNote, end: End, now: number): boolean {
  return end === "back" || (end === "closed" && (back === undefined || Math.abs(now - back) >= AGAIN_MS));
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
    // one that has failed runs no more
    const key = s.phone === null || failed(s.phone.state) ? null : s.phone.key;
    if (key === (noted?.key ?? null)) return;
    // a stop's word too: a tab copied from this one has the note
    if (noted !== null) say(noted, false);
    notes += 1;
    const id = `${String(page.win.performance.timeOrigin)}/${String(notes)}`;
    const back = s.cameBack?.key === key ? s.cameBack.at : undefined;
    noted = key === null ? null : { key, id, ...(back === undefined ? {} : { back }) };
    keep(page, noted);
    if (key !== null) s.dismissClosed();
    else if (s.cameBack !== null) store.setState({ cameBack: null });
  });
  const left = (e: PageTransitionEvent) => {
    // once: a page back from the cache loads again at once, and that leaving is not the person's
    page.win.removeEventListener("pagehide", left);
    off();
    if (noted !== null) say(noted, e.persisted);
  };
  page.win.addEventListener("pagehide", left);
}

/** How the page ended while the phone of `note` ran, told once the library lists it as one that can run and no other tab
 *  runs it; `left` too where either is not so, or where a phone was started meanwhile. */
async function ended(store: StoreApi<AppState>, note: FoundNote, page: NotedPage): Promise<End> {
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
  if (!listed) return "left";
  const busy = () => store.getState().phone !== null;
  const lock = lockOfKey(key);
  if (lock !== null && !(await freeWithin(lock, CLOSED_LOCK_MS, busy))) return "left";
  await new Promise((ok) => setTimeout(ok, LEFT_WORD_MS));
  return busy() ? "left" : endOf(note, page.tabs);
}

/** The page once it is seen: a browser may load the tabs of its last session in the background. */
function seen({ win }: NotedPage): Promise<void> {
  const { document } = win;
  if (document.visibilityState !== "hidden") return Promise.resolve();
  return new Promise((ok) => {
    const look = () => {
      if (document.visibilityState === "hidden") return;
      document.removeEventListener("visibilitychange", look);
      ok();
    };
    document.addEventListener("visibilitychange", look);
  });
}

/** The start's view stays for a phone that is likely to come back (`afterClosed`, called once the store has started), so
 *  no Home comes and goes before it: `BACK_VIEW_MS` at most, and not in a tab loaded anew, which may be a second one
 *  beside the page whose note it has a copy of. */
export function awaitBack(store: StoreApi<AppState>, note: FoundNote, page: NotedPage = thisPage()): void {
  if (note.anew || !mayComeBack(note, endOf(note, page.tabs), Date.now())) return;
  store.setState({ goesOn: true });
  setTimeout(() => {
    store.setState({ goesOn: false });
  }, BACK_VIEW_MS);
}

/** What comes after a page that its browser closed while the phone of `note` ran, or that was left and come back to: the
 *  phone started again and that said, or Home's line. Nothing where that page was left for good, where another tab runs
 *  the phone or one was started meanwhile. */
export async function afterClosed(
  store: StoreApi<AppState>,
  note: FoundNote,
  page: NotedPage = thisPage(),
): Promise<void> {
  const { key } = note;
  try {
    const end = await ended(store, note, page);
    if (end === "left") return;
    if (mayComeBack(note, end, Date.now()) && startsAsSaved(store.getState(), key)) {
      await seen(page);
      store.setState({ cameBack: { key, at: Date.now() } });
      await store.getState().startPhone(key);
    }
    const { phone } = store.getState();
    if (phone === null) store.setState({ closedPhone: key, cameBack: null });
    else if (phone.key === key && !failed(phone.state)) {
      store.getState().showNotice({ text: end === "back" ? CAME_BACK_SHORT : CAME_BACK, error: false });
    }
  } finally {
    store.setState({ goesOn: false });
  }
}

export function closedPageSlice(set: (patch: Pick<ClosedPageSlice, "closedPhone">) => void): ClosedPageSlice {
  return {
    closedPhone: null,
    cameBack: null,
    dismissClosed() {
      set({ closedPhone: null });
    },
  };
}
