// SPDX-License-Identifier: MPL-2.0
// The compass's calibration turn: two full circles at about 49° a second (fifteen seconds of the phone's time), back
// where it started. Where the face lists the compass's `turn` setting the machine turns the phone smoothly on its own
// clock (the rate given at the start, 0 at the end, the heading put back) and the progress follows that clock (a phone
// below real time, or paused, turns as slowly); else the page steps the heading every tenth of a second. One turn at a
// time, shared by every control that starts or stops it (the Sensors section, the prompt by the phone). The kept
// heading is where it starts and ends.

import { useSyncExternalStore } from "react";

/** The turn: its rate (tenths of a degree a second), extent (two circles), step period and step. */
export const CALIBRATE_RATE = 490;
export const CALIBRATE_SPAN = 7200;
export const CALIBRATE_TICK_MS = 100;
export const CALIBRATE_STEP = (CALIBRATE_RATE * CALIBRATE_TICK_MS) / 1000;

/** What a turn sends the phone: the heading (tenths of a degree), and where the machine turns it the rate and the clock
 *  its progress follows (guest ms; null: the page's own pace). */
export interface TurnSends {
  heading: (tenths: number) => void;
  turn?: ((rate: number) => void) | undefined;
  clock?: (() => number | null) | undefined;
}

/** A turn under way: its phone, start, progress, what it sends, its timer, and the machine time it began at (null: the
 *  page's pace). */
interface Turn {
  phone: string;
  from: number;
  done: number;
  sends: TurnSends;
  timer: ReturnType<typeof setInterval>;
  since: number | null;
}

let turn: Turn | null = null;
const listeners = new Set<() => void>();

function changed(): void {
  for (const l of listeners) l();
}

/** Stops the turn under way: a machine turn is stopped and the heading put back; the page's own steps are left where
 *  they are. */
export function stopTurn(): void {
  const t = turn;
  if (t === null) return;
  clearInterval(t.timer);
  turn = null;
  if (t.sends.turn) {
    t.sends.turn(0);
    t.sends.heading(t.from);
  }
  changed();
}

/** Turns `phone` from heading `from` (tenths of a degree) through `sends` until the two circles are done or it is
 *  stopped; a turn already under way is stopped first. */
export function startTurn(phone: string, from: number, sends: TurnSends): void {
  stopTurn();
  const timer = setInterval(() => {
    const t = turn;
    if (t === null) return;
    const now = t.sends.clock?.() ?? null;
    const went = now !== null && t.since !== null ? (CALIBRATE_RATE * (now - t.since)) / 1000 : t.done + CALIBRATE_STEP;
    t.done = Math.min(CALIBRATE_SPAN, Math.max(t.done, went));
    if (!t.sends.turn) t.sends.heading(Math.round(t.from + t.done) % 3600);
    if (t.done >= CALIBRATE_SPAN) {
      if (!t.sends.turn) {
        clearInterval(t.timer);
        turn = null;
        changed();
      } else stopTurn();
    } else changed();
  }, CALIBRATE_TICK_MS);
  turn = { phone, from, done: 0, sends, timer, since: sends.turn ? (sends.clock?.() ?? null) : null };
  sends.turn?.(CALIBRATE_RATE);
  changed();
}

/** How far `phone`'s turn has gone, 0 to 1; null where it is not turning. */
export function turnProgress(phone: string): number | null {
  return turn !== null && turn.phone === phone ? turn.done / CALIBRATE_SPAN : null;
}

function subscribe(l: () => void): () => void {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

/** `phone`'s turn progress, kept current. */
export function useTurn(phone: string): number | null {
  return useSyncExternalStore(subscribe, () => turnProgress(phone));
}
