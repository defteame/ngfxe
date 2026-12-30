// SPDX-License-Identifier: MPL-2.0
// The room the phone has: the stage's box as the page lays it out (what the app shell's bars, the menu at the stage's
// left and the safe areas leave), and the device's pixels per CSS pixel; what "as large as fits" fits, and what the
// launcher quotes it at. Where no stage is laid out (the configuration's quote before a phone runs, a test's document)
// it is the window's size less those bars and that menu. Every size is the layout's, never the visual viewport's, so a
// pinch-zoom, the on-screen keyboard (it lies over the page: `index.html`'s viewport) and the browser's own bars leave
// it as it is; iOS Safari gives `innerWidth` and `innerHeight` as the visual viewport's, which a zoom shrinks. It
// follows the window: a resize, a turn, a browser zoom, a move to another monitor (a new `devicePixelRatio`). It
// belongs to the app shell, below every layer: the running phone's stage and the configuration's "as large as fits"
// read it alike.

import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { flushSync } from "react-dom";

import type { Density } from "@ngfxe/ui-kit/layout";
import { tokenPx } from "@ngfxe/ui-kit/tokens";

import { drawnBars } from "./barHeights";
import { menuMode, widePanel, type Shell } from "./shell";
import { useShellLayout } from "./ShellProvider";
import { layoutWindow, onWindow, type WindowSize } from "./window";

/** The stage's room, CSS pixels, and the device's pixels per CSS pixel. */
export interface Room {
  width: number;
  height: number;
  dpr: number;
}

/** A chrome's length token in CSS pixels, 0 where the page has none to read. */
function chrome(name: `--${string}`): number {
  const v = tokenPx(name);
  return Number.isFinite(v) ? v : 0;
}

/** The app shell's bars, CSS pixels, as drawn (`./barHeights.ts`, never the theme's `--chrome-*` bar heights, which no
 *  bar draws): the desktop's top bar above the stage and its status bar under it (at the density's small control); on a
 *  phone's window (the phone's shell) only its bar under the stage. */
export function bars(): { top: number; bottom: number; line: number } {
  return drawnBars();
}

/** The width the menu takes from the stage in a window of this size, CSS pixels, from the theme (its rail's, and with
 *  its panel shown `--chrome-rail`, `--chrome-panel`, or `--chrome-panel-wide` where `wide`: `./shell.ts`'s
 *  `widePanel`); `open`: the person has it expanded. */
export function menuWidth(open: boolean, windowWidth: number, windowHeight = Infinity, wide = false): number {
  const mode = menuMode(windowWidth, windowHeight);
  const rail = chrome("--chrome-rail");
  const panel = chrome(wide ? "--chrome-panel-wide" : "--chrome-panel");
  return mode === "dock" ? (open ? panel : rail) : mode === "rail" ? rail : 0;
}

/** The safe areas at a window's edges, CSS pixels: a notch, a home bar, a home-screen app's status bar. */
export interface Insets {
  top: number;
  right: number;
  bottom: number;
  left: number;
}

/** No safe areas (a computer's window). */
export const NO_INSETS: Insets = { top: 0, right: 0, bottom: 0, left: 0 };

/** The window's safe areas as the page is laid out (the frame's `--safe-*`, read from a probe); none where the page
 *  cannot tell (a test's document). */
export function safeInsets(): Insets {
  const probe = document.createElement("div");
  probe.style.cssText =
    "position:fixed;visibility:hidden;pointer-events:none;padding:var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left)";
  document.body.append(probe);
  const cs = getComputedStyle(probe);
  const px = (v: string) => {
    const n = parseFloat(v);
    return Number.isFinite(n) ? n : 0;
  };
  const out = {
    top: px(cs.paddingTop),
    right: px(cs.paddingRight),
    bottom: px(cs.paddingBottom),
    left: px(cs.paddingLeft),
  };
  probe.remove();
  return out;
}

/** The stage's room in a window of this size where no stage is laid out: the window's less the bars, the menu (expanded
 *  or not) and the safe areas (`insets`) the bars and the stage keep clear of. In the phone's shell (`shell`) the bar
 *  is its status line alone (its menu a sheet), and none while it is hidden (`stowed`). `density`: the panel's width is the comfortable density's wider one from 1280 px. */
export function stageRoom(
  win: WindowSize,
  menu: boolean,
  insets: Insets = NO_INSETS,
  shell: Shell = "desktop",
  stowed = false,
  density: Density = "compact",
): Room {
  const phone = shell === "phone";
  const b = bars();
  const panel = menuWidth(menu, win.width, win.height, widePanel(density, win.width));
  // the phone's bar stands under the stage, or along the side of a page on its side
  const line = phone && !stowed ? b.line : 0;
  const side = win.width > win.height;
  return {
    width: Math.max(0, win.width - (phone ? (side ? line : 0) : panel) - insets.left - insets.right),
    height: Math.max(0, win.height - (phone ? (side ? 0 : line) : b.top + b.bottom) - insets.top - insets.bottom),
    dpr: win.dpr > 0 ? win.dpr : 1,
  };
}

/** The stage's room as laid out: its box's inside, CSS pixels (a transform, a visual-viewport zoom or a scrollbar of
 *  its own content leave it as it is); null where it has no layout. */
export function laidOutRoom(el: Pick<HTMLElement, "clientWidth" | "clientHeight">, dpr: number): Room | null {
  return el.clientWidth > 0 && el.clientHeight > 0
    ? { width: el.clientWidth, height: el.clientHeight, dpr: dpr > 0 ? dpr : 1 }
    : null;
}

/** Whether the page has `el` at `room` now, or cannot tell: where it has not, a newer room is on its way. */
export function standsAt(el: Pick<HTMLElement, "clientWidth" | "clientHeight"> | null, room: Room): boolean {
  const now = el === null ? null : laidOutRoom(el, room.dpr);
  return now === null || (now.width === room.width && now.height === room.height);
}

/** Who keeps the phone's motion while the views of it come and go (`../../features/phone/stage/StageTransition.ts`):
 *  told just before a new room is given (`rested`: what the steps of a turn came to), and the changes so far. */
export interface RoomKeeper {
  readonly roomWillChange: (rested: boolean) => void;
  readonly changes: RoomChanges;
}

/** The stage's room for the phone, kept current: `area`'s box where it is laid out, else the window's less the bars
 *  (the phone's bar none where hidden: `stowed`), the menu (`menu`: the store's `menu.open`) and the safe areas.
 *  Measured before the first paint, so the phone is laid out once at its room; `keeper` is told just before a new one
 *  is given. Under a finger the steps in which a browser gives a turned page its size are waited out
 *  (`RoomChanges.step`), and what they came to is given once: one calm change, not a dozen. */
export function useStageRoom(
  menu: boolean,
  area: RefObject<HTMLElement | null> | null = null,
  keeper?: RoomKeeper,
  stowed = false,
): Room {
  const { shell, density, coarse } = useShellLayout();
  const [room, setRoom] = useState(() => stageRoom(layoutWindow(), menu, safeInsets(), shell, stowed, density));
  // the room as last given
  const last = useRef(room);
  const [unkept] = useState(() => new RoomChanges());
  const changes = keeper?.changes ?? unkept;
  useLayoutEffect(() => {
    const el = area?.current ?? null;
    let media: MediaQueryList | undefined;
    let rest: ReturnType<typeof setTimeout> | undefined;
    // what the page itself did is given at once: this view brought in, also with a turn, its bar or its menu come or gone
    let own = true;
    const give = (r: Room, rested = false) => {
      keeper?.roomWillChange(rested);
      last.current = r;
      setRoom(r);
    };
    const update = () => {
      const win = layoutWindow();
      const r = (el ? laidOutRoom(el, win.dpr) : null) ?? stageRoom(win, menu, safeInsets(), shell, stowed, density);
      const old = last.current;
      const step = changes.step(r, performance.now());
      clearTimeout(rest);
      if (r.width !== old.width || r.height !== old.height || r.dpr !== old.dpr) {
        // and so is a room the phone would hang out of
        if (coarse && !own && step && !cramped(old, r))
          rest = setTimeout(() => {
            give(r, true);
          }, SETTLE_MS);
        else give(r);
      }
      own = false;
      watchDpr();
    };
    const watchDpr = () => {
      media?.removeEventListener("change", update);
      media = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
      media.addEventListener("change", update);
    };
    update();
    // a stage that is observed is measured once the page is laid out in its window, the bar at its new place, and the
    // phone drawn with it; as the window says it has changed neither has moved yet
    const ro =
      el && typeof ResizeObserver === "function"
        ? new ResizeObserver(() => {
            flushSync(update);
          })
        : undefined;
    if (el) ro?.observe(el);
    const off = ro ? () => undefined : onWindow(update);
    return () => {
      off();
      clearTimeout(rest);
      media?.removeEventListener("change", update);
      ro?.disconnect();
    };
  }, [menu, area, keeper, changes, shell, stowed, density, coarse]);
  useEffect(() => {
    changes.drawn(performance.now());
  }, [room, changes]);
  return room;
}

/** How long the room keeps its size before the phone takes a larger scale while the window is dragged, milliseconds
 *  (`../../model/skin/size.ts`'s `nextScale`); and how long a phone is shown before a change of its room can count as a
 *  drag. */
export const SETTLE_MS = 150;
export const SHOWN_MS = 600;

/** A change of the stage's room: the room, and when (milliseconds, the page's clock). */
export interface RoomChange {
  room: Pick<Room, "width" | "height">;
  at: number;
}

/** The most a side changes by in one step of a turn that a browser draws out, as a part of itself: Chrome on an iPhone
 *  gives the page its new height in some ten steps of up to a fifth. */
const STEP = 0.25;

/** The changes of the stage's room as they come, whichever view draws the phone: the view may change with the very turn
 *  whose steps are still to come. */
export class RoomChanges {
  #last: (RoomChange & { room: Room }) | null = null;
  #shownAt: number | null = null;

  /** Whether `room`, measured `at`, is one more step of a window on its way to its size. */
  step(room: Room, at: number): boolean {
    const shownAt = (this.#shownAt ??= at);
    const before = this.#last;
    if (before === null) {
      this.#last = { room, at };
      return false;
    }
    const same = before.room.width === room.width && before.room.height === room.height && before.room.dpr === room.dpr;
    const now = same ? before : { room, at };
    this.#last = now;
    return midDrag(before, now, shownAt) && isStep(before.room, room);
  }

  /** The phone is drawn in the last one, `at`: a page that was busy with it until then hears of the next step late. */
  drawn(at: number): void {
    if (this.#last !== null) this.#last = { ...this.#last, at };
  }
}

/** Whether a room is the one before but for a step of a window on its way to its size: not turned, no side a quarter
 *  longer or shorter. */
export function isStep(old: Room, now: Room): boolean {
  const near = (a: number, b: number) => Math.abs(b - a) <= a * STEP;
  return now.dpr === old.dpr && near(old.width, now.width) && near(old.height, now.height);
}

/** Whether a room is so much smaller than the one the phone was laid out in that it cannot wait for the steps' end. */
function cramped(old: Room, now: Room): boolean {
  return now.width < old.width * (1 - STEP) || now.height < old.height * (1 - STEP);
}

/** Whether a change of the room is a step of a window being dragged (`nextScale`): it came within `SETTLE_MS` of the
 *  one before, the phone was shown a moment earlier (`shownAt`: its first layout is no drag), and the room did not turn
 *  (a turned phone is laid out at once). */
export function midDrag(before: RoomChange | null, now: RoomChange, shownAt: number): boolean {
  if (before === null || now.at - shownAt < SHOWN_MS || now.at - before.at >= SETTLE_MS) return false;
  const tall = (r: RoomChange["room"]) => r.height > r.width;
  return tall(before.room) === tall(now.room);
}
