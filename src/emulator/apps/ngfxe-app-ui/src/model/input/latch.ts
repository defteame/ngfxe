// SPDX-License-Identifier: MPL-2.0
// Keys held for the next one: a phone's Shift, Ctrl and Chr do nothing by themselves but with another key, and a hand
// that has the phone in it has no second finger for them, nor a mouse a second pointer. A tap on one keeps it down, a
// second tap lets it go; the next other key lets it go as it comes up, be it one of a computer's keyboard, Shift staying
// through the arrow keys, which choose text with it. Held while another key is pressed, it is an ordinary key.

import type { Core } from "../../core/types";

/** Where keys go: a core's keys and commands. */
export type Hands = Pick<Core, "pressKey" | "command">;

/** Longer than this, ms, a key was held, not tapped. */
const TAP = 500;

/** Which keys are kept: `hold`, every one; `through`, for each of them the keys that do not let it go. */
export interface LatchKeys {
  readonly hold: ReadonlySet<number>;
  readonly through: (held: number, key: number) => boolean;
}

/** `hands` with the keys of `keys` kept down after a tap; `tell` is told the keys kept, `pressed` every other key as it
 *  goes down. */
export class Latch implements Hands {
  readonly #hands: Hands;
  readonly #keys: LatchKeys;
  readonly #tell: (kept: ReadonlySet<number>) => void;
  readonly #pressed: (key: number) => void;
  /** Those kept, and those under a finger: when it came, and whether another key was pressed meanwhile. */
  readonly #kept = new Set<number>();
  readonly #under = new Map<number, { at: number; used: boolean; was: boolean }>();
  /** The other keys that are down. */
  readonly #others = new Set<number>();

  constructor(
    hands: Hands,
    keys: LatchKeys,
    tell: (kept: ReadonlySet<number>) => void,
    pressed: (key: number) => void = () => undefined,
  ) {
    this.#hands = hands;
    this.#keys = keys;
    this.#tell = tell;
    this.#pressed = pressed;
  }

  readonly command: Hands["command"] = (...given) => this.#hands.command(...given);

  readonly pressKey = (key: number, down: boolean): void => {
    if (this.#keys.hold.has(key)) {
      this.#held(key, down);
      return;
    }
    if (down) {
      this.#others.add(key);
      this.#pressed(key);
      for (const u of this.#under.values()) u.used = true;
    } else this.#others.delete(key);
    this.#hands.pressKey(key, down);
    if (!down && this.#others.size === 0) this.other(key);
  };

  /** Another key was pressed, here or on a computer's keyboard (`key`: one like it on the phone; null: none is): it
   *  lets the kept ones go. */
  other(key: number | null): void {
    this.#free([...this.#kept].filter((k) => !this.#under.has(k) && !(key !== null && this.#keys.through(k, key))));
  }

  #held(key: number, down: boolean): void {
    if (down) {
      const was = this.#kept.has(key);
      this.#under.set(key, { at: performance.now(), used: this.#others.size > 0, was });
      if (!was) this.#hands.pressKey(key, true);
      return;
    }
    const u = this.#under.get(key);
    this.#under.delete(key);
    const keep = u !== undefined && !u.used && !u.was && performance.now() - u.at < TAP;
    if (keep) {
      this.#kept.add(key);
      this.#say();
      return;
    }
    this.#kept.delete(key);
    this.#hands.pressKey(key, false);
    this.#say();
  }

  #free(keys: readonly number[]): void {
    if (keys.length === 0) return;
    for (const k of keys) {
      this.#kept.delete(k);
      this.#hands.pressKey(k, false);
    }
    this.#say();
  }

  #say(): void {
    this.#tell(new Set(this.#kept));
  }

  /** Lets go of every kept key: the page is left, or the keys are. */
  end(): void {
    this.#free([...this.#kept]);
  }
}
