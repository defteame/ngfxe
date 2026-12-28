// SPDX-License-Identifier: MPL-2.0
// What floats on the running phone's stage, as the shell measured it: a phone's status over its controls on a turned
// window, the immersive view's handle, the phone's bar's tab where the person hid the bar. "As large as fits" keeps
// every key and screen clear of them (`../../model/skin/scene.ts`'s `floatingSets`), whatever size a theme or density
// gives them: they are measured as drawn, never estimated. The page keeps the largest seen of each, per density and
// pointer (`useFloatProfile`), so a part whose words change does not move the phone, and the configuration's quote
// before a phone runs reads what the stage last measured. Beside the stage, from 1024 px windows the drawn phone keeps
// 16 px from the bars and the menu (`stageKeep`).

import { useLayoutEffect, useMemo, useSyncExternalStore, type RefObject } from "react";

import { TOAST_LANE } from "@ngfxe/ui-kit/components/sonner";
import { tokenPx } from "@ngfxe/ui-kit/tokens";

import type { MenuMode, Shell } from "./shell";
import { useShellLayout } from "./ShellProvider";

/** What floats: the turned phone's status over its controls (`aside`: the two as one box; `status` and `controls`:
 *  each alone, as wide as it is), the immersive view's handle, the hidden bar's tab. */
export type Floater = "aside" | "status" | "controls" | "handle" | "tab";

/** A size, CSS pixels. */
export interface FloatSize {
  w: number;
  h: number;
}

const sizes = new Map<string, FloatSize>();
const listeners = new Set<() => void>();
let version = 0;

function told(): void {
  version++;
  for (const f of listeners) f();
}

/** Notes what a floater measured in a profile, keeping the largest seen on each side. */
export function noteFloater(profile: string, name: Floater, size: FloatSize): void {
  if (!(size.w > 0 || size.h > 0)) return;
  const key = `${profile}/${name}`;
  const old = sizes.get(key);
  const next = { w: Math.max(old?.w ?? 0, size.w), h: Math.max(old?.h ?? 0, size.h) };
  if (old?.w === next.w && old.h === next.h) return;
  sizes.set(key, next);
  told();
}

/** What a floater measured in a profile; null: not yet drawn. */
export function floaterSize(profile: string, name: Floater): FloatSize | null {
  return sizes.get(`${profile}/${name}`) ?? null;
}

/** Everything measured forgotten (a test's page drawn anew). */
export function forgetFloaters(): void {
  sizes.clear();
  told();
}

function subscribe(f: () => void): () => void {
  listeners.add(f);
  return () => {
    listeners.delete(f);
  };
}

/** The profile what floats is measured in: the density and the pointer (a finger's controls are larger). */
export function useFloatProfile(): string {
  const { density, coarse } = useShellLayout();
  return `${density}-${coarse ? "coarse" : "fine"}`;
}

/** Everything a profile measured, one record while nothing changes. */
const records = new Map<string, { at: number; floaters: Record<Floater, FloatSize | null> }>();

function recordOf(profile: string): Record<Floater, FloatSize | null> {
  const kept = records.get(profile);
  if (kept?.at === version) return kept.floaters;
  const floaters = {
    aside: floaterSize(profile, "aside"),
    status: floaterSize(profile, "status"),
    controls: floaterSize(profile, "controls"),
    handle: floaterSize(profile, "handle"),
    tab: floaterSize(profile, "tab"),
  };
  records.set(profile, { at: version, floaters });
  return floaters;
}

/** What floats as measured in `profile`, kept current. */
export function useFloaters(profile: string): Record<Floater, FloatSize | null> {
  return useSyncExternalStore(
    subscribe,
    () => recordOf(profile),
    () => recordOf(profile),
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

/** A box's size, as a floater measures it unless it says otherwise. */
export function boxSize(e: HTMLElement): FloatSize {
  return { w: e.offsetWidth, h: e.offsetHeight };
}

/** Measures `el` as the floater `name` in `profile` while `on`: before the frame is drawn, and again as its size
 *  changes (`measure`: its box's size, else what it returns). */
export function useMeasureFloater(
  el: RefObject<HTMLElement | null>,
  profile: string,
  name: Floater,
  on: boolean,
  measure: (e: HTMLElement) => FloatSize = boxSize,
): void {
  useLayoutEffect(() => {
    const e = el.current;
    if (!on || e === null) return;
    const update = () => {
      noteFloater(profile, name, measure(e));
    };
    update();
    if (typeof ResizeObserver !== "function") return;
    const watch = new ResizeObserver(update);
    watch.observe(e);
    for (const c of e.children) watch.observe(c);
    return () => {
      watch.disconnect();
    };
  }, [el, profile, name, on, measure]);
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

/** What a phone held sideways keeps from each edge of the stage at Fit, CSS pixels: as wide as its display, it would
 *  otherwise stand against the window's edges. */
export const SIDEWAYS_CLEAR = 8;

/** What the drawn phone keeps from the stage's edges at Fit (`../../model/skin/scene.ts`'s `FitRoom`): from 1024 px
 *  windows (the menu docked) on the desktop's and the tablet's shells, `STAGE_CLEAR` from the top bar, the status
 *  bar and the menu at the stage's start; nothing in the immersive view, on a narrower window, or at the window's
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
