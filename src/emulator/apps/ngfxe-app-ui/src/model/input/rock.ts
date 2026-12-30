// SPDX-License-Identifier: MPL-2.0
// A phone's navigation key rocked by one finger, as a thumb rocks a joystick: the finger comes down on it and, without
// lifting, moves to a direction, on to the next, back to the middle. `Rock` turns one pointer's path into the key it
// holds; where the finger came down is `../skin/nav.ts`'s, the events `../../features/phone/PhoneUi.tsx`'s.
//
// - The distances are the finger's own, in CSS pixels, however small the phone is drawn. They are measured from the
//   rest point: where the finger came down or, where it came down on a direction (which it then pushes already),
//   `GO_PX` behind that, so that moving back first lets go and only then presses the other side.
// - `GO_PX` from the rest point a direction is held; within `BACK_PX` nothing is. Another direction takes over
//   `TURN_DEG` past the diagonal. Between the two distances, and beside a diagonal, all stays as it is, so a finger that
//   trembles there changes nothing. One direction at a time: these keys have no diagonals.
// - Until the finger has moved `GO_PX` it is where it came down, and a lift is a tap. A direction it came down on is
//   held at once. The middle can't be, or every rock would begin with a press of it: a tap presses it as the finger
//   lifts, a finger that stays still holds it after `MIDDLE_HOLD_MS`.
// - Once the finger has rocked, resting presses nothing, and neither does lifting from the rest point.
// - A change lets the old key go before it presses the new one.

import { HOLD_AFTER_MS, PAGE_CLOCK, SLOP_PX, type Clock } from "@ngfxe/ui-kit/tap";

/** A direction of the navigation key, by its key's name. */
export type Direction = "up" | "down" | "left" | "right";

/** How far from the rest point a finger holds a direction, CSS pixels: 2 mm on an iPhone, just past what a tap may
 *  wander. */
export const GO_PX = SLOP_PX + 2;
/** How close to the rest point it lets go, CSS pixels. */
export const BACK_PX = 7;
/** How far past the diagonal another direction takes over from the one held, degrees. */
export const TURN_DEG = 10;
/** How long a finger stays still on the middle key before it is held, milliseconds: as long as Android's long press. A
 *  thumb often rests before it rocks, and a press it didn't mean opens something. */
export const MIDDLE_HOLD_MS = 400;
/** How long a finger stays still beside a small stick's middle before the direction there is held, milliseconds: a
 *  direction pressed by mistake costs a step in a list, and one meant must not feel late. */
export const BESIDE_HOLD_MS = HOLD_AFTER_MS;
/** How far a finger that stays still may move, CSS pixels: one that goes further waits anew. */
export const STILL_PX = 4;

/** The keys of a navigation key's directions, by their index in the face. */
export type DirectionKeys = Readonly<Record<Direction, number>>;

/** Where a pointer came down on the navigation key. */
export interface RockStart {
  readonly x: number;
  readonly y: number;
  /** The key there (a direction's or the middle's), or null: the middle of a key that has none there. */
  readonly key: number | null;
  /** How long the pointer stays still before `key` is held, milliseconds; 0: held at once. */
  readonly wait: number;
}

/** What a rock does with the phone's keys. */
export interface RockActions {
  /** Hold `key`; none is held then. */
  hold(key: number): void;
  /** Let go of the key held. */
  release(): void;
  /** Press `key` and let go. */
  tap(key: number): void;
}

/** The axis of each direction, y downwards as on a page. */
const AXES: Readonly<Record<Direction, readonly [number, number]>> = {
  up: [0, -1],
  down: [0, 1],
  left: [-1, 0],
  right: [1, 0],
};

/** The slope at which another direction takes over from the one held. */
const TURN = Math.tan(((45 + TURN_DEG) * Math.PI) / 180);

/** The direction whose key is `key`, or null (the middle's, none). */
function directionOf(keys: DirectionKeys, key: number | null): Direction | null {
  for (const d of ["up", "down", "left", "right"] as const) if (keys[d] === key) return d;
  return null;
}

/** The direction a finger `x`, `y` from the rest point holds, where it held `now`: null for none. */
export function directionAt(x: number, y: number, now: Direction | null): Direction | null {
  const far = Math.hypot(x, y);
  if (now !== null && far >= BACK_PX) {
    const [ax, ay] = AXES[now];
    const along = x * ax + y * ay;
    const across = Math.abs(x * ay - y * ax);
    if (along > 0 && across <= along * TURN) return now;
  }
  if (far < GO_PX) return null;
  if (Math.abs(x) > Math.abs(y)) return x > 0 ? "right" : "left";
  return y > 0 ? "down" : "up";
}

/** One pointer on the navigation key, from its down to its up or its loss. */
export class Rock {
  /** The browser scrolls nothing with this finger. */
  readonly scrolls = false;
  readonly #keys: DirectionKeys;
  readonly #start: RockStart;
  readonly #on: RockActions;
  readonly #clock: Clock;
  /** The rest point. */
  readonly #rest: readonly [number, number];
  /** The direction the finger pushes to, and whether a key is held. */
  #at: Direction | null;
  #holds = false;
  /** The finger has left where it came down. */
  #rocked = false;
  #over = false;
  /** The wait for a still finger, and where it began. */
  #wait: unknown = null;
  #still: readonly [number, number];

  constructor(keys: DirectionKeys, start: RockStart, on: RockActions, clock: Clock = PAGE_CLOCK) {
    this.#keys = keys;
    this.#start = start;
    this.#on = on;
    this.#clock = clock;
    this.#still = [start.x, start.y];
    const pushed = start.wait === 0 ? directionOf(keys, start.key) : null;
    const [ax, ay] = pushed === null ? [0, 0] : AXES[pushed];
    this.#rest = [start.x - ax * GO_PX, start.y - ay * GO_PX];
    this.#at = directionOf(keys, start.key);
    if (start.key === null) return;
    if (start.wait === 0) this.#hold(start.key);
    else this.#listen(start.key);
  }

  /** The pointer moved. */
  move(x: number, y: number): void {
    if (this.#over) return;
    const { x: sx, y: sy, key } = this.#start;
    if (!this.#rocked) {
      if (Math.hypot(x - sx, y - sy) < GO_PX) {
        if (this.#wait !== null && key !== null && Math.hypot(x - this.#still[0], y - this.#still[1]) > STILL_PX) {
          this.#still = [x, y];
          this.#listen(key);
        }
        return;
      }
      this.#rocked = true;
      this.#stopWait();
      // a direction it only waited for was never pushed
      if (!this.#holds) this.#at = null;
    }
    const [rx, ry] = this.#rest;
    const next = directionAt(x - rx, y - ry, this.#at);
    if (next === this.#at) return;
    this.#release();
    this.#at = next;
    if (next !== null) this.#hold(this.#keys[next]);
  }

  /** The pointer lifted: a tap where it never left its place nor held a key. */
  up(x: number, y: number): void {
    if (this.#over) return;
    // a flick whose last move the browser gave with the lift
    if (!this.#rocked) this.move(x, y);
    const tap = this.#rocked || this.#holds ? null : this.#start.key;
    this.cancel();
    if (tap !== null) this.#on.tap(tap);
  }

  /** The pointer was lost, or the phone is no longer there for it: all let go, whatever it does next. */
  cancel(): void {
    if (this.#over) return;
    this.#over = true;
    this.#stopWait();
    this.#release();
  }

  #hold(key: number): void {
    this.#holds = true;
    this.#on.hold(key);
  }

  #release(): void {
    if (!this.#holds) return;
    this.#holds = false;
    this.#on.release();
  }

  /** Waits from now for a finger that stays still. */
  #listen(key: number): void {
    this.#stopWait();
    this.#wait = this.#clock.set(() => {
      this.#wait = null;
      this.#hold(key);
    }, this.#start.wait);
  }

  #stopWait(): void {
    if (this.#wait !== null) this.#clock.clear(this.#wait);
    this.#wait = null;
  }
}
