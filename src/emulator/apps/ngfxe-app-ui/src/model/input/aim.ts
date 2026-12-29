// SPDX-License-Identifier: MPL-2.0
// A finger that aims before it touches ("Precise pen", a person's choice): the phone's display hears nothing of it while
// a glass over the finger (`../../features/phone/Loupe.tsx`) shows what lies under its tip. It slides to the place it
// means and lifts: a tap there. Resting on a place it presses the pen down, and draws or drags from there on. Where the
// places go is `./pen.ts`'s.

import { SLOP_PX } from "@ngfxe/ui-kit/tap";

/** How long a finger rests on a place before the pen presses there, ms: longer than a person stops to look, shorter
 *  than one waits for nothing. */
export const PRESS_AFTER_MS = 400;

/** How far a resting finger's place still wanders, CSS pixels: a millimetre on a phone's screen. */
export const REST_PX = 6;

/** How long before its lift a finger last was where it meant to be, ms: it rolls off its place as it leaves. */
const MEANT_MS = 100;

/** Where a pointer is in the window, CSS pixels, and when, milliseconds. */
export interface Moment {
  readonly x: number;
  readonly y: number;
  readonly ms: number;
}

/** How far apart two moments are, CSS pixels. */
export const apart = (a: Moment, b: Moment): number => Math.hypot(b.x - a.x, b.y - a.y);

/** The way of one finger that aims, `P` the display's places on it. */
export class Aim<P> {
  /** Where it was in the last `MEANT_MS`, the newest last, and the last place before them. */
  #way: { readonly at: P; readonly now: Moment }[];
  /** Where it rests. */
  #rest: Moment;

  constructor(at: P, now: Moment) {
    this.#way = [{ at, now }];
    this.#rest = now;
  }

  /** It goes on. Whether it left the place it rested on: then it rests from now on. */
  move(at: P, now: Moment): boolean {
    this.#way.push({ at, now });
    while ((this.#way[1]?.now.ms ?? Infinity) <= now.ms - MEANT_MS) this.#way.shift();
    if (apart(this.#rest, now) <= REST_PX) return false;
    this.#rest = now;
    return true;
  }

  /** The place it means as it lifts: the one before it rolled off, or the last where it was still on its way. */
  meant(at: P, now: Moment): P {
    this.move(at, now);
    const [before] = this.#way;
    return before !== undefined && apart(before.now, now) <= SLOP_PX ? before.at : at;
  }
}
