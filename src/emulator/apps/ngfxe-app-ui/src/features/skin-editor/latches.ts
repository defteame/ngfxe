// SPDX-License-Identifier: MPL-2.0
// The touch latches: under a finger or a pen no key is held, so two switches stand in for the keys a
// gesture reads — **No snap** for Ctrl (⌘) held, which turns snapping off, and **Constrain** for Shift held, which
// constrains a drag (an axis, 15° steps, a square). Each stays on until it is pressed again, and the canvas reads it
// with every pointer's event as if its key were held. One pair a session, kept beside it (not in its document, nor in
// its draft).

import { useStore } from "zustand";
import { createStore, type StoreApi } from "zustand/vanilla";

import { useSessionStore, type Session } from "./session";

/** The latches: snapping held off, a drag constrained. */
export interface Latches {
  readonly noSnap: boolean;
  readonly constrain: boolean;
}

const latches = new WeakMap<Session, StoreApi<Latches>>();

/** The latches of the session `s` (made the first time they are asked for). */
export function latchesOf(s: Session): StoreApi<Latches> {
  let v = latches.get(s);
  if (v === undefined) {
    v = createStore<Latches>(() => ({ noSnap: false, constrain: false }));
    latches.set(s, v);
  }
  return v;
}

/** The session's latches, read in a render. */
export function useLatches<T>(selector: (l: Latches) => T): T {
  return useStore(latchesOf(useSessionStore()), selector);
}
