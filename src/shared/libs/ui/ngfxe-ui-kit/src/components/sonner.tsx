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
//   bar, so they rise the least and never up a narrow band over the keys). A lane also avoids what the page marks
//   `data-toast-clear`.
// - Never over an open dialog or sheet (`../toast-clear.ts`): at the top centre where there is room above it, else a
//   non-error notice waits until the modal closes and a toast already shown steps out of sight meanwhile, never over
//   its head or its close. A phone turned on its side keeps a larger window's toast, never one across its whole width.
// - On a quiet page (`ToastRoom.quiet`: the immersive view), a non-error notice is held (`useHeldNotices`), the page
//   showing a count badge and the notices on request; an error is a toast in the bar's band, the page bringing its bars
//   back for it (`useToastsShown`).
//
// Pages post notices through `notify` (beside sonner's `toast`), which makes that choice. A toast's action is the kit's
// outline button; every toast has its close, the kit's ghost × at its top end (*Close*), in a room kept for it beside
// the words, which a swipe matches. A notice is never cut: its words wrap, the toast as tall as they are, and only past most of the
// window's height (`WORDS_MOST`) they scroll, under a wheel, a finger or the keyboard (`../styles.css`). It stays as long as its words take to read
// (`noticeMs`), longer while the pointer is over it or the keyboard is in it; a warning, an error or one with an action
// stays until it is dismissed (*Dismiss*, sonner's own cancel). Every notice is also kept, the last `RECENT_MAX`, for
// a page to show again (`useRecentNotices`).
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

import { useLayout } from "../layout";
import { onToastClear, toastClearBoxes, toastClearVersion } from "../toast-clear";
import { tokenPx } from "../tokens";
import { cn } from "../utils";
import { buttonVariants } from "./button";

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
  /** A notice that is no error held, not drawn (the immersive view). */
  quiet?: boolean;
}

/** Where the toasts stand (window pixels): the stack's top left corner, its width and its height (the room the toast
 *  has: its words whole where they need more than the lane's own); `compact`, one line each, a bar's band. */
interface ToastLane {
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
 *  no such lane is clear, the toast grows out of the bar's band rather than cut its words. */
export function toastLane(
  room: ToastRoom,
  phone: boolean,
  avoid: readonly ToastBox[] = [],
  need: (width: number) => number = () => 0,
): ToastLane {
  const { stage, bar } = room;
  // the sizes read once for the whole search
  const L = { ...TOAST_LANE };
  const ok = (b: ToastBox) => room.clear(b) && !avoid.some((a) => overlaps(a, b));
  // the bar at the stage's foot: under it, or over its foot where the immersive view's bars come back
  const under = bar !== null && bar.top + bar.height / 2 > stage.top + stage.height / 2;
  // a toast's height at a width with the padding it has there (16 px a side; 6 in a narrow band's lane)
  const tall = (w: number, least: number, pad = 32) => Math.max(least, need(w) + pad);
  // along the stage's top (or its foot), from its right: a toast's width, then narrower (to `least`), each at its
  // height there (`height`)
  const along = (height: (w: number) => number, foot = false, least = L.narrow): ToastBox | null => {
    const widths = [Math.min(L.width, stage.width - 2 * L.inset), 300, L.narrow, least].filter(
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
    if (bar) {
      const b = band(bar);
      const foot = bar.top + bar.height - 4;
      const h = tall(b.width, L.two, 12);
      const rising = { left: b.left, top: foot - h, width: b.width, height: h };
      if (under && rising.top >= stage.top && ok(rising)) return { ...rising, compact: false, two: true, foot };
      // words the band's line cannot hold: not up the band's narrow width over the phone's keys, but across the whole
      // bar (over its own controls while it shows), where they take the fewest lines
      if (under && !b.compact) {
        const h = tall(w, L.two, 12);
        return { left: stage.left + 8, top: foot - h, width: w, height: h, compact: false, two: true, foot };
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
  // nowhere clear (no stage measured has come to it): the stage's top right corner
  const w = Math.min(L.width, stage.width - 2 * L.inset);
  const compact = phone && need(w) <= L.band;
  const height = compact ? L.band : tall(w, L.height);
  return { left: stage.left + stage.width - L.inset - w, top: stage.top + L.inset, width: w, height, compact };
}

/** A plain page's toasts: under a finger, below the top bar and the safe area; under a pointer, above the status bar
 *  (`--toast-under-bar`, `--toast-above-bar`). */
const UNDER_BAR = "calc(env(safe-area-inset-top, 0px) + var(--toast-under-bar))";
const ABOVE_BAR = "var(--toast-above-bar)";

/** Where a toast stands while modals are open (window pixels, `vw` × `vh`): `as` where clear of them; else top centre
 *  under the bar where there is room above every modal it would cross; else null (the notice waits). With `as` null,
 *  the page's own place at the top (`top`) or the bottom. */
export function clearOfModals(
  as: ToastBox | null,
  top: boolean,
  modals: readonly ToastBox[],
  vw: number,
  vh: number,
): "as" | "under-bar" | null {
  if (modals.length === 0) return "as";
  const h = TOAST_LANE.height;
  const w = Math.min(TOAST_LANE.width, vw - 16);
  const under = tokenPx("--toast-under-bar");
  const above = tokenPx("--toast-above-bar");
  const at = (y: number): ToastBox => ({ left: (vw - w) / 2, top: y, width: w, height: h });
  const own =
    as ?? (top ? at(Number.isFinite(under) ? under : 56) : at(vh - (Number.isFinite(above) ? above : 40) - h));
  if (!modals.some((m) => overlaps(m, own))) return "as";
  const high = at(Number.isFinite(under) ? under : 56);
  return modals.every((m) => !overlaps(m, high) && m.top >= high.top + h + 8) ? "under-bar" : null;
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

/** Whether the toaster has no place clear of the open modals (set as it lays out), and the notices waiting. */
let blocked = false;
let waiting: { kind: Exclude<NoticeKind, "error">; title: string; opts: ExternalToast | undefined }[] = [];

function setBlocked(next: boolean): void {
  blocked = next;
  if (next || waiting.length === 0) return;
  const out = waiting;
  waiting = [];
  for (const w of out) toast[w.kind](w.title, w.opts);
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

/** A notice's options with its time: the page's own where it gives one; else until dismissed (with *Dismiss*) where it
 *  stays, else as long as its words take to read. */
function withTime(kind: NoticeKind, title: string, opts: ExternalToast | undefined): ExternalToast {
  if (opts?.duration !== undefined) return opts;
  if (noticeStays(kind, opts)) {
    return { ...opts, duration: Infinity, cancel: opts?.cancel ?? { label: "Dismiss", onClick: () => undefined } };
  }
  // no Dismiss of its own (posted in a warning's place under its id, it drops the warning's)
  return {
    ...opts,
    cancel: opts?.cancel ?? null,
    duration: noticeMs(title, typeof opts?.description === "string" ? opts.description : null),
  };
}

function say(kind: NoticeKind, title: string, given?: ExternalToast): string | number {
  keepRecent(kind, title, given);
  const opts = withTime(kind, title, given);
  if (blocked && kind !== "error" && room?.quiet !== true) {
    // nowhere clear of the open modal: shown once it is gone (its id the toast's then)
    const id = opts.id ?? `waiting-${String(++heldCount)}`;
    waiting = [...waiting.filter((w) => w.opts?.id !== id), { kind, title, opts: { ...opts, id } }];
    return id;
  }
  if (room?.quiet === true && kind !== "error") {
    heldCount++;
    // the page's id where it gives one (posted again, it replaces the earlier toast)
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
  return toast[kind](title, opts);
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
    waiting = waiting.filter((w) => w.opts?.id !== id);
    const notices = held.notices.filter((n) => n.id !== String(id));
    if (notices.length !== held.notices.length) setHeld({ notices, unseen: Math.min(held.unseen, notices.length) });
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

/** Whether a toast is shown now (a page with its bars away brings them back for it). */
export function useToastsShown(): boolean {
  return useSonner().toasts.length > 0;
}

/** The boxes the page marks for toasts to keep clear of (`data-toast-clear`), as they stand now. */
function marked(): ToastBox[] {
  if (typeof document === "undefined") return [];
  return [...document.querySelectorAll("[data-toast-clear]")].map((e) => {
    const r = e.getBoundingClientRect();
    return { left: r.left, top: r.top, width: r.width, height: r.height };
  });
}

/** The share of the window's height a toast's words fill at most before they scroll. */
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
 *  in its own list (`MEASURING`), up to `WORDS_MOST` of the window's height; 0 while no toast is shown. */
function frontWords(host: HTMLElement | null): (width: number) => number {
  const front = host?.querySelector<HTMLElement>('[data-sonner-toast][data-front="true"]:not([data-toast-measure])');
  const list = front?.parentElement;
  if (!front || !list) return () => 0;
  const most = WORDS_MOST * window.innerHeight - 32;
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
    const h = Math.min(most, Math.ceil(copy.getBoundingClientRect().height));
    copy.remove();
    seen.set(w, h);
    return h;
  };
}

function Toaster({
  theme,
  ...props
}: Omit<ToasterProps, "theme" | "position" | "offset" | "mobileOffset"> & { theme: "light" | "dark" | "system" }) {
  const l = useLayout();
  const top = l.viewport === "phone" || !l.pointer.hover;
  const shown = useSyncExternalStore(
    subscribe,
    () => room,
    () => null,
  );
  // the lane found again as each toast comes and goes and as a modal opens or closes, keeping clear of what floats on
  // the stage then and of the modals
  const { toasts } = useSonner();
  useSyncExternalStore(onToastClear, toastClearVersion, () => 0);
  const modals = toastClearBoxes();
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
  // a lane by the kind of window: a phone-shaped one's, else a larger one's, whatever the pointer
  const placed = shown
    ? toastLane(
        shown,
        l.viewport === "phone",
        toasts.length > 0 || modals.length > 0 ? marked() : [],
        toasts.length > 0 ? frontWords(host) : undefined,
      )
    : null;
  const vw = typeof window === "undefined" ? 0 : window.innerWidth;
  const vh = typeof window === "undefined" ? 0 : window.innerHeight;
  const clear = clearOfModals(
    placed ? { left: placed.left, top: placed.top, width: placed.width, height: placed.height } : null,
    top,
    modals,
    vw,
    vh,
  );
  // over a modal: the top's middle under the bar, else nowhere (a notice waits)
  const lane = clear === "as" ? placed : null;
  const high = clear !== "as";
  const nowhere = clear === null;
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
  const at =
    lane?.foot !== undefined
      ? ({
          position: "bottom-left",
          offset: { bottom: `${vh - lane.foot}px`, left: `${lane.left}px` },
          mobileOffset: {
            bottom: `${vh - lane.foot}px`,
            left: `${lane.left}px`,
            right: `${Math.max(0, vw - lane.left - lane.width)}px`,
          },
        } as const)
      : lane
        ? ({
            position: "top-left",
            offset: { top: `${lane.top}px`, left: `${lane.left}px` },
            mobileOffset: {
              top: `${lane.top}px`,
              left: `${lane.left}px`,
              right: `${Math.max(0, vw - lane.left - lane.width)}px`,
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
        visibleToasts={shown || l.viewport === "phone" ? 1 : 3}
        className={cn(
          lane
            ? lane.compact
              ? "toaster group toast-lane toast-lane-compact"
              : lane.two === true
                ? "toaster group toast-lane toast-lane-two"
                : "toaster group toast-lane"
            : "toaster group",
          nowhere && "toaster-held",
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
            ...(lane ? { "--width": `${lane.width}px`, "--toast-room": `${lane.height}px` } : {}),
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
            // *Dismiss*, on a toast that stays: the kit's ghost button, beside the action
            cancelButton: cn(buttonVariants({ variant: "ghost", size: "xs" })),
          },
        }}
        {...props}
      />
    </div>
  );
}

export { Toaster };
