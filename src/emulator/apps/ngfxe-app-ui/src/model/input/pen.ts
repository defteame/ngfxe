// SPDX-License-Identifier: MPL-2.0
// The pen: a finger or the mouse on a display that takes touch (`FaceDisplay.touch`), told to the core in the display's
// own pixels (`PhoneCommand`'s `touch`). The film over such a display feels one place at a time, so the first pointer
// on it is the pen until it lifts, and others there do nothing. A pen that leaves the display goes on along its edge.
// Its moves go out as they come: how often the phone hears of them is the core's rule (`ngfxe_app_model::pen`), and a
// wait for the page's frame would only make a stroke late. It lifts where it is.
//
// A finger is no pen's tip: as it presses and lifts, the place a browser gives it wanders, by about a millimetre. So a
// finger's first small moves are not told (`STILL`): a tap lifts where it came down, and a stroke, once it is one, goes
// on from there to where the finger is. The way between, a millimetre at most, is left out: on a machine slower than the
// real one its places would keep the later ones waiting, and the curve after it would be cut. A finger can also aim
// first (`./aim.ts`). The mouse and a real pen do neither. The events are `../../features/phone/PhoneUi.tsx`'s.
//
// Two fingers are no pen: they change the size the phone or its display is shown at. The second comes down a moment
// after the first, so the pen of a finger goes down for the phone only `SECOND_MS` later, or as the finger moves on or
// lifts before. Lifted meanwhile (`lift`), it was never down. A stroke the phone has begins no less well: it ends there.

import { PAGE_CLOCK, type Clock } from "@ngfxe/ui-kit/tap";

import type { FaceDisplay } from "../../core/types";
import { contains, PHONE, type Scene, type ScreenPlace } from "../skin/scene";
import { Aim, apart, PRESS_AFTER_MS, type Moment } from "./aim";

/** A place on one of the phone's displays, in its own pixels. */
export interface PenPlace {
  readonly display: number;
  readonly x: number;
  readonly y: number;
}

/** The pixel of a display of `w` x `h` under a point of the scene that has it at `screen`: the nearest one to be seen
 *  where the point is beside it. */
export function pixelAt(screen: ScreenPlace, size: Pick<FaceDisplay, "w" | "h">, x: number, y: number): PenPlace {
  const { box, whole = box } = screen;
  const across = (Math.min(Math.max(x, box.x), box.x + box.w) - whole.x) / whole.w;
  const down = (Math.min(Math.max(y, box.y), box.y + box.h) - whole.y) / whole.h;
  // the picture lies turned clockwise in its box: back to its own directions
  const [u, v] =
    screen.rotate === 90
      ? [down, 1 - across]
      : screen.rotate === 180
        ? [1 - across, 1 - down]
        : screen.rotate === 270
          ? [1 - down, across]
          : [across, down];
  const kept = (share: number, n: number) => Math.min(n - 1, Math.max(0, Math.floor(share * n)));
  return { display: screen.display, x: kept(u, size.w), y: kept(v, size.h) };
}

/** Where a pointer at a point of the scene is on a display that takes touch; null: on none. With `on`, the display the
 *  pen came down on, its place there wherever the point is. */
export function penAt(
  scene: Pick<Scene, "items">,
  displays: readonly FaceDisplay[],
  x: number,
  y: number,
  on?: number,
): PenPlace | null {
  for (const item of scene.items) {
    if (item.device !== PHONE) continue;
    for (const screen of item.screens) {
      const display = displays[screen.display];
      if (display?.touch !== true) continue;
      if (on === undefined ? contains({ rect: screen.box }, x, y) : on === screen.display)
        return pixelAt(screen, display, x, y);
    }
  }
  return null;
}

/** How far from where it came down a finger's place wanders in a tap, CSS pixels (6 are a millimetre on a phone's
 *  screen), and for how long its moves are not told at most. */
export const STILL = { px: 6, ms: 120 } as const;

/** How long after a finger a second one may come down for the two never to be a pen, ms. Every touch a finger makes comes
 *  this much later, so it is short: of a second finger that comes later still, the first has made a tap where it was. */
export const SECOND_MS = 40;

/** A finger that aims, as the glass over it shows it: the pen's place, down there or not yet, and the finger's. */
export interface Tip {
  readonly at: PenPlace;
  readonly down: boolean;
  readonly finger: Moment;
}

const wandered = (from: Moment, to: Moment) => apart(from, to) <= STILL.px;

/** The pen of one phone view: which pointer it is, and where. */
export class Pen {
  readonly #tell: (at: PenPlace, down: boolean) => void;
  #pointer: number | null = null;
  /** Where the phone has it. */
  #at: PenPlace | null = null;
  /** While a finger's moves are not told: where it came down. */
  #still: Moment | null = null;
  /** While the phone has not been told that a finger is down: the wait for a second one. */
  #second: unknown = null;
  #finger = false;
  /** A finger that aims, until the pen presses. */
  #aim: Aim<PenPlace> | null = null;
  #press: unknown = null;
  #pressed: () => void = () => undefined;
  #tip: Tip | null = null;
  readonly #seen = new Set<() => void>();
  readonly #clock: Clock;

  /** `tell`: the pen is down at a place, or lifted from it. */
  constructor(tell: (at: PenPlace, down: boolean) => void, clock: Clock = PAGE_CLOCK) {
    this.#tell = tell;
    this.#clock = clock;
  }

  /** The display the pen is on; null: it is lifted. */
  get display(): number | null {
    return (this.#tip?.at ?? this.#at)?.display ?? null;
  }

  /** The finger that aims, until it lifts; else null. */
  readonly tip = (): Tip | null => this.#tip;

  /** Calls `f` at each change of `tip`; returns its removal. */
  readonly onTip = (f: () => void): (() => void) => {
    this.#seen.add(f);
    return () => {
      this.#seen.delete(f);
    };
  };

  /** Whether the pen is a finger, not the mouse or a real pen. */
  get byFinger(): boolean {
    return this.#pointer !== null && this.#finger;
  }

  /** Whether `pointer` is the pen. */
  is(pointer: number): boolean {
    return this.#pointer === pointer;
  }

  /** `pointer` comes down at a place; while another is the pen, nothing. `finger`: where and when, if it is one. */
  put(pointer: number, at: PenPlace, finger: Moment | null = null): void {
    if (this.#pointer !== null && this.#pointer !== pointer) return;
    // its own lift was never seen
    this.lift();
    this.#pointer = pointer;
    this.#at = at;
    this.#still = finger;
    this.#finger = finger !== null;
    if (finger === null) this.#tell(at, true);
    else
      this.#second = this.#clock.set(() => {
        this.#down();
      }, SECOND_MS);
  }

  /** The phone is told that the pen is down where it came down, if it was not yet. */
  #down(): void {
    if (this.#second === null) return;
    this.#clock.clear(this.#second);
    this.#second = null;
    if (this.#at !== null) this.#tell(this.#at, true);
  }

  /** `finger` comes down at a place and aims; while another pointer is the pen, nothing. `pressed`: the pen went down
   *  where it rested. */
  aim(pointer: number, at: PenPlace, finger: Moment, pressed: () => void): void {
    if (this.#pointer !== null && this.#pointer !== pointer) return;
    this.lift();
    this.#pointer = pointer;
    this.#finger = true;
    this.#aim = new Aim(at, finger);
    this.#pressed = pressed;
    this.#rests();
    this.#shows({ at, down: false, finger });
  }

  /** The pen has moved to a place. */
  move(at: PenPlace, now: Moment): void {
    if (this.#tip !== null) this.#shows({ at, down: this.#tip.down, finger: now });
    if (this.#aim !== null) {
      if (this.#aim.move(at, now)) this.#rests();
      return;
    }
    const from = this.#still;
    if (from !== null && wandered(from, now) && now.ms - from.ms < STILL.ms) return;
    this.#still = null;
    this.#down();
    this.#go(at);
  }

  /** The pen lifts at a place; a finger that has only wandered, where it came down. */
  up(at: PenPlace, now: Moment): void {
    if (this.#aim !== null) {
      this.#at = this.#aim.meant(at, now);
      this.#tell(this.#at, true);
      this.lift();
      return;
    }
    if (this.#still === null || !wandered(this.#still, now)) this.move(at, now);
    this.#down();
    this.lift();
  }

  #go(at: PenPlace): void {
    const was = this.#at;
    if (was === null || (was.x === at.x && was.y === at.y)) return;
    this.#at = at;
    this.#tell(at, true);
  }

  /** The pen presses where the finger that aims rests from now on. */
  #rests(): void {
    if (this.#press !== null) this.#clock.clear(this.#press);
    this.#press = this.#clock.set(() => {
      this.#press = null;
      const tip = this.#tip;
      if (tip === null) return;
      this.#aim = null;
      this.#at = tip.at;
      this.#tell(tip.at, true);
      this.#shows({ ...tip, down: true });
      this.#pressed();
    }, PRESS_AFTER_MS);
  }

  #shows(tip: Tip | null): void {
    if (this.#tip === tip) return;
    this.#tip = tip;
    for (const f of [...this.#seen]) f();
  }

  /** The pen lifts, where the phone has it; a finger that only aimed, or that the phone was not told of, was never
   *  down. */
  lift(): void {
    const at = this.#second === null ? this.#at : null;
    if (this.#second !== null) this.#clock.clear(this.#second);
    this.#second = null;
    this.#pointer = null;
    this.#at = null;
    this.#still = null;
    this.#aim = null;
    if (this.#press !== null) this.#clock.clear(this.#press);
    this.#press = null;
    this.#shows(null);
    if (at !== null) this.#tell(at, false);
  }
}
