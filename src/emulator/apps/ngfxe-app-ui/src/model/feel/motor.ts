// SPDX-License-Identifier: MPL-2.0
// The running phone's vibra motor as the page shows it: on or off now, each change told to its listeners (the phone's
// look, written to the page directly, never a render). One for the page's life, set by the store from the status
// (`../../store/feel.ts`'s `followMotor`).

/** The vibra motor: whether it runs now, its changes told. */
export class VibraMotor {
  on = false;
  private listeners = new Set<(on: boolean) => void>();

  /** The motor running or not from now: told to every listener on a change. */
  set(on: boolean): void {
    if (on === this.on) return;
    this.on = on;
    for (const f of this.listeners) f(on);
  }

  /** Tells `f` of each change from now on; returns its end. */
  listen(f: (on: boolean) => void): () => void {
    this.listeners.add(f);
    return () => {
      this.listeners.delete(f);
    };
  }
}
