// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Toaster (MIT, new-york-v4) over sonner (MIT), in the theme's tokens. Its hotkey is off: sonner's Alt+T
// would also catch the phone's Alt+Shift+T. The kit places toasts so they never cover a primary action or what a person
// taps:
//
// - On a plain page: bottom centre above a status bar under a pointer; at the top under the top bar under a finger or
//   on a phone-shaped window, where the thumb's actions and docked dialogs are at the bottom.
// - On a page that names what to keep clear (`useToastRoom`: the running phone, its keys and screens), in a lane no key
//   or screen stands under (`toastLane`): on a larger window along the stage's top, from its right; on a phone-shaped
//   window just above the bar under the stage (along the stage's top when turned on its side); only where no such lane
//   is clear, the bar's own band (`useToastOverBar`: the bar's words make way meanwhile). A lane holds one toast at a
//   time, searched at that toast's own height (its words measured as drawn), so the box tested is the box drawn; words
//   a band's one line cannot hold grow out of the band rather than be cut (on a phone-shaped window across the whole
//   bar, so they rise the least and never up a narrow band over the keys). Over the bar's row a press outside the
//   toast's own buttons is the bar's, so View and Menu answer while it shows, and a toast on a lane's foot comes and
//   goes where it stands, never sliding over the bar (`../styles.css`). A lane also avoids what the page marks
//   `data-toast-clear`, and where none is clear the toast ends short of it. A toast that stays until it is dismissed narrows a step at a time, as wide as is clear; on a
//   phone-shaped window it never stands in the bar's band nor over its controls, but where no lane across the stage
//   is clear in the page's own place at the top, as while a sheet is open.
// - Never over an open dialog, sheet, menu or popover (`../toast-clear.ts`), nor over a menu's title: in a lane clear of
//   it, else at the top centre where there is room above it, else a non-error notice waits until it closes and a toast
//   already shown steps out of sight meanwhile, never over its head or its close. A toast that stepped aside moves once:
//   it stays there as the menu closes, never back under the pointer that chose in it (`Standing`). A phone turned on its
//   side keeps a larger window's toast, never one across its whole width.
// - On a quiet page (`ToastRoom.quiet`: a phone with the screen to itself), a non-error notice is held
//   (`useHeldNotices`), the page showing a count badge and the notices on request; an error is a toast in its lane as
//   above. One that is on the page as it becomes quiet is held with them (`holdShown`).
//
// Pages post notices through `notify` (beside sonner's `toast`), which makes that choice. A toast's action is the kit's
// outline button; every toast has its close, the kit's ghost × at its top end (*Close*), in a room kept for it beside
// the words, which a swipe matches. Its buttons stand beside its words, or under them where beside them the words
// would have a narrow column (`../styles.css`). A notice is never cut: its words wrap, the toast as tall as they are,
// and only past most of the window's height (`WORDS_MOST`) they scroll, under a wheel, a finger or the keyboard
// (`../styles.css`). It stays as long as its words take to read (`noticeMs`), longer while the pointer is over it or
// the keyboard is in it; a warning, an error or one with an action stays until it is closed, by its × as every other.
// Every notice is also kept, the last `RECENT_MAX`, for a page to show again (`useRecentNotices`).
//
// shadcn/ui's notice, as its licence asks:
//
// ```text
// Copyright (c) 2023 shadcn
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
// ```

import { CircleCheckIcon, InfoIcon, Loader2Icon, OctagonXIcon, TriangleAlertIcon, XIcon } from "lucide-react";
import { useEffect, useReducer, useState, useSyncExternalStore, type CSSProperties } from "react";
import { Toaster as Sonner, toast, useSonner, type ExternalToast, type ToasterProps } from "sonner";

import { boxOf, frameNow } from "../frame";
import { useLayout } from "../layout";
import { onToastClear, toastClearBoxes, toastClearVersion } from "../toast-clear";
import { tokenPx } from "../tokens";
import { cn } from "../utils";
import { buttonVariants } from "./button";
import { keepDesignators } from "./designators";

/** A box of the window, CSS pixels. */
export interface ToastBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** What toasts keep clear of on a page (`useToastRoom`): the stage, where `clear` says whether a box (window pixels)
 *  leaves what is tapped clear; and the bar's band (over the stage, or under it on a phone-shaped window; none while
 *  the bars are away), always free to use. */
export interface ToastRoom {
  stage: ToastBox;
  clear: (box: ToastBox) => boolean;
  bar: ToastBox | null;
  /** The display of a phone that leaves no place clear: a toast stands over its foot, never over a key. */
  over?: ToastBox | null;
  /** A notice that is no error held, not drawn. */
  quiet?: boolean;
  /** Narrower than a notice: its words take the lane's whole width, under its close, with no icon. */
  slim?: boolean;
}

/** Where the toasts stand (window pixels): the stack's top left corner, its width and its height (the room the toast
 *  has: its words whole where they need more than the lane's own); `compact`, one line each, a bar's band. */
export interface ToastLane {
  left: number;
  top: number;
  width: number;
  height: number;
  compact: boolean;
  /** Its padding tighter: a narrow band's toast, out of the band. */
  two?: boolean;
  /** Standing on this line (client pixels) and rising from it: above the band's bar (`top` then the highest it
   *  reaches). */
  foot?: number;
  /** In a bar's band, across it. */
  band?: true;
}

/** A lane's sizes in CSS pixels, from the theme (`--toast-*`, read through `../tokens.ts`): a toast's width and the
 *  narrowest lane on the stage; a toast's maximum height (two title lines and one description line), a compact one's
 *  (in a bar's band) and a two-line one's out of a narrow band; the inset from the stage's edges; the search step. */
export const TOAST_LANE = {
  get width() {
    return tokenPx("--toast-width");
  },
  get narrow() {
    return tokenPx("--toast-width-narrow");
  },
  get height() {
    return tokenPx("--toast-height");
  },
  get band() {
    return tokenPx("--toast-band");
  },
  get two() {
    return 2 * tokenPx("--text-body--line-height") + 12;
  },
  get inset() {
    return tokenPx("--toast-inset");
  },
  get step() {
    return tokenPx("--toast-step");
  },
};

const overlaps = (a: ToastBox, b: ToastBox) =>
  a.left < b.left + b.width && b.left < a.left + a.width && a.top < b.top + b.height && b.top < a.top + a.height;

/** Where toasts stand in a room: `phone` for a phone-shaped window's place, else a larger window's; `avoid`, the boxes
 *  a lane never stands over (`data-toast-clear`); `need`, the toast's words' height at a width (its padding apart),
 *  which a lane holds whole: where the lane's own height is less, the lane is searched at the words' height, and where
 *  no such lane is clear, the toast grows out of the bar's band rather than cut its words. A toast that stays until it
 *  is dismissed (`stays`) is as wide as a clear lane lets it be, from its own width down a step at a time (not straight
 *  to a narrow lane's); on a phone-shaped window it never stands in the bar's band or over the bar's controls: where
 *  no lane across the stage is clear, none (null: the page's own place, at the top, as while a sheet is open). */
export function toastLane(
  room: ToastRoom,
  phone: boolean,
  avoid: readonly ToastBox[] = [],
  need: (width: number) => number = () => 0,
  stays = false,
): ToastLane | null {
  const { stage, bar } = room;
  // the sizes read once for the whole search
  const L = { ...TOAST_LANE };
  const ok = (b: ToastBox) => room.clear(b) && !avoid.some((a) => overlaps(a, b));
  // the bar at the stage's foot: under it, or over its foot where hidden bars come back
  const under = bar !== null && bar.top + bar.height / 2 > stage.top + stage.height / 2;
  // a toast's height at a width with the padding it has there (16 px a side; 6 in a narrow band's lane)
  const tall = (w: number, least: number, pad = 32) => Math.max(least, need(w) + pad);
  // along the stage's top (or its foot), from its right: a toast's width, then narrower (to `least`), each at its
  // height there (`height`); a toast that stays, a step narrower at a time
  const along = (height: (w: number) => number, foot = false, least = L.narrow): ToastBox | null => {
    const most = Math.min(L.width, stage.width - 2 * L.inset);
    const tried =
      stays && L.step > 0
        ? Array.from({ length: Math.max(0, Math.floor((most - least) / L.step)) + 1 }, (_, i) => most - i * L.step)
        : [most, 300, L.narrow];
    const widths = [...tried, least].filter(
      (w, i, all) => w >= least && w <= stage.width - 2 * L.inset && all.indexOf(w) === i,
    );
    for (const w of widths) {
      const h = height(w);
      const top = foot ? stage.top + stage.height - L.inset - h : stage.top + L.inset;
      for (let x = stage.left + stage.width - L.inset - w; x >= stage.left + L.inset - 1e-6; x -= L.step) {
        const b = { left: x, top, width: w, height: h };
        if (ok(b)) return b;
      }
    }
    return null;
  };
  // where no lane is clear: how far a toast goes to the right, short of what the page marks there
  const end = (b: ToastBox) =>
    avoid.reduce(
      (to, a) => (overlaps(a, b) && a.left - 4 - b.left >= L.narrow ? Math.min(to, a.left - 4) : to),
      b.left + b.width,
    );
  // across the bar's band, 4 px above the bar's own 48 px at its foot (a bar under the safe area reaches above them);
  // words a band's one line cannot hold: the toast stands in the band and grows out of it, over the stage (up from a
  // bar at the stage's foot)
  const band = (b: ToastBox): ToastLane => {
    const width = b.width - 16;
    const top = b.top + b.height - 4 - L.band;
    const words = need(width);
    if (words <= L.band) return { left: b.left + 8, top, width, height: L.band, compact: true, band: true };
    const height = tall(width, L.band);
    return under
      ? { left: b.left + 8, top: top + L.band - height, width, height, compact: false, band: true, foot: top + L.band }
      : { left: b.left + 8, top, width, height, compact: false, band: true };
  };
  if (!phone) {
    // a larger window: along the stage's top, from its right; else across the bar's band
    const s = along((w) => tall(w, L.height));
    if (s) return { left: s.left, top: s.top, width: s.width, height: s.height, compact: false };
    if (bar) return band(bar);
  } else {
    // a phone-shaped window: just above the bar under the stage (two lines, else one); else along the stage's top;
    // else rising from the band's foot over the stage's edge; else the band, one line, or words it cannot hold across
    // the whole bar rising from its foot (the fewest lines, so the least over the stage). Turned on its side, with no
    // bar: along the top, else from its right where clear, else along the foot
    const w = stage.width - 16;
    const two = tall(w, L.two, 12);
    if (bar && under) {
      const foot = bar.top - 4;
      const lane = { left: stage.left + 8, top: foot - two, width: w, height: two };
      if (lane.top >= stage.top && ok(lane)) return { ...lane, compact: false, two: true, foot };
      const one = { left: stage.left + 8, top: foot - L.band, width: w, height: L.band };
      if (need(w) <= L.band && one.top >= stage.top && ok(one)) return { ...one, compact: true, foot };
    }
    const high = { left: stage.left + 8, top: stage.top + 8, width: w, height: two };
    if (ok(high) && (bar === null || !under || high.top + high.height <= bar.top))
      return { ...high, compact: false, two: true };
    // a toast that stays: not in the bar's band, nor over its controls until it is dismissed, but the page's own place
    if (stays && bar) return null;
    if (bar) {
      const b = band(bar);
      const foot = bar.top + bar.height - 4;
      const h = tall(b.width, L.two, 12);
      const rising = { left: b.left, top: foot - h, width: b.width, height: h };
      if (under && rising.top >= stage.top && ok(rising)) return { ...rising, compact: false, two: true, foot };
      // words the band's line cannot hold: not up the band's narrow width over the phone's keys, but across the whole
      // bar (over its own controls while it shows), where they take the fewest lines
      if (under && !b.compact) {
        const at = (wide: number) => {
          const h = tall(wide, L.two, 12);
          return { left: stage.left + 8, top: foot - h, width: wide, height: h };
        };
        return { ...at(end(at(w)) - stage.left - 8), compact: false, two: true, foot };
      }
      return b;
    }
    // no bar (a phone-shaped window on its side): along the stage's top from its right, one line, where clear, else
    // along its foot, beside the phone and narrower if needed
    const line = (x: number) => (need(x) <= L.band ? L.band : tall(x, L.band));
    const s =
      along(line) ?? along(line, true) ?? along(line, false, L.narrow * 0.7) ?? along(line, true, L.narrow * 0.7);
    if (s) return { left: s.left, top: s.top, width: s.width, height: s.height, compact: s.height === L.band };
  }
  // nowhere clear: over the display's foot, at its right; else in the stage's top right corner, short of the stage's end,
  // on a page on its side as wide as hides the least of the phone's display
  const most = Math.min(L.width, stage.width - 2 * L.inset);
  const sized = (w: number) => {
    const compact = phone && need(w) <= L.band;
    return { width: w, height: compact ? L.band : tall(w, L.height), compact };
  };
  const { over = null } = room;
  const own = sized(most);
  if (over !== null && over.width >= most + 2 * L.inset && over.height >= own.height + 2 * L.inset) {
    const foot = over.top + over.height - L.inset;
    const b = { ...own, left: over.left + over.width - L.inset - most, top: foot - own.height };
    if (!avoid.some((a) => overlaps(a, b))) return { ...b, foot };
  }
  const corner = (w: number) => {
    const size = sized(w);
    const top = Math.min(stage.top + L.inset, stage.top + stage.height - L.inset - size.height);
    const right = end({ left: stage.left + stage.width - L.inset - w, top, width: w, height: size.height });
    return { ...size, left: Math.max(stage.left + L.inset, right - w), top };
  };
  const first = corner(most);
  if (!phone || over === null || !(L.step > 0)) return first;
  const hidden = (b: ToastBox) =>
    Math.max(0, Math.min(b.left + b.width, over.left + over.width) - Math.max(b.left, over.left)) *
    Math.max(0, Math.min(b.top + b.height, over.top + over.height) - Math.max(b.top, over.top));
  let best = first;
  for (let w = most - L.step; w >= L.narrow * 0.7; w -= L.step) {
    const b = corner(w);
    if (hidden(b) < hidden(best)) best = b;
  }
  return best;
}

/** Where the front toast stands, kept until something opens over it: in a room its lane, with what the lane was found
 *  for; on a plain page the top, where it stepped out of an overlay's way (`lane` null). */
export interface Standing {
  toast: string | number;
  lane: ToastLane | null;
  room: ToastRoom | null;
  phone: boolean;
  /** The height of its words at the lane's width. */
  words: number;
}

/** The lane the toast keeps: the one it stands in (`was`) while the toast, its room, the kind of window and its words
 *  are the same and nothing in `avoid` has come over it; null where a lane is to be found anew. */
export function laneKept(
  was: Standing | null,
  now: { toast: string | number | undefined; room: ToastRoom; phone: boolean },
  avoid: readonly ToastBox[],
  need: (width: number) => number,
): ToastLane | null {
  if (was === null || was.toast !== now.toast || was.room !== now.room || was.phone !== now.phone) return null;
  const { lane } = was;
  return lane !== null && need(lane.width) === was.words && !avoid.some((a) => overlaps(a, lane)) ? lane : null;
}

/** A plain page's toasts: under a finger, below the top bar and the safe area; under a pointer, above the status bar
 *  (`--toast-under-bar`, `--toast-above-bar`). */
const UNDER_BAR = "calc(var(--safe-top) + var(--toast-under-bar))";
const ABOVE_BAR = "var(--toast-above-bar)";

/** Where a toast stands while overlays (dialogs, sheets, menus, popovers) are open (the page's pixels, `vw` × `vh`): `as`
 *  where clear of them; else top centre under the bar where it keeps 8 px from every overlay (above a dialog, beside a
 *  menu); else null (the notice waits). With `as` null, the page's own place at the top (`top`) or the bottom. On a
 *  phone-shaped window (`phone`) every toast stands at the top centre while an overlay is open, where there is room
 *  there: one place for them all, whatever their height (a lane on the stage puts a taller one lower than a shorter
 *  one). */
export function clearOfOverlays(
  as: ToastBox | null,
  top: boolean,
  overlays: readonly ToastBox[],
  vw: number,
  vh: number,
  phone = false,
): "as" | "under-bar" | null {
  if (overlays.length === 0) return "as";
  const h = TOAST_LANE.height;
  const w = Math.min(TOAST_LANE.width, vw - 16);
  const under = tokenPx("--toast-under-bar");
  const above = tokenPx("--toast-above-bar");
  const at = (y: number): ToastBox => ({ left: (vw - w) / 2, top: y, width: w, height: h });
  const high = at(Number.isFinite(under) ? under : 56);
  const near = { left: high.left - 8, top: high.top - 8, width: high.width + 16, height: high.height + 16 };
  const room = overlays.every((m) => !overlaps(m, near));
  if (phone && room) return "under-bar";
  const own = as ?? (top ? high : at(vh - (Number.isFinite(above) ? above : 40) - h));
  if (!overlays.some((m) => overlaps(m, own))) return "as";
  return room ? "under-bar" : null;
}

/** The top's middle under the bar as a lane (window pixels, `vw` wide; `need`, the words' height at a width): where a
 *  toast beside the running phone steps when an overlay comes over its lane and leaves it no other. As a lane it stays
 *  where sonner placed it and moves there: a toast sonner places anew (another position) it makes anew, sliding in. */
function underBarLane(vw: number, need: (width: number) => number): ToastLane {
  const width = Math.min(TOAST_LANE.width, vw - 16);
  const under = tokenPx("--toast-under-bar");
  const height = Math.max(TOAST_LANE.height, need(width) + 32);
  return { left: (vw - width) / 2, top: Number.isFinite(under) ? under : 56, width, height, compact: false };
}

let room: ToastRoom | null = null;
const listeners = new Set<() => void>();
const subscribe = (f: () => void) => {
  listeners.add(f);
  return () => {
    listeners.delete(f);
  };
};

/** Sets what the page's toasts keep clear of while it is shown (null: nothing, the plain page's rule). */
export function setToastRoom(next: ToastRoom | null): void {
  room = next;
  if (next?.quiet === true) holdShown();
  for (const f of listeners) f();
}

/** A page's room for its toasts while it is shown: set as it changes, removed with the page. */
export function useToastRoom(next: ToastRoom | null): void {
  useEffect(() => {
    setToastRoom(next);
  }, [next]);
  useEffect(
    () => () => {
      setToastRoom(null);
    },
    [],
  );
}

/** A notice the page said: a toast's kind, its words, what it lets the person do. */
type NoticeKind = "success" | "info" | "warning" | "error";

/** A notice held on a quiet page (`ToastRoom.quiet`): its words, when, and its action where it has one. */
interface HeldNotice {
  id: string;
  kind: Exclude<NoticeKind, "error">;
  title: string;
  description: string | null;
  at: number;
  action: { label: string; onClick: () => void } | null;
}

/** How many notices are held at most (the oldest go first). */
const HELD_MAX = 20;

let held: { notices: HeldNotice[]; unseen: number } = { notices: [], unseen: 0 };
let heldCount = 0;
const heldListeners = new Set<() => void>();
const heldSubscribe = (f: () => void) => {
  heldListeners.add(f);
  return () => {
    heldListeners.delete(f);
  };
};
const setHeld = (next: typeof held) => {
  held = next;
  for (const f of heldListeners) f();
};

/** Where the front toast stands now (set as the toaster lays out), null while none is shown. */
let standing: Standing | null = null;

/** Whether the toaster has no place clear of the open overlays (set as it lays out), and the notices waiting. */
let blocked = false;
let waiting: { kind: Exclude<NoticeKind, "error">; title: string; opts: ExternalToast }[] = [];

function setBlocked(next: boolean): void {
  blocked = next;
  if (next || waiting.length === 0) return;
  const out = waiting;
  waiting = [];
  for (const { kind, title, opts } of out) drawn(kind, title, opts);
}

/** Holds a notice that is no error, counted until it is seen: under the page's id where it gives one (posted again, it
 *  replaces the earlier one). Returns the id it is held under. */
function hold(kind: HeldNotice["kind"], title: string, opts: ExternalToast): string {
  heldCount++;
  const id = opts.id !== undefined ? String(opts.id) : `held-${String(heldCount)}`;
  const a = opts.action;
  const action =
    a !== undefined && a !== null && typeof a === "object" && "label" in a && typeof a.label === "string"
      ? { label: a.label, onClick: () => a.onClick({} as never) }
      : null;
  const description = typeof opts.description === "string" ? opts.description : null;
  const notice: HeldNotice = { id, kind, title, description, at: Date.now(), action };
  const before = held.notices.filter((n) => n.id !== id);
  setHeld({ notices: [...before, notice].slice(-HELD_MAX), unseen: Math.min(held.unseen + 1, HELD_MAX) });
  return id;
}

/** The notices that are toasts now and no errors, by their toasts' ids, and whether the page's last ones were held as it
 *  became quiet: their toasts go at once then, never on their way out over a phone that lies another way. */
const toasted = new Map<string | number, { kind: HeldNotice["kind"]; title: string; opts: ExternalToast }>();
let hushed = false;

/** Holds the notices on a page that has become quiet, as those said from then on: a phone turned on its side just after
 *  one has its keys where it stood. */
function holdShown(): void {
  const on = new Set(toast.getToasts().map((t) => t.id));
  for (const [id, { kind, title, opts }] of toasted) {
    if (!on.has(id)) continue;
    hold(kind, title, opts);
    toast.dismiss(id);
    hushed = true;
  }
  toasted.clear();
}

/** Whether a toast stands in the bar's band now (the bar's own words make way for it). */
let overBar = false;
const overBarListeners = new Set<() => void>();
function setOverBar(next: boolean): void {
  if (overBar === next) return;
  overBar = next;
  for (const f of overBarListeners) f();
}

/** Whether a toast stands in a bar's band now; the bar fades its own words meanwhile. */
export function useToastOverBar(): boolean {
  return useSyncExternalStore(
    (f) => {
      overBarListeners.add(f);
      return () => {
        overBarListeners.delete(f);
      };
    },
    () => overBar,
    () => false,
  );
}

/** A notice said lately (`useRecentNotices`): its kind, its words and when. */
export interface RecentNotice {
  id: string;
  kind: NoticeKind;
  title: string;
  description: string | null;
  at: number;
}

/** How many notices are kept to show again (the oldest go first). */
export const RECENT_MAX = 20;

const NO_RECENT: readonly RecentNotice[] = [];
let recent: readonly RecentNotice[] = NO_RECENT;
let recentCount = 0;
const recentListeners = new Set<() => void>();
const setRecent = (next: readonly RecentNotice[]) => {
  recent = next;
  for (const f of recentListeners) f();
};

/** The page's id each kept notice was posted under, where it gave one (by the notice's own id). */
const recentPageIds = new Map<string, string>();

/** Keeps a notice said: one posted again under its page's id with the same words replaces the earlier one; other
 *  words under that id (a warning, then its recovery in its place) are kept beside it. */
function keepRecent(kind: NoticeKind, title: string, opts: ExternalToast | undefined): void {
  const pageId = opts?.id !== undefined ? String(opts.id) : null;
  const description = typeof opts?.description === "string" ? opts.description : null;
  const same = (n: RecentNotice) =>
    pageId !== null && recentPageIds.get(n.id) === pageId && n.title === title && n.description === description;
  const notice: RecentNotice = { id: `n-${String(++recentCount)}`, kind, title, description, at: Date.now() };
  if (pageId !== null) recentPageIds.set(notice.id, pageId);
  const kept = [...recent.filter((n) => !same(n)), notice].slice(-RECENT_MAX);
  for (const id of recentPageIds.keys()) if (!kept.some((n) => n.id === id)) recentPageIds.delete(id);
  setRecent(kept);
}

/** The notices said lately, oldest first, whatever became of their toasts. */
export function useRecentNotices(): readonly RecentNotice[] {
  return useSyncExternalStore(
    (f) => {
      recentListeners.add(f);
      return () => {
        recentListeners.delete(f);
      };
    },
    () => recent,
    () => NO_RECENT,
  );
}

/** The notices said lately let go. */
export function clearRecentNotices(): void {
  setRecent(NO_RECENT);
}

/** A toast's least time on screen, ms (sonner's own default). */
export const NOTICE_LEAST_MS = 4000;

/** A toast's time for each character of its words, ms: about a slow reader's pace. */
export const NOTICE_CHAR_MS = 60;

/** How long a notice stands, ms: as long as its words take to read, at least `NOTICE_LEAST_MS`. */
export function noticeMs(title: string, description: string | null = null): number {
  return Math.max(NOTICE_LEAST_MS, NOTICE_CHAR_MS * (title.length + (description?.length ?? 0)));
}

/** Whether a notice stays until it is dismissed: a warning, an error, or one with an action. */
export function noticeStays(kind: NoticeKind, opts: ExternalToast | undefined): boolean {
  return kind === "warning" || kind === "error" || (opts?.action !== undefined && opts.action !== null);
}

/** A notice's options with its time: the page's own where it gives one; else until dismissed where it stays, else as
 *  long as its words take to read. */
function withTime(kind: NoticeKind, title: string, opts: ExternalToast | undefined): ExternalToast {
  if (opts?.duration !== undefined) return opts;
  const read = noticeMs(title, typeof opts?.description === "string" ? opts.description : null);
  return { ...opts, duration: noticeStays(kind, opts) ? Infinity : read };
}

/** The notice `id` that waits or is held let go. */
function letGo(id: string | number): void {
  waiting = waiting.filter((w) => w.opts.id !== id);
  const notices = held.notices.filter((n) => n.id !== String(id));
  if (notices.length !== held.notices.length) setHeld({ notices, unseen: Math.min(held.unseen, notices.length) });
}

function say(kind: NoticeKind, title: string, given?: ExternalToast): string | number {
  keepRecent(kind, title, given);
  const opts = withTime(kind, title, given);
  if (blocked && kind !== "error" && room?.quiet !== true) {
    // nowhere clear of the open overlay: shown once it is gone (its id the toast's then)
    const id = opts.id ?? `waiting-${String(++heldCount)}`;
    waiting = [...waiting.filter((w) => w.opts.id !== id), { kind, title, opts: { ...opts, id } }];
    return id;
  }
  if (room?.quiet === true && kind !== "error") return hold(kind, title, opts);
  // in the place of one under its id that waits or is held: never both
  if (opts.id !== undefined) letGo(opts.id);
  return drawn(kind, title, opts);
}

/** Shows a notice as a toast: its words as written, a model's designator never broken at its hyphen. */
function drawn(kind: NoticeKind, title: string, opts: ExternalToast): string | number {
  const id = toast[kind](keepDesignators(title), opts);
  hushed = false;
  if (kind === "error") toasted.delete(id);
  else {
    const on = new Set(toast.getToasts().map((t) => t.id));
    for (const was of toasted.keys()) if (!on.has(was)) toasted.delete(was);
    toasted.set(id, { kind, title, opts });
  }
  return id;
}

/** Posts a notice: a toast where the page allows one, else held (a quiet page's non-error notice). Returns the toast's
 *  or the held notice's id. */
export const notify = {
  success: (title: string, opts?: ExternalToast) => say("success", title, opts),
  info: (title: string, opts?: ExternalToast) => say("info", title, opts),
  warning: (title: string, opts?: ExternalToast) => say("warning", title, opts),
  error: (title: string, opts?: ExternalToast) => say("error", title, opts),
  /** A notice taken back: a toast dismissed, a held one let go, a waiting one dropped. */
  dismiss: (id: string | number) => {
    letGo(id);
    toast.dismiss(id);
  },
};

/** The notices held on a quiet page, oldest first, and how many are unseen. */
export function useHeldNotices(): { notices: HeldNotice[]; unseen: number } {
  return useSyncExternalStore(
    heldSubscribe,
    () => held,
    () => held,
  );
}

/** The held notices seen (the badge's count to none), or let go (`clear`). */
export function seeHeldNotices(clear = false): void {
  if (clear) setHeld({ notices: [], unseen: 0 });
  else if (held.unseen > 0) setHeld({ notices: held.notices, unseen: 0 });
}

/** The boxes the page marks for toasts to keep clear of (`data-toast-clear`), as they stand now. */
function marked(): ToastBox[] {
  if (typeof document === "undefined") return [];
  return [...document.querySelectorAll("[data-toast-clear]")].map((e) => {
    const { left, top, width, height } = boxOf(e);
    return { left, top, width, height };
  });
}

/** The share of the page's height a toast's words fill at most before they scroll. */
const WORDS_MOST = 0.6;

/** How a measuring copy of a toast is laid: hidden, far above the page, at its words' own height. Its list anchors
 *  its toasts at its top or its bottom (sonner's `[data-y-position]`): both ends are let go, or a copy in a list at the
 *  bottom would stretch from far above to the bottom, its words measured as that whole height (and the lane found
 *  from them flip between the bottom's and the top's, the page held in that loop). */
export const MEASURING: Readonly<Partial<CSSStyleDeclaration>> = {
  position: "absolute",
  top: "-10000px",
  bottom: "auto",
  left: "0",
  right: "auto",
  visibility: "hidden",
  transform: "none",
  transition: "none",
  animation: "none",
  height: "auto",
  minHeight: "0",
  maxHeight: "none",
  paddingTop: "0",
  paddingBottom: "0",
};

/** The front toast's words' height at a width (its padding apart), CSS pixels: a hidden copy of it laid at that width
 *  in its own list (`MEASURING`), up to `WORDS_MOST` of the page's height; 0 while no toast is shown. */
function frontWords(host: HTMLElement | null): (width: number) => number {
  const front = host?.querySelector<HTMLElement>('[data-sonner-toast][data-front="true"]:not([data-toast-measure])');
  const list = front?.parentElement;
  if (!front || !list) return () => 0;
  const most = WORDS_MOST * frameNow().height - 32;
  const seen = new Map<number, number>();
  return (width) => {
    const w = Math.round(width);
    const had = seen.get(w);
    if (had !== undefined) return had;
    const copy = front.cloneNode(true) as HTMLElement;
    copy.setAttribute("data-toast-measure", "");
    copy.setAttribute("aria-hidden", "true");
    Object.assign(copy.style, MEASURING, { width: `${String(w)}px` });
    const words = copy.querySelector<HTMLElement>("[data-content]");
    if (words) words.style.maxHeight = "none";
    list.appendChild(copy);
    const h = Math.min(most, Math.ceil(boxOf(copy).height));
    copy.remove();
    seen.set(w, h);
    return h;
  };
}

/** Whether the front toast stays until it is dismissed: an error, a warning, or one with an action (`toastLane`'s
 *  `stays`). */
function frontStays(host: HTMLElement | null): boolean {
  const front = host?.querySelector<HTMLElement>('[data-sonner-toast][data-front="true"]:not([data-toast-measure])');
  if (!front) return false;
  const type = front.getAttribute("data-type");
  return type === "error" || type === "warning" || front.querySelector("[data-action]") !== null;
}

function Toaster({
  theme,
  ...props
}: Omit<ToasterProps, "theme" | "position" | "offset" | "mobileOffset"> & { theme: "light" | "dark" | "system" }) {
  const l = useLayout();
  const phone = l.viewport === "phone";
  const shown = useSyncExternalStore(
    subscribe,
    () => room,
    () => null,
  );
  // the lane found again as each toast comes and goes and as an overlay opens over it, keeping clear of what floats on
  // the stage then and of the overlays
  const { toasts } = useSonner();
  const front = toasts[0]?.id;
  useSyncExternalStore(onToastClear, toastClearVersion, () => 0);
  const overlays = toastClearBoxes();
  // the toasts' own words measured as they are drawn (the lane found again for them): each change in the list but the
  // measuring copies' own
  const [host, setHost] = useState<HTMLDivElement | null>(null);
  const [, measured] = useReducer((n: number) => n + 1, 0);
  useEffect(() => {
    const at = host;
    if (!at) return;
    const copy = (n: Node) => n instanceof Element && n.hasAttribute("data-toast-measure");
    const seen = new MutationObserver((changes) => {
      if (changes.some((c) => ![...c.addedNodes, ...c.removedNodes].every(copy))) measured();
    });
    seen.observe(at, { childList: true, subtree: true, characterData: true });
    return () => {
      seen.disconnect();
    };
  }, [host]);
  // a lane by the kind of window: a phone-shaped one's, else a larger one's, whatever the pointer; the one it stands in
  // while that is clear
  const avoid = toasts.length > 0 || overlays.length > 0 ? [...marked(), ...overlays] : [];
  const words = toasts.length > 0 ? frontWords(host) : () => 0;
  const placed = shown
    ? (laneKept(standing, { toast: front, room: shown, phone }, avoid, words) ??
      toastLane(shown, phone, avoid, words, toasts.length > 0 && frontStays(host)))
    : null;
  // on a plain page, at the top under a finger; under a pointer too once it stepped up there
  const top =
    phone || !l.pointer.hover || (!shown && standing?.lane === null && front !== undefined && standing.toast === front);
  const { width: vw, height: vh } = typeof window === "undefined" ? { width: 0, height: 0 } : frameNow();
  const clear = clearOfOverlays(
    placed ? { left: placed.left, top: placed.top, width: placed.width, height: placed.height } : null,
    top,
    overlays,
    vw,
    vh,
    phone,
  );
  // over an overlay: the top's middle under the bar (beside the running phone, as a lane: the toast moves there and
  // stays), else nowhere (a notice waits; a toast shown steps out of sight where it stood, so it comes back unmoved)
  const stepped = clear === "under-bar" && shown !== null && !phone ? underBarLane(vw, words) : null;
  const lane = clear === "as" ? placed : stepped;
  const high = clear !== "as" && stepped === null;
  const nowhere = clear === null;
  const stood = nowhere && shown !== null && !phone && standing?.toast === front ? (standing?.lane ?? null) : null;
  const laneWords = lane === null ? 0 : words(lane.width);
  useEffect(() => {
    if (front === undefined) standing = null;
    else if (lane !== null) standing = { toast: front, lane, room: shown, phone, words: laneWords };
    else if (clear === "under-bar" && !shown) standing = { toast: front, lane: null, room: null, phone, words: 0 };
  });
  useEffect(() => {
    setBlocked(nowhere);
  }, [nowhere]);
  // a toast keeps still while the keyboard is in it, as under the pointer: sonner's own pause, its list told the
  // pointer came in as the focus does, and left as the focus leaves it
  useEffect(() => {
    const listOf = (t: EventTarget | null) => (t instanceof Element ? t.closest("[data-sonner-toaster]") : null);
    const into = (e: FocusEvent) => {
      const list = listOf(e.target);
      if (list !== null && listOf(e.relatedTarget) !== list) {
        list.dispatchEvent(new MouseEvent("mousemove", { bubbles: true }));
      }
    };
    const out = (e: FocusEvent) => {
      const list = listOf(e.target);
      if (list !== null && listOf(e.relatedTarget) !== list) {
        list.dispatchEvent(new MouseEvent("mouseout", { bubbles: true, relatedTarget: document.body }));
      }
    };
    document.addEventListener("focusin", into);
    document.addEventListener("focusout", out);
    return () => {
      document.removeEventListener("focusin", into);
      document.removeEventListener("focusout", out);
    };
  }, []);
  const inBand = lane?.band === true && toasts.length > 0;
  useEffect(() => {
    setOverBar(inBand);
  }, [inBand]);
  // the place: a lane's (or, out of sight, the one it stood in, so it comes back unmoved), else the page's own
  const where = lane ?? stood;
  // standing over the bar's row (in its band, or across the bar where no lane on the stage is clear): a press there
  // outside the toast's own buttons is the bar's, so View and Menu answer while it shows (`../styles.css`)
  const shownBar = shown?.bar ?? null;
  const overBarRow = where !== null && shownBar !== null && overlaps(where, shownBar);
  const at =
    where?.foot !== undefined
      ? ({
          position: "bottom-left",
          offset: { bottom: `${vh - where.foot}px`, left: `${where.left}px` },
          mobileOffset: {
            bottom: `${vh - where.foot}px`,
            left: `${where.left}px`,
            right: `${Math.max(0, vw - where.left - where.width)}px`,
          },
        } as const)
      : where
        ? ({
            position: "top-left",
            offset: { top: `${where.top}px`, left: `${where.left}px` },
            mobileOffset: {
              top: `${where.top}px`,
              left: `${where.left}px`,
              right: `${Math.max(0, vw - where.left - where.width)}px`,
            },
          } as const)
        : top || high
          ? ({
              position: "top-center",
              offset: { top: UNDER_BAR },
              mobileOffset: { top: UNDER_BAR, left: "8px", right: "8px" },
            } as const)
          : ({
              position: "bottom-center",
              offset: { bottom: ABOVE_BAR },
              mobileOffset: { bottom: ABOVE_BAR },
            } as const);
  return (
    // its own box for the measures (none drawn)
    <div ref={setHost} className="contents">
      <Sonner
        theme={theme}
        {...at}
        hotkey={[]}
        // one toast at a time on a page that keeps toasts clear of its stage (in its lane or over a modal) and on a
        // phone-shaped window: no empty back card peeking under it
        visibleToasts={shown || phone ? 1 : 3}
        className={cn(
          where
            ? where.compact
              ? "toaster group toast-lane toast-lane-compact"
              : where.two === true
                ? "toaster group toast-lane toast-lane-two"
                : "toaster group toast-lane"
            : "toaster group",
          (nowhere || (hushed && toasts.length === 0)) && "toaster-held",
          overBarRow && "toast-over-bar",
          where && shown?.slim === true && "toast-slim",
        )}
        icons={{
          success: <CircleCheckIcon className="size-icon text-success" />,
          info: <InfoIcon className="size-icon" />,
          warning: <TriangleAlertIcon className="size-icon text-warning" />,
          error: <OctagonXIcon className="size-icon text-destructive" />,
          loading: <Loader2Icon className="size-icon animate-spin" />,
          close: <XIcon aria-hidden="true" />,
        }}
        // every toast's close, at its top end in a room kept for it (`../styles.css`): a swipe closes it too, which a
        // pointer cannot tell
        closeButton
        style={
          {
            "--normal-bg": "var(--popover)",
            "--normal-text": "var(--popover-foreground)",
            "--normal-border": "var(--edge)",
            "--border-radius": "var(--radius)",
            ...(where ? { "--width": `${where.width}px`, "--toast-room": `${where.height}px` } : {}),
            fontFamily: "var(--font-sans)",
          } as CSSProperties
        }
        toastOptions={{
          style: { boxShadow: "var(--shadow-menu)", fontFamily: "var(--font-sans)" },
          closeButtonAriaLabel: "Close",
          classNames: {
            // the kit's ghost icon button: the hover band, the ring on its edge, a finger's hit area round it
            closeButton: cn(buttonVariants({ variant: "ghost", size: "icon-xs" }), "text-muted-foreground"),
            title: "!text-body !font-medium",
            description: "!text-note !text-muted-foreground",
            // the kit's outline button (`../styles.css` rolls sonner's own look of it back)
            actionButton: cn(buttonVariants({ variant: "outline", size: "xs" })),
          },
        }}
        {...props}
      />
    </div>
  );
}

export { Toaster };
