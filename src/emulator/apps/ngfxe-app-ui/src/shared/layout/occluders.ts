// SPDX-License-Identifier: MPL-2.0
// What floats on the running phone's stage, as the shell measured it: the tab of hidden bars, their arrow
// (`../../features/phone/shell/BarCorner.tsx`). "As large as fits" keeps every key and screen clear of it
// (`../../model/skin/scene.ts`'s `floatingSets`), whatever size a theme or density gives it: it is measured as drawn,
// never estimated, but for a close up on an upright page whose tab was never drawn (`footTab`). The page keeps what it
// measured last, per density, pointer and place (`useFloatProfile`). The other way round the stage says where the tab's
// sign stands when a finger has more of the tab than is drawn (`noteTabAxis`). Beside the stage, from 1024 px windows the
// drawn phone keeps 16 px from the bars and the menu (`stageKeep`).

import { useLayoutEffect, useMemo, useSyncExternalStore, type RefObject } from "react";

import { TOAST_LANE } from "@ngfxe/ui-kit/components/sonner";
import { boxOf } from "@ngfxe/ui-kit/frame";
import { tokenPx } from "@ngfxe/ui-kit/tokens";

import { useRail } from "./rail";
import type { MenuMode, Shell } from "./shell";
import { useShellLayout } from "./ShellProvider";

/** A size, CSS pixels. */
export interface FloatSize {
  w: number;
  h: number;
}

const sizes = new Map<string, FloatSize>();
const listeners = new Set<() => void>();

function told(): void {
  for (const f of listeners) f();
}

/** Notes what the tab measured in a profile. */
export function noteTab(profile: string, size: FloatSize): void {
  if (!(size.w > 0 || size.h > 0)) return;
  const old = sizes.get(profile);
  if (old?.w === size.w && old.h === size.h) return;
  sizes.set(profile, { w: size.w, h: size.h });
  told();
}

/** Half of what a finger needs, CSS pixels: how far from the stage's end the hidden bars' sign is, as in the bar, where
 *  nothing of the phone is in the way. */
export const TAB_AXIS = 22;

/** What a finger has of the hidden bars' tab where the phone leaves it, CSS pixels: in a corner of the page's foot, or at
 *  its side (`rail`), past the glass's round corner. `axis`: how far from the stage's end the sign is. */
export const tabReach = (rail: "left" | "right" | null, axis = TAB_AXIS): FloatSize => ({
  w: rail === null ? 44 : axis + TAB_AXIS,
  h: rail === null ? 44 : 51,
});

/** How far from the stage's end the tab's sign is, a finger's breadth about it free of the phone's keys and displays;
 *  null where they leave the tab no more than is drawn of it. */
let tabAxis: number | null = null;

/** Notes it, from the stage as it is laid out. */
export function noteTabAxis(axis: number | null): void {
  if (tabAxis === axis) return;
  tabAxis = axis;
  told();
}

/** The same, kept current. */
export function useTabAxis(): number | null {
  return useSyncExternalStore(
    subscribe,
    () => tabAxis,
    () => tabAxis,
  );
}

/** The tab along the foot of a page on its side, at its left end, CSS pixels: how long it is there, its sign in the middle
 *  of that, and how deep at the least. It is as deep as what the glass keeps free there for its own line, so it takes
 *  nothing of the phone's. */
export const FOOT_TAB = { w: 82, h: 20 } as const;

/** Whether the tab lies so, not along the page's side: where the phone is larger by it. */
let tabLies = false;

/** Notes it, from the stage as it is laid out. */
export function noteTabLies(lies: boolean): void {
  if (tabLies === lies) return;
  tabLies = lies;
  told();
}

/** The same, kept current. */
export function useTabLies(): boolean {
  return useSyncExternalStore(
    subscribe,
    () => tabLies,
    () => tabLies,
  );
}

/** How deep the hidden bars' tab is at the page's foot, in the theme's steps. */
const DEEP = 6;

/** What the tab measured in a profile; null: not yet drawn. */
export function tabSize(profile: string): FloatSize | null {
  return sizes.get(profile) ?? null;
}

/** Everything measured forgotten (a test's page drawn anew). */
export function forgetTab(): void {
  sizes.clear();
  tabLies = false;
  told();
}

function subscribe(f: () => void): () => void {
  listeners.add(f);
  return () => {
    listeners.delete(f);
  };
}

/** The profile what floats is measured in: the density, the pointer (a finger's controls are larger), and where the bars'
 *  arrow is, at the page's foot or at a side: it lies there and stands here. */
export function useFloatProfile(): string {
  const { density, coarse } = useShellLayout();
  const rail = useRail();
  return `${density}-${coarse ? "coarse" : "fine"}-${rail ?? "foot"}`;
}

let atFoot: FloatSize | null = null;

/** What the tab is at the foot of a phone's window (`BarCorner.module.css`), CSS pixels, for what is laid out as with the
 *  bar hidden before it ever was. Null where the theme's lengths are not known; the same object while they stay. */
export function footTab(): FloatSize | null {
  const [w, h] = [tokenPx("--spacing-target"), DEEP * tokenPx("--spacing")];
  if (!Number.isFinite(w) || !Number.isFinite(h)) return null;
  if (atFoot?.w !== w || atFoot.h !== h) atFoot = { w, h };
  return atFoot;
}

/** The tab as measured in `profile`, kept current. */
export function useTabSize(profile: string): FloatSize | null {
  return useSyncExternalStore(
    subscribe,
    () => tabSize(profile),
    () => tabSize(profile),
  );
}

/** The toasts' lane on an upright phone's window (`floatingSets`' `lane`): one line's height above the bar, two
 *  lines' along the stage's top, the theme's. */
export function toastLaneSizes(): { one: number; two: number } {
  return { one: TOAST_LANE.band, two: TOAST_LANE.two };
}

/** The corner's inset from the stage's edges, CSS pixels: the chrome's (`--chrome-inset`). */
export function chromeInset(): number {
  const v = tokenPx("--chrome-inset");
  return Number.isFinite(v) ? v : 0;
}

/** The page's stage, from an element of the page's. */
const stageOf = (e: Element): Element | null =>
  e.closest("[data-slot=app-frame]")?.querySelector("[data-stage-area]") ?? null;

/** The part of an element that lies over the page's stage: what of it reaches into a safe area is no room of the
 *  phone's. */
export function overStage(e: Element): FloatSize {
  const stage = boxOf(stageOf(e));
  if (!stage) return { w: 0, h: 0 };
  const own = boxOf(e);
  const over = (a: number, b: number, from: number, to: number) => Math.max(0, Math.min(b, to) - Math.max(a, from));
  return {
    w: over(own.left, own.right, stage.left, stage.right),
    h: over(own.top, own.bottom, stage.top, stage.bottom),
  };
}

/** Measures the tab `el` in `profile` while `on`: before the frame is drawn, and again as its size changes, its padding
 *  counted (a safe area that a turning browser gives and takes again is nothing else), or the stage's under it. */
export function useMeasureTab(
  el: RefObject<HTMLElement | null>,
  profile: string,
  on: boolean,
  measure: (e: HTMLElement) => FloatSize,
): void {
  useLayoutEffect(() => {
    const e = el.current;
    if (!on || e === null) return;
    const update = () => {
      noteTab(profile, measure(e));
    };
    update();
    if (typeof ResizeObserver !== "function") return;
    let stage: Element | null = null;
    // another way of showing the phone brings another stage: the one that goes says so by its size
    const follow = () => {
      const now = stageOf(e);
      if (now === stage) return;
      if (stage !== null) watch.unobserve(stage);
      if (now !== null) watch.observe(now);
      stage = now;
    };
    const watch = new ResizeObserver(() => {
      follow();
      update();
    });
    // from the next frame: the tab may be drawn anew within the delivery of the stage's size, and what is watched first
    // there is told of too late, the browser's "ResizeObserver loop" error
    const soon = requestAnimationFrame(() => {
      watch.observe(e, { box: "border-box" });
      follow();
    });
    return () => {
      cancelAnimationFrame(soon);
      watch.disconnect();
    };
  }, [el, profile, on, measure]);
}

/** A length at each edge of a box, CSS pixels. */
export interface Edges {
  top: number;
  right: number;
  bottom: number;
  left: number;
}

/** What the drawn phone keeps from a bar or the menu beside the stage at Fit, CSS pixels. */
export const STAGE_CLEAR = 16;

/** The least that a phone sized to its stage keeps from each edge and from a bar at Fit, in every window, CSS pixels:
 *  at a crisp scale the room left over does this, between two there is none. */
export const LEAST_CLEAR = 12;

/** The same of one that stands upright in a stage with room to spare, CSS pixels: 24, at most a 25th of its height. */
export function betweenClear(height: number): number {
  return Math.max(LEAST_CLEAR, Math.min(24, height / 25));
}

/** What the drawn phone keeps from the stage's edges at Fit (`../../model/skin/scene.ts`'s `FitRoom`): from 1024 px
 *  windows (the menu docked) on the desktop's and the tablet's shells, `STAGE_CLEAR` from the top bar, the status
 *  bar and the menu at the stage's start; nothing in full screen, on a narrower window, or at the window's
 *  own edge. */
export function stageKeep(shell: Shell, menu: MenuMode, immersive: boolean): Edges {
  const c = shell !== "phone" && menu === "dock" && !immersive ? STAGE_CLEAR : 0;
  return { top: c, right: 0, bottom: c, left: c };
}

/** Edges with at least `px` kept from each. */
export function keepAtLeast(e: Edges, px: number): Edges {
  return {
    top: Math.max(e.top, px),
    right: Math.max(e.right, px),
    bottom: Math.max(e.bottom, px),
    left: Math.max(e.left, px),
  };
}

/** `stageKeep` for the page's shell. */
export function useStageKeep(immersive = false): Edges {
  const { shell, menu } = useShellLayout();
  return useMemo(() => stageKeep(shell, menu, immersive), [shell, menu, immersive]);
}
