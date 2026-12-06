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

import { useLayoutEffect, useRef, useState, type RefObject } from "react";

import type { Density } from "@ngfxe/ui-kit/layout";
import { tokenPx } from "@ngfxe/ui-kit/tokens";

import { drawnBars } from "./barHeights";
import { menuMode, widePanel, type Shell } from "./shell";
import { useShellLayout } from "./ShellProvider";
import { layoutWindow, type WindowSize } from "./window";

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

/** The window's safe areas as the page is laid out (`env(safe-area-inset-*)`, read from a probe); none where the page
 *  cannot tell (a test's document). */
export function safeInsets(): Insets {
  const probe = document.createElement("div");
  probe.style.cssText =
    "position:fixed;visibility:hidden;pointer-events:none;padding:env(safe-area-inset-top,0px) env(safe-area-inset-right,0px) env(safe-area-inset-bottom,0px) env(safe-area-inset-left,0px)";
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
 *  is its status line alone (its menu a sheet), and none where the person hid it (`stowed`: its row is the safe area
 *  alone). `density`: the panel's width is the comfortable density's wider one from 1280 px. */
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
  return {
    width: Math.max(0, win.width - (phone ? 0 : panel) - insets.left - insets.right),
    // (the phone's shell turned on its side has no status line: the phone's status stands over its controls)
    height: Math.max(
      0,
      win.height -
        (phone ? (win.width > win.height || stowed ? 0 : b.line) : b.top + b.bottom) -
        insets.top -
        insets.bottom,
    ),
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

/** The stage's room for the phone, kept current: `area`'s box where it is laid out, else the window's less the bars
 *  (the phone's bar none where hidden: `stowed`), the menu (`menu`: the store's `menu.open`) and the safe areas.
 *  Measured before the first paint, so the phone is laid out once at its room; `willChange` is told just before a new
 *  room is given. */
export function useStageRoom(
  menu: boolean,
  area: RefObject<HTMLElement | null> | null = null,
  willChange?: () => void,
  stowed = false,
): Room {
  const { shell, density } = useShellLayout();
  const [room, setRoom] = useState(() => stageRoom(layoutWindow(), menu, safeInsets(), shell, stowed, density));
  // the room as last given, and who is told just before it changes (the phone's size in motion takes over then)
  const last = useRef(room);
  const will = useRef(willChange);
  useLayoutEffect(() => {
    will.current = willChange;
  });
  useLayoutEffect(() => {
    const el = area?.current ?? null;
    let media: MediaQueryList | undefined;
    const update = () => {
      const win = layoutWindow();
      const r = (el ? laidOutRoom(el, win.dpr) : null) ?? stageRoom(win, menu, safeInsets(), shell, stowed, density);
      const old = last.current;
      if (r.width !== old.width || r.height !== old.height || r.dpr !== old.dpr) {
        will.current?.();
        last.current = r;
        setRoom(r);
      }
      watchDpr();
    };
    const watchDpr = () => {
      media?.removeEventListener("change", update);
      media = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
      media.addEventListener("change", update);
    };
    update();
    window.addEventListener("resize", update);
    const ro = el && typeof ResizeObserver === "function" ? new ResizeObserver(update) : undefined;
    if (el) ro?.observe(el);
    return () => {
      window.removeEventListener("resize", update);
      media?.removeEventListener("change", update);
      ro?.disconnect();
    };
  }, [menu, area, shell, stowed, density]);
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

/** Whether a change of the room is a step of a window being dragged (`nextScale`): it came within `SETTLE_MS` of the
 *  one before, the phone was shown a moment earlier (`shownAt`: its first layout is no drag), and the room did not turn
 *  (a turned phone is laid out at once). */
export function midDrag(before: RoomChange | null, now: RoomChange, shownAt: number): boolean {
  if (before === null || now.at - shownAt < SHOWN_MS || now.at - before.at >= SETTLE_MS) return false;
  const tall = (r: RoomChange["room"]) => r.height > r.width;
  return tall(before.room) === tall(now.room);
}
