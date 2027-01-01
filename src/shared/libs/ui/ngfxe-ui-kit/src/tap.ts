// SPDX-License-Identifier: MPL-2.0
// A finger's tap told from a scroll: the rule every control in the apps follows on a touch screen. A control acts on a
// finger (a touch or a pen) only once the finger comes up where it went down: a tap. A finger that moves past the slop
// (`SLOP_PX`), or whose gesture the browser takes for a pan or zoom (`pointercancel`), was scrolling, and the control
// does nothing. Mouse and keyboard are unaffected.
//
// Two kinds of control follow it:
//
// - one that acts once (a button, a switch, a menu's title): it acts at the tap's `click`, only where this rule saw a
//   tap too (`FingerTap`). Radix's menu titles, which open on pointer down, open at the tap under a finger
//   (`./components/dropdown-menu.tsx`, `./components/menubar.tsx`);
// - one that holds while pressed (a phone's key in a scrolling list): a finger still on it for `HOLD_AFTER_MS` presses
//   it until the finger lifts or the browser takes the gesture; lifted sooner, a tap; moved first, nothing
//   (`FingerPress`).
//
// A control that must take the finger at once (the phone's keys, the app's drags) is not part of a scrolling area: its
// box has `touch-action: none` and its own handlers.

import { pointOf } from "./frame";

/** How far a finger may move from where it went down and still tap, CSS pixels (Android's touch slop is 8 dp, iOS's
 *  about 10 pt). */
export const SLOP_PX = 10;

/** How long a finger stays still on a control that holds before it presses it, ms (iOS's scroll views delay their
 *  content's touches 150 ms; Android's tap timeout is 100 ms). */
export const HOLD_AFTER_MS = 150;

/** What of a pointer event the rule reads (a React event, a DOM one, a test's). */
export interface PointerLike {
  pointerId: number;
  pointerType: string;
  clientX: number;
  clientY: number;
  button?: number;
}

/** Whether a pointer is a finger's (a touch or a pen: a browser pans with either), not the mouse's. */
export function byFinger(e: { pointerType?: string | undefined }): boolean {
  return e.pointerType === "touch" || e.pointerType === "pen";
}

/** Whether a click is no pointer's: the keyboard's, or a screen reader's. Such a click counts no presses (`detail` 0).
 *  Nor does a finger's in an older Chromium (124, the web view of many an Android device) where its down was captured,
 *  but that one names its pointer. */
export function byNoPointer(e: { detail: number; nativeEvent: Event }): boolean {
  return e.detail === 0 && !(e.nativeEvent as Partial<PointerEvent>).pointerType;
}

interface Down {
  id: number;
  x: number;
  y: number;
}

/** The finger that went down, where `e` is that finger's. */
function mine(d: Down | null, e: PointerLike): Down | null {
  return d?.id === e.pointerId ? d : null;
}

function far(d: Down, e: PointerLike, slop: number): boolean {
  const { x, y } = pointOf(e);
  return Math.hypot(x - d.x, y - d.y) > slop;
}

/**
 * One control's fingers, for a control that acts once: `down`, `move`, `cancel` and `up` follow each finger;
 * `tapped()` says, at the tap's `click`, whether it was a tap (the control acts) or the end of a scroll (ignored). A
 * click with no finger before it (mouse, keyboard) is not this rule's: `fingered()` is false for it.
 */
export class FingerTap {
  #down: Down | null = null;
  #still = false;
  /** The last gesture's end: a finger's tap (true), a finger's scroll (false), none (null: the mouse's, the keyboard's). */
  #ended: boolean | null = null;

  readonly #slop: number;

  constructor(slop = SLOP_PX) {
    this.#slop = slop;
  }

  down(e: PointerLike): void {
    if (!byFinger(e) || (e.button ?? 0) !== 0) {
      this.#down = null;
      this.#ended = null;
      return;
    }
    this.#down = { id: e.pointerId, ...pointOf(e) };
    this.#still = true;
    this.#ended = null;
  }

  move(e: PointerLike): void {
    const d = mine(this.#down, e);
    if (d && far(d, e, this.#slop)) this.#still = false;
  }

  cancel(e: PointerLike): void {
    if (!mine(this.#down, e)) return;
    this.#down = null;
    this.#ended = false;
  }

  up(e: PointerLike): void {
    const d = mine(this.#down, e);
    if (!d) return;
    this.#down = null;
    this.#ended = this.#still && !far(d, e, this.#slop);
  }

  /** Whether the gesture the click ends was a finger's (its down seen). */
  fingered(): boolean {
    return this.#down !== null || this.#ended !== null;
  }

  /** At a click: whether it ends a finger's tap (and forgets the gesture). */
  tapped(): boolean {
    const t = this.#ended === true;
    this.#ended = null;
    return t;
  }
}

/** What a control that holds does with a finger: pressed (held until `release`), or a tap (`tap`: a short press). */
interface PressActions {
  press(): void;
  release(): void;
  tap(): void;
}

/** A timer the rule sets (the page's, or a test's). */
export interface Clock {
  set(f: () => void, ms: number): unknown;
  clear(t: unknown): void;
}

/** The page's timers. */
export const PAGE_CLOCK: Clock = {
  set: (f, ms) => setTimeout(f, ms),
  clear: (t) => {
    clearTimeout(t as ReturnType<typeof setTimeout>);
  },
};

/**
 * One control's finger, for a control that holds while pressed: still for `holdAfter` ms, it presses (`press`) and
 * releases when the finger lifts or is cancelled (`release`); lifted sooner within the slop, a tap (`tap`); moved past
 * the slop or cancelled first, nothing. With `holdAfter` infinite, a tap or nothing (a plug: one press).
 */
export class FingerPress {
  #down: Down | null = null;
  #timer: unknown = null;
  #pressed = false;

  readonly #on: PressActions;
  readonly #holdAfter: number;
  readonly #slop: number;
  readonly #clock: Clock;

  constructor(on: PressActions, holdAfter = HOLD_AFTER_MS, slop = SLOP_PX, clock: Clock = PAGE_CLOCK) {
    this.#on = on;
    this.#holdAfter = holdAfter;
    this.#slop = slop;
    this.#clock = clock;
  }

  /** Whether the finger holds the control now. */
  get pressed(): boolean {
    return this.#pressed;
  }

  #stop(): void {
    if (this.#timer !== null) this.#clock.clear(this.#timer);
    this.#timer = null;
  }

  down(e: PointerLike): void {
    if (!byFinger(e) || (e.button ?? 0) !== 0 || this.#down) return;
    this.#down = { id: e.pointerId, ...pointOf(e) };
    if (Number.isFinite(this.#holdAfter)) {
      this.#timer = this.#clock.set(() => {
        this.#timer = null;
        if (!this.#down) return;
        this.#pressed = true;
        this.#on.press();
      }, this.#holdAfter);
    }
  }

  move(e: PointerLike): void {
    const d = mine(this.#down, e);
    // once pressed, the key stays held wherever the finger goes (as the mouse's does) until it lifts
    if (!d || this.#pressed || !far(d, e, this.#slop)) return;
    this.#stop();
    this.#down = null;
  }

  cancel(e: PointerLike): void {
    if (mine(this.#down, e)) this.#end(false);
  }

  up(e: PointerLike): void {
    const d = mine(this.#down, e);
    if (d) this.#end(!far(d, e, this.#slop));
  }

  #end(near: boolean): void {
    this.#stop();
    this.#down = null;
    if (this.#pressed) {
      this.#pressed = false;
      this.#on.release();
    } else if (near) this.#on.tap();
  }
}
