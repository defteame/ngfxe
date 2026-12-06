// SPDX-License-Identifier: MPL-2.0
// What the checklist asks of the canvas: a placed row's ⋯ asks it to bring the row's shapes into view
// (*Zoom to*, as Shift+2 does) or to take them out as Delete does (*Remove outline*: their partners too in mirror
// mode, one step, said); a row pressed, to bring its shapes, selected already, into sight where they are out of it, at
// the zoom they are seen at (*show*). The canvas answers each ask once (`./Canvas.tsx`). One a session, kept beside it.

import { createStore, type StoreApi } from "zustand/vanilla";

import type { ShapeRef } from "../../model/skin-edit/document";
import type { Session } from "./session";

/** An ask: what, of which shapes, and its count (each ask a new one, the same twice too). */
export interface RowAsk {
  readonly kind: "frame" | "remove" | "show";
  readonly refs: readonly ShapeRef[];
  readonly n: number;
}

const asks = new WeakMap<Session, StoreApi<{ ask: RowAsk | null }>>();

/** The asks of the session `s` (made the first time they are asked for). */
export function rowAsksOf(s: Session): StoreApi<{ ask: RowAsk | null }> {
  let v = asks.get(s);
  if (v === undefined) {
    v = createStore<{ ask: RowAsk | null }>(() => ({ ask: null }));
    asks.set(s, v);
  }
  return v;
}

/** Asks the canvas of the session `s` to bring the shapes `refs` into view, or into sight, or to take them out. */
export function askCanvas(s: Session, kind: RowAsk["kind"], refs: readonly ShapeRef[]): void {
  const store = rowAsksOf(s);
  store.setState({ ask: { kind, refs, n: (store.getState().ask?.n ?? 0) + 1 } });
}
