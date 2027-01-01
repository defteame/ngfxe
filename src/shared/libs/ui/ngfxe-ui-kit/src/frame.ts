// SPDX-License-Identifier: MPL-2.0
// The page's frame: the box the page lays itself out in, and the one place that knows how that box lies in the window.
//
// It is the window itself. A phone held turned to the right (a communicator open, a phone with a wide display) lies a
// quarter turn in a phone's screen that stands upright, and it alone (`laid`): the page's words, bars and menus stand,
// as the hand does. Once the device is known to be on its side (its sensor says so, `./turn.ts` the rule, `./gravity.ts`
// the sensor, or the person does) the whole page lies there with it (`turn`): the frame is then the window with its
// sides swapped, and what is held lies in it as it is. Which quarter goes by the side the device is on, or was on last,
// at first the usual one, its top to the left. Once the system has turned the page itself the window is wider than tall
// and nothing is turned: never twice.
//
// The page's turn is on `body`, so every overlay put into it (a dialog, a menu, a toast) comes along; `html` stays the
// window. Nothing else knows of it. What is laid on a standing page is one box of the page's (`laidStyle`). A component
// asks here instead of the browser:
//
// - how large: `--app-w`, `--app-h` (the page), `--view-w`, `--view-h` (what an overlay may fill) and `--safe-top`,
//   `--safe-right`, `--safe-bottom`, `--safe-left` in CSS (`./styles.css`), `frameNow` or `useFrame` in code;
// - where: `boxOf` for an element, `pointOf` for a pointer, `elementAt` for what lies at a point, all in the page's own
//   directions. Unturned they are the browser's own numbers, untouched;
// - the same for what is held, in its own directions, whichever of the two is turned: `useLaid`, `laidBoxOf`,
//   `laidPointOf`. A component asks for the one or the other, never for both.
//
// The lint rule `ngfxe/frame-home` (`../lint/homes.mjs`) keeps the browser's own questions in this file.

import { useSyncExternalStore } from "react";

import { followGravity } from "./gravity";
import { holdOn, turnStep, USUAL, type Hold, type Side, type Way } from "./turn";

export { USUAL, type Side };

/** How the page lies in the window, degrees as in CSS: as the window does, or a quarter turn, its head at the window's
 *  right edge (90) or its left edge (-90). */
export type Turn = 0 | Side;

/** The edge of the page at the device's own foot, where a phone's page has its bar however it lies: its lower edge, or
 *  the right or the left one of a page on its side. */
export type Foot = "bottom" | "right" | "left";

/** The page's size in its own directions, CSS pixels, how it lies in the window, and where the device's foot is. */
export interface Frame {
  turn: Turn;
  /** How what is held lies on the page: a quarter turn on a page that stands, 0 on one that lies with it. */
  laid: Turn;
  foot: Foot;
  width: number;
  height: number;
  /** The page stands for the system's keyboard alone, and lies on its side again once that is gone. */
  raised?: true;
}

/** What decides the turn, beside the window. */
export interface FrameAsk {
  /** How the phone on the page is held in the position it is in (`Face.poses`' `hold`): `right`, turned a quarter to
   *  the right. */
  hold: "upright" | "right";
  /** The person wants it upright all the same. */
  upright: boolean;
  /** The person holds the device on its side: the page lies there, whatever a sensor says. */
  turned: boolean;
  /** A text field has the system's on-screen keyboard, which no page can turn. */
  typing: boolean;
  /** The page goes by how the device is held, where its sensor says it. */
  follow: boolean;
}

/** A page with no phone on it, or one that is held upright. */
export const UPRIGHT: FrameAsk = { hold: "upright", upright: false, turned: false, typing: false, follow: true };

/** Anything is turned only in a window narrower than this, CSS pixels: turned, that width is the page's height, and
 *  below this height a window under a finger is phone-shaped (`./layout.ts`'s `QUERIES.phone`), so the page keeps the
 *  class of window its style sheets read. The glass's own shorter side is under it too: a narrow window beside another
 *  one on a tablet is not turned, as nobody turns the tablet for it. */
export const TURN_BELOW = 500;

/** How what is held lies in a window of this size, CSS pixels, whose primary pointer is a finger's or not, on a device
 *  that is on that side, or was last. `glass`: the shorter side of the device's whole screen; 0 where the browser does
 *  not say. */
export function heldTurn(
  win: { width: number; height: number; finger: boolean; glass: number },
  ask: FrameAsk,
  side: Side,
): Turn {
  const lies =
    ask.hold === "right" &&
    !ask.upright &&
    win.finger &&
    win.width < TURN_BELOW &&
    win.glass < TURN_BELOW &&
    win.height > win.width;
  return lies ? side : 0;
}

/** How the page lies where what is held lies so (`heldTurn`): with it, once the device is known to be on its side. The
 *  system's own keyboard stands, and the page with it. */
export const pageTurn = (lies: Turn, ask: FrameAsk, way: Way): Turn =>
  !ask.typing && (ask.turned || (ask.follow && way !== 0)) ? lies : 0;

/** Where the device's foot is on a page that lies so. `angle`: how far the system has turned the window, degrees
 *  (`screen.orientation`): 90 with the device's top to the left. A window that is wide by itself has it at the right. */
export function footOf(turn: Turn, win: { width: number; height: number }, angle: number): Foot {
  if (turn !== 0) return turn === 90 ? "right" : "left";
  if (win.width <= win.height) return "bottom";
  return angle === 270 ? "left" : "right";
}

/** Which side of a page the system turned is the device's foot, as the browser says it, for the style sheet
 *  (`./styles.css`): an iPhone's browser keeps the notch's room free at both sides, and only its head has the notch. Null
 *  on a page that stands or turned itself, whose sides the browser has right, and where it is not said. */
export const footSaid = (
  turn: Turn,
  win: { width: number; height: number; finger: boolean },
  angle: number | undefined,
): Foot | null =>
  turn === 0 && win.finger && win.width > win.height && (angle === 90 || angle === 270)
    ? footOf(turn, win, angle)
    : null;

/** A page on its side in a browser's view, CSS pixels: how wide the page is laid out, how wide the whole view is
 *  (`100vw`), how much of it is in sight (`innerWidth`), and the room the glass's edges need at the view's left and
 *  right (`env()`). */
export interface InView {
  page: number;
  view: number;
  seen: number;
  left: number;
  right: number;
}

/** Where a browser lays the page out beside the glass's edges by itself and still tells it to keep clear of them, as
 *  Chrome on an iPhone does with the camera's: how much of its view it keeps free beside the page (`kept`), and how far
 *  the page has slid back into that at its left (`slid`), CSS pixels. Null where the page fills the view, and the
 *  browser's word on the edges stands.
 *
 *  It is WebKit's own reckoning (`UIProcess/API/ios/WKWebViewIOS.mm`): a scroll view that insets its content by the
 *  safe areas takes them off the page's width (`activeViewLayoutSize`) and leaves the viewport's units the whole view
 *  (`_dispatchSetActiveUnobscuredSizes`). What is in sight is the part of the view that has page in it
 *  (`_createVisibleContentRectUpdate`): the page's own width while it lies clear of the edge, more by what it has slid. */
export function clearOf(at: InView): { kept: number; slid: number } | null {
  const kept = at.view - at.page;
  const need = at.left + at.right;
  // the browser rounds the page's width and what is in sight to whole pixels
  if (need < 1 || Math.abs(kept - need) > 1) return null;
  const slid = at.seen - at.page;
  return { kept, slid: slid > 1 ? Math.min(slid, at.left) : 0 };
}

/** A length as whole device pixels, CSS pixels: a page moved by a part of one is drawn blurred. */
export function wholePixels(length: number, ratio: number): number {
  const r = ratio > 0 ? ratio : 1;
  return Math.round(length * r) / r;
}

/** The window a page is turned in: which quarter, and the window's size, CSS pixels. */
export interface TurnedIn {
  turn: Side;
  width: number;
  height: number;
}

/** A point of the window in the directions of the page turned in it: the page's head is the window's right edge and its
 *  left end the window's top (90), or its left edge and its foot (-90). */
export const turnedPoint = (x: number, y: number, win: TurnedIn): { x: number; y: number } =>
  win.turn === 90 ? { x: y, y: win.width - x } : { x: win.height - y, y: x };

/** A point of the turned page in the window's own directions. */
export const windowPoint = (x: number, y: number, win: TurnedIn): { x: number; y: number } =>
  win.turn === 90 ? { x: win.width - y, y: x } : { x: y, y: win.height - x };

/** A box of the window in the directions of the page turned in it. */
export const turnedBox = (
  r: { left: number; right: number; top: number; bottom: number },
  win: TurnedIn,
): { x: number; y: number; width: number; height: number } => ({
  // the corner that is the page's upper left
  ...(win.turn === 90 ? turnedPoint(r.right, r.top, win) : turnedPoint(r.left, r.bottom, win)),
  width: r.bottom - r.top,
  height: r.right - r.left,
});

/** The transform that lays a page of the swapped size so in its window, its origin the upper left corner. */
export const turnedBy = (win: TurnedIn): string =>
  win.turn === 90 ? `matrix(0, 1, -1, 0, ${win.width}, 0)` : `matrix(0, -1, 1, 0, 0, ${win.height})`;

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
/** The side the page lies on, and what the rule of its turn keeps. An ask leaves it as it is: the next phone lies as
 *  the last one did. */
let held: Hold = holdOn(USUAL);
/** The frame as last told, and the window the page is turned in, its size as in the page's transform; null while it is
 *  not turned. */
let told: Frame = { turn: 0, laid: 0, foot: "bottom", width: 0, height: 0 };
let turnedIn: TurnedIn | null = null;
/** The window what is held lies in, on a page turned with it or not; null while it does not lie. */
let laidIn: TurnedIn | null = null;
/** Reads the window and lays the page out again; null while no page is kept (`keepFrame`). */
let lay: (() => void) | null = null;
const listeners = new Set<() => void>();

/** The window's size as the page is laid out in it: the root's client box (never the visual viewport's: a pinch-zoom,
 *  the on-screen keyboard and the browser's own bars leave it as it is), the window's own only where the page has no
 *  layout, as in a test's document. */
export function windowSize(win: Window): { width: number; height: number } {
  const root = win.document.documentElement;
  return {
    width: root.clientWidth > 0 ? root.clientWidth : win.innerWidth,
    height: root.clientHeight > 0 ? root.clientHeight : win.innerHeight,
  };
}

const matches = (win: Window, query: string): boolean | null =>
  typeof win.matchMedia === "function" ? win.matchMedia(query).matches : null;

/** The two ends of a touch. */
const ENDS = ["touchend", "touchcancel"] as const;

/** The primary pointer is a finger's. */
const FINGER = "(pointer: coarse)";

/** The view a page is laid out in, as the browser's own units and safe areas have it. */
function inView(win: Window, page: number): InView {
  const probe = win.document.createElement("div");
  probe.style.cssText =
    "position:fixed;visibility:hidden;pointer-events:none;box-sizing:border-box;width:100vw;" +
    "padding:0 env(safe-area-inset-right,0px) 0 env(safe-area-inset-left,0px)";
  win.document.documentElement.append(probe);
  const { paddingLeft, paddingRight } = win.getComputedStyle(probe);
  const view = probe.getBoundingClientRect().width;
  probe.remove();
  return { page, view, seen: win.innerWidth, left: parseFloat(paddingLeft) || 0, right: parseFloat(paddingRight) || 0 };
}

/** `now`, as the frame `old` where the two say the same (a follower compares frames by identity). */
const same = (old: Frame, now: Frame): Frame =>
  (["turn", "laid", "foot", "width", "height", "raised"] as const).every((k) => old[k] === now[k]) ? old : now;

/** How far the system has turned the window, degrees; undefined where the browser does not say. */
const angleOf = (win: Window): number | undefined =>
  (win.screen as { orientation?: ScreenOrientation }).orientation?.angle;

/** The page unturned in a window, what is held lying so on it; `raised`: only for as long as a text field is used. */
const unturned = (win: Window, laid: Turn, raised: boolean): Frame => {
  const size = windowSize(win);
  const foot = footOf(0, size, angleOf(win) ?? 0);
  return { turn: 0, laid, foot, ...size, ...(raised ? { raised } : {}) };
};

/** The page's frame now. */
export function frameNow(): Frame {
  if (told.turn === 0) told = same(told, unturned(window, told.laid, told.raised === true));
  return told;
}

/** Whether the page lies turned in the window now: then it is wider than tall. */
export const pageTurned = (): boolean => told.turn !== 0;

/** Whether what is held lies on its side in the window now, the page with it or not. */
export const heldLies = (): boolean => laidIn !== null;

/** Tells the frame what is on the page: the parts named, the others as they were. The page is laid out by it at once. */
export function askFrame(part: Partial<FrameAsk>): void {
  const next = { ...asked, ...part };
  if ((Object.keys(next) as (keyof FrameAsk)[]).every((k) => next[k] === asked[k])) return;
  asked = next;
  lay?.();
}

/** The side what is held lies on. */
export const sideNow = (): Side => held.side;

/** Lays it on that side: the person's word, or the side it was on last time. */
export function layOn(side: Side): void {
  if (side === held.side) return;
  held = { ...held, side, way: held.way === 0 ? 0 : side, other: null };
  lay?.();
}

/** How far from the window's left or right edge a swipe begins that iOS's browsers take for the way back, CSS pixels. */
const SWIPE = 24;

/** Whether a touch begins where a browser's swipe back does: at the window's own left or right edge, whichever way the
 *  page lies in it. */
export function atSwipeEdge(touch: { readonly clientX: number }, win: Window = window): boolean {
  return touch.clientX < SWIPE || touch.clientX > windowSize(win).width - SWIPE;
}

/** Whether the browser draws the page larger than it is laid out: its own pinch of the page. What keeps two fingers for
 *  itself leaves them to the browser then, or nothing there would bring the page back. */
export const pageZoomed = (win: Window = window): boolean => (win.visualViewport?.scale ?? 1) > 1.01;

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
 *  while the page is turned `data-turned`, where its head is (`right`, `left`), with the page's size and its transform
 *  (`./styles.css` lays `body` out by them); on one the system turned `data-foot`, the device's foot (`footSaid`), and
 *  `data-clear` where the browser has laid it beside the glass's edges itself, with `--kept` and `--slid` (`clearOf`); on
 *  one the browser's own pinch has made larger `data-zoomed`. The sensor is followed only while the page is turned and
 *  seen. It follows the window by the root's own box, which says every change of it: at a page's start a browser can give
 *  another `innerHeight` first and send no resize. A page that slides in its view says so by the visual viewport alone.
 *  Returns its removal. */
export function keepFrame(win: Window = window): () => void {
  const root = win.document.documentElement;
  const set = (name: string, value: string | null) => {
    if (value === null) root.style.removeProperty(name);
    else if (root.style.getPropertyValue(name) !== value) root.style.setProperty(name, value);
  };
  /** The frame its followers were last told (`frameNow` may have read a newer one since). */
  let said: Frame | null = null;
  let unfollow: (() => void) | null = null;
  /** When a finger was on the glass last, ms; on it now: none has left yet. */
  let touched = -Infinity;
  /** What was in sight of the view across when the frame was last laid out: a page a finger slides says nothing of it. */
  let seen = win.innerWidth;
  const fingers = (e: TouchEvent) => {
    touched = e.touches.length > 0 ? Infinity : e.timeStamp;
    if (e.touches.length === 0 && win.innerWidth !== seen) place();
  };
  /** The end of a touch is told where it began, and there alone once that is off the page: a key that a turn drew anew
   *  under the finger. */
  const left = (e: Event) => {
    const at = e.currentTarget as Node;
    if (!at.isConnected) fingers(e as TouchEvent);
    if ((e as TouchEvent).touches.length === 0) for (const t of ENDS) at.removeEventListener(t, left);
  };
  const came = (e: TouchEvent) => {
    fingers(e);
    for (const t of ENDS) e.target?.addEventListener(t, left, { passive: true });
  };
  /** Follows the sensor, or no longer. */
  const follow = (on: boolean) => {
    if (on === (unfollow !== null)) return;
    unfollow?.();
    unfollow = null;
    // what was read before a pause is not followed on
    held = { ...held, down: null, other: null };
    if (!on) return;
    unfollow = followGravity((down, at) => {
      const was = held.way;
      held = turnStep(held, down, at, Math.min(touched, at));
      if (held.way !== was) place();
    }, win);
  };
  /** The window that something is turned so in: the root's box to the part of a pixel, which its client size rounds off;
   *  the side it is moved by, in whole device pixels. */
  const quarter = (turn: Side, size: { width: number; height: number }): TurnedIn => {
    const box = root.getBoundingClientRect();
    const whole = (length: number) => wholePixels(length, win.devicePixelRatio);
    const [wide, tall] = [box.width > 0 ? box.width : size.width, box.height > 0 ? box.height : size.height];
    return turn === 90 ? { turn, width: whole(wide), height: tall } : { turn, width: wide, height: whole(tall) };
  };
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
    const glass = Math.min(win.screen.width, win.screen.height);
    const finger = matches(win, FINGER) ?? false;
    const lies = heldTurn({ ...size, finger, glass }, asked, held.side);
    const turn = pageTurn(lies, asked, held.way);
    const foot = footSaid(turn, { ...size, finger }, angleOf(win));
    if (foot === null) delete root.dataset.foot;
    else root.dataset.foot = foot;
    // a page the browser's own pinch has larger shows less of itself: what was measured before stands
    if (!pageZoomed(win)) {
      const clear = turn === 0 && finger && size.width > size.height ? clearOf(inView(win, size.width)) : null;
      if (clear === null) delete root.dataset.clear;
      else root.dataset.clear = "";
      set("--kept", clear === null ? null : `${String(clear.kept)}px`);
      set("--slid", clear === null ? null : `${String(clear.slid)}px`);
      seen = win.innerWidth;
      // back beside the edge, once the turn has ended: a page that was opened on its side begins under it. The browser puts
      // its view right at any scroll that is asked for, also of a page that has nothing to scroll; not at one to 0, 0
      if (clear !== null && clear.slid > 0 && foot !== null) win.scrollTo(0, 1);
    }
    const heeded = lies !== 0 && asked.follow;
    // not known any more once nothing lies: the device may be stood up meanwhile, unheard
    if (!heeded) held = { ...held, way: 0, fresh: true };
    follow(heeded && win.document.visibilityState !== "hidden");
    laidIn = lies === 0 ? null : quarter(lies, size);
    turnedIn = turn === 0 ? null : laidIn;
    if (turnedIn === null) {
      delete root.dataset.turned;
      for (const name of ["--turned-w", "--turned-h", "--turned"]) set(name, null);
      const raised = asked.typing && pageTurn(lies, { ...asked, typing: false }, held.way) !== 0;
      told = same(told, unturned(win, lies, raised));
    } else {
      set("--turned-w", `${turnedIn.height}px`);
      set("--turned-h", `${turnedIn.width}px`);
      set("--turned", turnedBy(turnedIn));
      root.dataset.turned = turn === 90 ? "right" : "left";
      const [w, h] = [turnedIn.height, turnedIn.width];
      told = same(told, { turn, laid: 0, foot: footOf(turn, size, 0), width: w, height: h });
    }
    if (said !== null && same(said, told) === said) return;
    const first = said === null;
    said = told;
    if (!first) for (const f of [...listeners]) f();
  };
  const zoomed = () => {
    if (pageZoomed(win)) root.dataset.zoomed = "";
    else delete root.dataset.zoomed;
  };
  lay = place;
  place();
  zoomed();
  win.visualViewport?.addEventListener("resize", zoomed);
  win.visualViewport?.addEventListener("resize", place);
  win.addEventListener("resize", place);
  win.addEventListener("orientationchange", place);
  win.document.addEventListener("visibilitychange", place);
  const heard = { passive: true, capture: true };
  win.document.addEventListener("touchstart", came, heard);
  for (const t of ENDS) win.document.addEventListener(t, fingers, heard);
  const finger = typeof win.matchMedia === "function" ? win.matchMedia(FINGER) : undefined;
  finger?.addEventListener("change", place);
  const box = typeof ResizeObserver === "function" ? new ResizeObserver(place) : undefined;
  box?.observe(root);
  return () => {
    win.visualViewport?.removeEventListener("resize", zoomed);
    win.visualViewport?.removeEventListener("resize", place);
    win.removeEventListener("resize", place);
    win.removeEventListener("orientationchange", place);
    win.document.removeEventListener("visibilitychange", place);
    win.document.removeEventListener("touchstart", came, heard);
    for (const t of ENDS) win.document.removeEventListener(t, fingers, heard);
    finger?.removeEventListener("change", place);
    box?.disconnect();
    follow(false);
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
  return boxIn(el.getBoundingClientRect(), turnedIn);
}

/** A box the browser gives, in the directions of what is turned so in the window. */
function boxIn(r: DOMRect, win: TurnedIn | null): DOMRect {
  if (win === null) return r;
  const b = turnedBox(r, win);
  return new DOMRect(b.x, b.y, b.width, b.height);
}

const pointIn = (e: At, win: TurnedIn | null) =>
  win === null ? { x: e.clientX, y: e.clientY } : turnedPoint(e.clientX, e.clientY, win);

/** Where an event is in the window. */
type At = { readonly clientX: number; readonly clientY: number };

/** Where a pointer is on the page, CSS pixels: the event's `clientX` and `clientY`, in the page's own directions. */
export function pointOf(e: At): { x: number; y: number } {
  return pointIn(e, turnedIn);
}

/** What lies at a point of the page (`pointOf`'s, `boxOf`'s). */
export function elementAt(x: number, y: number, doc: Document = document): Element | null {
  const at = turnedIn === null ? { x, y } : windowPoint(x, y, turnedIn);
  return doc.elementFromPoint(at.x, at.y);
}

// ---- what is held, on a page that stands ----

/** How what is held lies on the page, the window's size in its own directions, CSS pixels, and where the device's foot
 *  is for it. */
export interface Laid {
  turn: Turn;
  foot: Foot;
  width: number;
  height: number;
}

/** What is held, now. */
export function laidNow(): Laid {
  const { laid: turn, foot, width, height } = frameNow();
  if (turn === 0) return { turn, foot, width, height };
  return { turn, foot: footOf(turn, { width, height }, 0), width: height, height: width };
}

/** How what is held lies, followed. */
export function useLaid(): Laid {
  useFrame();
  return laidNow();
}

/** `boxOf` in the directions of what is held. */
export function laidBoxOf(el: Boxed): DOMRect;
export function laidBoxOf(el: Boxed | null | undefined): DOMRect | undefined;
export function laidBoxOf(el: Boxed | null | undefined): DOMRect | undefined {
  return el === null || el === undefined ? undefined : boxIn(el.getBoundingClientRect(), laidIn);
}

/** `pointOf` in the directions of what is held. */
export function laidPointOf(e: At): { x: number; y: number } {
  return pointIn(e, laidIn);
}

/** The place of what is held in a room of the page's of this size, CSS pixels: its box there, whose own directions are
 *  its. Unturned it fills the room. */
export function laidStyle(turn: Turn, room: { width: number; height: number }): Record<string, string> {
  if (turn === 0) return { inset: "0" };
  return {
    left: "0",
    top: "0",
    width: `${room.height}px`,
    height: `${room.width}px`,
    transformOrigin: "0 0",
    transform: turnedBy({ turn, ...room }),
  };
}
