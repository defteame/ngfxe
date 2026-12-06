// SPDX-License-Identifier: MPL-2.0
// A typed event emitter: listeners by event name, each called with its event; `on` returns the function that removes
// the listener. A listener that throws is reported and does not stop the others. Both cores keep their listeners in
// one, and the index exports it for an app's own core (the web app's demo core).

/** Listeners for the events of a map `M` (event name → event). */
export class Emitter<M extends object> {
  private readonly listeners = new Map<keyof M, Set<(e: never) => void>>();

  /** Calls `cb` with every event named `type` from now on; returns its removal. */
  on<K extends keyof M>(type: K, cb: (e: M[K]) => void): () => void {
    let set = this.listeners.get(type);
    if (!set) {
      set = new Set();
      this.listeners.set(type, set);
    }
    const f = cb as (e: never) => void;
    set.add(f);
    return () => {
      set.delete(f);
    };
  }

  /** Calls every listener of `type` with `e`, in the order they were added. */
  emit<K extends keyof M>(type: K, e: M[K]): void {
    const set = this.listeners.get(type);
    if (!set) {
      return;
    }
    for (const cb of [...set]) {
      try {
        (cb as (e: M[K]) => void)(e);
      } catch (err) {
        console.error(`@ngfxe/core: a listener of "${String(type)}" threw`, err);
      }
    }
  }

  /** Removes every listener. */
  clear(): void {
    this.listeners.clear();
  }
}
