// SPDX-License-Identifier: MPL-2.0
// What the page keeps of its own recent doings for a diagnosis, passively: short rings of records, each with the page's
// clock (`performance.now()`, whole ms). An imported skin's pictures asked of the core and what came of each
// (`../../core/wasm.ts`), the phone's picture loaded or given up (`../../features/phone/face/PhotoPhone.tsx`), the
// notices shown and how each Save of a phone's options ended (`../../store/store.ts`). Only the test drivers' hook
// reads them (`window.__ngfxe.state()`'s `diag`, `../../app/page.ts`): no store state, no render.

/** A ring of the last `size` records: the oldest let go as a new one comes. */
export interface Ring<T> {
  /** Keeps `e` (the record itself, so a caller may complete it later) and gives it back. */
  push(e: T): T;
  /** The records kept, oldest first. */
  list(): T[];
  /** Every record let go (a test's page anew). */
  clear(): void;
}

export function ring<T>(size: number): Ring<T> {
  const kept: T[] = [];
  return {
    push(e) {
      kept.push(e);
      if (kept.length > size) kept.shift();
      return e;
    },
    list: () => [...kept],
    clear() {
      kept.length = 0;
    },
  };
}

/** The page's clock, whole milliseconds. */
export function diagNow(): number {
  return Math.round(performance.now());
}

/** An imported skin's picture asked of the core: the package and the file, when (`at`), what came of it (still awaited,
 *  the picture's bytes, refused in the core's words, or no answer by its deadline) and after how long (`ms`). */
export interface SkinAsk {
  package: string;
  file: string;
  at: number;
  outcome: "pending" | "blob" | "refused" | "no answer";
  ms?: number;
  bytes?: number;
  words?: string;
}

/** The phone's picture: a view's picture loaded, an error loading it, or the picture given up (to Generic, or the view
 *  not shown), and when. */
export interface PhotoEvent {
  at: number;
  view: string;
  event: "load" | "error" | "gave up";
}

/** A notice shown: its words, whether an error, and when. */
export interface NoticeSeen {
  at: number;
  text: string;
  error: boolean;
}

/** A Save of a phone's options ended (`../../model/options/saved.ts`): the phone, how, and when. */
export interface SaveSeen {
  at: number;
  key: string;
  how: "kept" | "failed" | "elsewhere" | "last" | "gone";
}

/** The page's rings. */
export const diag = {
  skinAsks: ring<SkinAsk>(16),
  photo: ring<PhotoEvent>(16),
  notices: ring<NoticeSeen>(16),
  saves: ring<SaveSeen>(16),
};
