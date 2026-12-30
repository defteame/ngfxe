// SPDX-License-Identifier: MPL-2.0
// A finger on a word of the phone's display that is a key (`../skin/closeUp.ts`'s `wordKeys`). It may be the first of two
// that change the display's size, or begin to move a display larger than its frame, and neither is a press: the word is
// pressed only once the finger has rested on it for `HOLD_AFTER_MS`, or as it lifts before that from where it came down.

import { HOLD_AFTER_MS, PAGE_CLOCK, SLOP_PX, type Clock } from "@ngfxe/ui-kit/tap";

import type { RockActions } from "./rock";

export class WordPress {
  /** The browser may scroll with this finger. */
  readonly scrolls = true;
  readonly #key: number;
  readonly #from: { readonly x: number; readonly y: number };
  readonly #on: RockActions;
  readonly #clock: Clock;
  #wait: unknown;
  #state: "waits" | "holds" | "over" = "waits";

  constructor(key: number, from: { x: number; y: number }, on: RockActions, clock: Clock = PAGE_CLOCK) {
    this.#key = key;
    this.#from = from;
    this.#on = on;
    this.#clock = clock;
    this.#wait = clock.set(() => {
      this.#state = "holds";
      on.hold(key);
    }, HOLD_AFTER_MS);
  }

  /** The finger moved: one that goes away before the word is pressed presses nothing. */
  move(x: number, y: number): void {
    if (this.#state === "waits" && this.#gone(x, y)) this.cancel();
  }

  /** The finger lifted: a tap where the word was not pressed yet. */
  up(x: number, y: number): void {
    const tap = this.#state === "waits" && !this.#gone(x, y);
    this.cancel();
    if (tap) this.#on.tap(this.#key);
  }

  /** The finger was lost, or is one of two. */
  cancel(): void {
    const was = this.#state;
    this.#state = "over";
    this.#clock.clear(this.#wait);
    if (was === "holds") this.#on.release();
  }

  #gone(x: number, y: number): boolean {
    return Math.hypot(x - this.#from.x, y - this.#from.y) > SLOP_PX;
  }
}
