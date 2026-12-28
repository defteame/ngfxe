// SPDX-License-Identifier: MPL-2.0
// The bands a toast may stand in, as the bars reserve them (the kit's lane, `@ngfxe/ui-kit/components/sonner`'s
// `ToastRoom`): each bar says where its band is (the desktop's top bar between its leading and trailing controls, a
// status bar along its row, the phone's bar along its meters), and the stage reads what is reserved, never another
// part's elements. A band is asked where it stands now, or where it stands when back (`rest`: the immersive view's
// bars).

import { createContext, useContext, useLayoutEffect, useRef, useSyncExternalStore } from "react";

import type { ToastBox } from "@ngfxe/ui-kit/components/sonner";
import { boxOf, frameNow } from "@ngfxe/ui-kit/frame";

/** Where a band is: over the stage (a top bar) or under it (a bottom bar). */
export type BandAt = "top" | "bottom";

/** A band's box now, or where its bar stands when back (`rest`); null: no room for a toast there. */
export type Band = (rest: boolean) => ToastBox | null;

export interface Bands {
  /** The band reserved at `at` (null: none). */
  at(at: BandAt): Band | null;
  /** Reserves a band at `at`; returns its release. */
  reserve(at: BandAt, band: Band): () => void;
  /** Tells `f` when a band is reserved or released; returns its removal. */
  subscribe: (f: () => void) => () => void;
  /** How many times the bands changed (what a reader follows). */
  version: () => number;
}

export function makeBands(): Bands {
  const held = new Map<BandAt, Band>();
  const listeners = new Set<() => void>();
  let n = 0;
  const changed = () => {
    n++;
    for (const f of listeners) f();
  };
  return {
    at: (at) => held.get(at) ?? null,
    reserve(at, band) {
      held.set(at, band);
      changed();
      return () => {
        if (held.get(at) !== band) return;
        held.delete(at);
        changed();
      };
    },
    subscribe: (f) => {
      listeners.add(f);
      return () => {
        listeners.delete(f);
      };
    },
    version: () => n,
  };
}

const NONE = () => () => undefined;

/** The bands' version, kept current (a reader lays out again as a band comes or goes). */
export function useBandsVersion(bands: Bands | null): number {
  return useSyncExternalStore(
    bands?.subscribe ?? NONE,
    () => bands?.version() ?? 0,
    () => 0,
  );
}

export const BandsContext = createContext<Bands | null>(null);

/** Reserves the band `band` gives at `at` while the calling part is drawn (its latest `band` asked). */
export function useToastBand(at: BandAt, band: Band): void {
  const bands = useContext(BandsContext);
  const latest = useRef(band);
  useLayoutEffect(() => {
    latest.current = band;
  });
  useLayoutEffect(() => {
    if (bands === null) return;
    return bands.reserve(at, (rest) => latest.current(rest));
  }, [bands, at]);
}

/** An element's box as the toasts take it; null where it is not laid out. */
export function bandOf(e: Element | null | undefined): ToastBox | null {
  const r = boxOf(e);
  return r && r.width > 0 && r.height > 0 ? { left: r.left, top: r.top, width: r.width, height: r.height } : null;
}

/** A bar's band along `band` (an element in the bar's row `row`): across, `band`'s place; down, the row's, whether the
 *  bar's face shows or has slid away. Where the bar stands when back (`rest`: slid off the window's foot), its place at
 *  the foot of the holder's positioned parent. */
export function rowBand(band: HTMLElement | null, row: HTMLElement | null, rest: boolean): ToastBox | null {
  if (!band || band.offsetHeight === 0) return null;
  const b = bandOf(band);
  if (!rest) {
    const r = boxOf(row);
    return b && r ? { ...b, top: r.top, height: band.offsetHeight } : b;
  }
  const holder = row?.offsetParent instanceof HTMLElement ? row.offsetParent : null;
  const frame = holder?.offsetParent ?? null;
  const foot = boxOf(frame)?.bottom ?? frameNow().height;
  const under = holder ? holder.offsetHeight - band.offsetTop - band.offsetHeight : 0;
  return { left: 0, top: foot - under - band.offsetHeight, width: band.offsetWidth, height: band.offsetHeight };
}
