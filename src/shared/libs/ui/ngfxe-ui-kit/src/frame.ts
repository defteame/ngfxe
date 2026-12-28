// SPDX-License-Identifier: MPL-2.0
// The page's frame: the box the page lays itself out in, and the one place that knows how that box lies in the window.
//
// It is the window itself, except for a phone held turned to the right (a communicator open, a phone with a wide
// display) on a phone's screen that stands upright: there it is the window with its sides swapped, lying a quarter turn
// to the left in it, so that the page is upright for a person who turns the screen as they would turn the phone. Once
// the system has turned the page itself the window is wider than tall and the frame is the window again: never twice.
//
// The turn is on `body`, so every overlay put into it (a dialog, a menu, a toast) comes along; `html` stays the window.
// Nothing else knows of it. A component asks here instead of the browser:
//
// - how large: `--app-w`, `--app-h` (the page), `--view-w`, `--view-h` (what an overlay may fill) and `--safe-top`,
//   `--safe-right`, `--safe-bottom`, `--safe-left` in CSS (`./styles.css`), `frameNow` or `useFrame` in code;
// - where: `boxOf` for an element, `pointOf` for a pointer, `elementAt` for what lies at a point, all in the page's own
//   directions. Unturned they are the browser's own numbers, untouched.
//
// The lint rule `ngfxe/frame-home` (`../lint/homes.mjs`) keeps the browser's own questions in this file.

import { useSyncExternalStore } from "react";

/** How the page lies in the window, degrees: as the window does, or a quarter turn to the left. */
export type Turn = 0 | -90;

/** The page's size in its own directions, CSS pixels, and how it lies in the window. */
export interface Frame {
  turn: Turn;
  width: number;
  height: number;
}

/** What decides the turn, beside the window. */
export interface FrameAsk {
  /** How the phone on the page is held in the position it is in (`Face.poses`' `hold`): `right`, turned a quarter to
   *  the right. */
  hold: "upright" | "right";
  /** The person wants the page upright all the same. */
  upright: boolean;
  /** A text field has the system's on-screen keyboard, which no page can turn. */
  typing: boolean;
}

/** A page with no phone on it, or one that is held upright. */
export const UPRIGHT: FrameAsk = { hold: "upright", upright: false, typing: false };

/** The page is turned only in a window narrower than this, CSS pixels: turned, that width is the page's height, and
 *  below this height a window under a finger is phone-shaped (`./layout.ts`'s `QUERIES.phone`), so the page keeps the
 *  class of window its style sheets read. */
export const TURN_BELOW = 500;

/** How the page lies in a window of this size, CSS pixels, whose primary pointer is a finger's or not. */
export function pageTurn(win: { width: number; height: number; finger: boolean }, ask: FrameAsk): Turn {
  const turned =
    ask.hold === "right" &&
    !ask.upright &&
    !ask.typing &&
    win.finger &&
    win.width < TURN_BELOW &&
    win.height > win.width;
  return turned ? -90 : 0;
}

/** A length as whole device pixels, CSS pixels: a page moved by a part of one is drawn blurred. */
export function wholePixels(length: number, ratio: number): number {
  const r = ratio > 0 ? ratio : 1;
  return Math.round(length * r) / r;
}

/** A box or a point in the window's directions, in those of a page turned a quarter to the left in a window `tall`
 *  pixels high: the page's head is the window's left edge, its left end the window's foot. */
export const turnedBox = (
  r: { left: number; right: number; top: number; bottom: number },
  tall: number,
): { x: number; y: number; width: number; height: number } => ({
  x: tall - r.bottom,
  y: r.left,
  width: r.bottom - r.top,
  height: r.right - r.left,
});
export const turnedPoint = (x: number, y: number, tall: number): { x: number; y: number } => ({ x: tall - y, y: x });

// ---- the height of the window ----

/** Whether the page runs as iOS's home-screen app (`navigator.standalone`: iOS's own, true there alone). */
export function iosHomeScreenApp(nav: Navigator): boolean {
  return (nav as Navigator & { standalone?: boolean }).standalone === true;
}

/** The window's height as a CSS length (`--window-h`), what `html` stands in: everywhere the dynamic viewport's
 *  (`100dvh`), except in iOS's home-screen app, which uses the screen's own height, CSS pixels (its long side upright,
 *  its short side turned). There a page laid out under the system's bars (`viewport-fit=cover`) whose height is a
 *  viewport-sized fixed container's, or `100%`, `100vh`, `-webkit-fill-available`, is left with a band at its foot as
 *  tall as the room `cover` adds: WebKit bug 237961 (https://bugs.webkit.org/show_bug.cgi?id=237961, "Standalone with
 *  viewport-fit cover … breaks position fixed and -webkit-fill-available"), and Safari 26.1's release notes: "Fixed a
 *  bottom gap appearing on layouts with viewport-sized fixed containers on iOS (158055568)". The screen's size is the
 *  one number iOS has right there: `screen.height` is its portrait height whatever the turn, so the shorter side is the
 *  height in landscape. */
export function windowHeight(at: {
  iosApp: boolean;
  screen: Pick<Screen, "width" | "height">;
  landscape: boolean;
}): string {
  if (!at.iosApp || at.screen.width <= 0 || at.screen.height <= 0) return "100dvh";
  const long = Math.max(at.screen.width, at.screen.height);
  const short = Math.min(at.screen.width, at.screen.height);
  return `${at.landscape ? short : long}px`;
}

// ---- the page's frame, kept ----

/** What the frame is asked for now. */
let asked: FrameAsk = UPRIGHT;
/** The frame as last told, and the height of the window the page is turned in (whole device pixels, as in the page's
 *  transform). */
let told: Frame = { turn: 0, width: 0, height: 0 };
let tall = 0;
/** Reads the window and lays the page out again; null while no page is kept (`keepFrame`). */
let lay: (() => void) | null = null;
const listeners = new Set<() => void>();

/** The window's size as the page is laid out in it: the root's client box (never the visual viewport's: a pinch-zoom,
 *  the on-screen keyboard and the browser's own bars leave it as it is), the window's own only where the page has no
 *  layout, as in a test's document. */
function windowSize(win: Window): { width: number; height: number } {
  const root = win.document.documentElement;
  return {
    width: root.clientWidth > 0 ? root.clientWidth : win.innerWidth,
    height: root.clientHeight > 0 ? root.clientHeight : win.innerHeight,
  };
}

const matches = (win: Window, query: string): boolean | null =>
  typeof win.matchMedia === "function" ? win.matchMedia(query).matches : null;

/** The primary pointer is a finger's. */
const FINGER = "(pointer: coarse)";

/** `now`, as the frame `old` where the two say the same (a follower compares frames by identity). */
const same = (old: Frame, now: Frame): Frame =>
  old.turn === now.turn && old.width === now.width && old.height === now.height ? old : now;

/** The page's frame now. */
export function frameNow(): Frame {
  if (told.turn === 0) told = same(told, { turn: 0, ...windowSize(window) });
  return told;
}

/** Whether the page lies turned in the window now: then it is wider than tall. */
export const pageTurned = (): boolean => told.turn !== 0;

/** Tells the frame what is on the page: the parts named, the others as they were. The page is laid out by it at once. */
export function askFrame(part: Partial<FrameAsk>): void {
  const next = { ...asked, ...part };
  if (next.hold === asked.hold && next.upright === asked.upright && next.typing === asked.typing) return;
  asked = next;
  lay?.();
}

/** Calls `f` at each change of the frame; returns its removal. */
export function onFrame(f: () => void): () => void {
  listeners.add(f);
  return () => {
    listeners.delete(f);
  };
}

/** The page's frame, followed. */
export function useFrame(): Frame {
  return useSyncExternalStore(onFrame, frameNow, () => told);
}

/** Keeps the page in its frame, from before its first picture on: the window's height on the root (`--window-h`), and
 *  while the page is turned `data-turned` with the page's size and its transform (`./styles.css` lays `body` out by
 *  them). It follows the window by the root's own box, which says every change of it: at a page's start a browser can
 *  give another `innerHeight` first and send no resize. Returns its removal. */
export function keepFrame(win: Window = window): () => void {
  const root = win.document.documentElement;
  const set = (name: string, value: string | null) => {
    if (value === null) root.style.removeProperty(name);
    else if (root.style.getPropertyValue(name) !== value) root.style.setProperty(name, value);
  };
  /** The frame its followers were last told (`frameNow` may have read a newer one since). */
  let said: Frame | null = null;
  const place = () => {
    set(
      "--window-h",
      windowHeight({
        iosApp: iosHomeScreenApp(win.navigator),
        screen: win.screen,
        landscape: matches(win, "(orientation: landscape)") ?? win.innerWidth > win.innerHeight,
      }),
    );
    const size = windowSize(win);
    const turn = pageTurn({ ...size, finger: matches(win, FINGER) ?? false }, asked);
    if (turn === 0) {
      delete root.dataset.turned;
      for (const name of ["--turned-w", "--turned-h", "--turned"]) set(name, null);
      tall = 0;
      told = same(told, { turn, ...size });
    } else {
      // the root's box to the part of a pixel, which its client size rounds off
      const box = root.getBoundingClientRect();
      tall = wholePixels(box.height > 0 ? box.height : size.height, win.devicePixelRatio);
      const wide = box.width > 0 ? box.width : size.width;
      set("--turned-w", `${tall}px`);
      set("--turned-h", `${wide}px`);
      set("--turned", `matrix(0, -1, 1, 0, 0, ${tall})`);
      root.dataset.turned = "";
      told = same(told, { turn, width: tall, height: wide });
    }
    if (said !== null && same(said, told) === said) return;
    const first = said === null;
    said = told;
    if (!first) for (const f of [...listeners]) f();
  };
  lay = place;
  place();
  win.addEventListener("resize", place);
  win.addEventListener("orientationchange", place);
  const finger = typeof win.matchMedia === "function" ? win.matchMedia(FINGER) : undefined;
  finger?.addEventListener("change", place);
  const box = typeof ResizeObserver === "function" ? new ResizeObserver(place) : undefined;
  box?.observe(root);
  return () => {
    win.removeEventListener("resize", place);
    win.removeEventListener("orientationchange", place);
    finger?.removeEventListener("change", place);
    box?.disconnect();
    if (lay === place) lay = null;
  };
}

// ---- boxes and points ----

/** What has a box: an element. */
type Boxed = Pick<Element, "getBoundingClientRect">;

/** An element's box on the page, CSS pixels: the browser's `getBoundingClientRect`, in the page's own directions;
 *  none of an element that is not there. */
export function boxOf(el: Boxed): DOMRect;
export function boxOf(el: Boxed | null | undefined): DOMRect | undefined;
export function boxOf(el: Boxed | null | undefined): DOMRect | undefined {
  if (el === null || el === undefined) return undefined;
  const r = el.getBoundingClientRect();
  if (told.turn === 0) return r;
  const b = turnedBox(r, tall);
  return new DOMRect(b.x, b.y, b.width, b.height);
}

/** Where a pointer is on the page, CSS pixels: the event's `clientX` and `clientY`, in the page's own directions. */
export function pointOf(e: { readonly clientX: number; readonly clientY: number }): { x: number; y: number } {
  return told.turn === 0 ? { x: e.clientX, y: e.clientY } : turnedPoint(e.clientX, e.clientY, tall);
}

/** What lies at a point of the page (`pointOf`'s, `boxOf`'s). */
export function elementAt(x: number, y: number, doc: Document = document): Element | null {
  return told.turn === 0 ? doc.elementFromPoint(x, y) : doc.elementFromPoint(y, tall - x);
}
