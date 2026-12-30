// SPDX-License-Identifier: MPL-2.0
// A status report in two parts: its pulse, what moves with every report while a phone runs (its clock, steps and speed,
// the second core's time, and the level its microphone hears), and the rest, which stands still while the phone is left
// alone. The store keeps them apart (`AppState.pulse` and `PhoneSession.status`), so what is drawn from the phone isn't
// drawn again four times a second. What shows one of the pulse's values asks the store for that value alone. A field
// the status gains later is the rest's, until it is named here.

import type { PhoneStatus } from "../../core/types";

type Moving = Pick<PhoneStatus, "guest_ms" | "steps" | "speed_pct" | "second_core_ms" | "mic_level">;

/** How fast the phone ran over the last seconds. A report's own figure is the last second's alone, and a phone that lost
 *  a moment makes up for it in the next: 80 %, then 120 %. */
export interface Pace {
  /** Percent of real time, the mean of `seen`; 0: none yet. */
  readonly pct: number;
  /** The figures it is taken from, the newest last. */
  readonly seen: readonly number[];
  /** When the newest of them was told, ms; with none yet, from when they count (0: from the first). */
  readonly at: number;
  readonly fast: boolean;
}

export type Pulse = Moving & { pace: Pace };

/** The status without its pulse: what the phone's view is drawn from. */
export type SteadyStatus = Omit<PhoneStatus, keyof Moving>;

/** The pulse before a phone's first report. */
export const NO_PULSE: Pulse = {
  guest_ms: 0,
  steps: 0,
  speed_pct: 0,
  mic_level: 0,
  pace: { pct: 0, seen: [], at: 0, fast: false },
};

/** A figure counts this long after the one before it, ms: about every report, four a second. */
const EVERY_MS = 200;
/** The figures the pace is taken from: some four seconds'. */
const KEPT = 16;
/** After a pause, or once the speed's choice changed, a report's figure is still about the time before it, ms. */
const SETTLE_MS = 1500;

/** The pace after a report that came at `now`, ms. */
export function paceAfter(
  was: Pace,
  { speed_pct, paused, fast }: Pick<PhoneStatus, "speed_pct" | "paused" | "fast">,
  now: number,
): Pace {
  if (paused || (fast !== was.fast && was.at !== 0)) return { pct: 0, seen: [], at: now + SETTLE_MS, fast };
  if (speed_pct === 0 || now < was.at + (was.seen.length === 0 ? 0 : EVERY_MS)) return was;
  const seen = [...was.seen, speed_pct].slice(-KEPT);
  return { pct: Math.round(seen.reduce((sum, pct) => sum + pct, 0) / seen.length), seen, at: now, fast };
}

/** A report's pulse, after the one before it, and its rest. */
export function pulseApart(status: PhoneStatus, before = NO_PULSE, now = performance.now()): [Pulse, SteadyStatus] {
  const { guest_ms, steps, speed_pct, second_core_ms, mic_level, ...steady } = status;
  const pulse: Pulse = { guest_ms, steps, speed_pct, mic_level, pace: paceAfter(before.pace, status, now) };
  if (second_core_ms !== undefined) pulse.second_core_ms = second_core_ms;
  return [pulse, steady];
}

/** Whether two values of a report say the same, their lists and objects to the bottom. */
function same(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  const [x, y] = [a as Record<string, unknown>, b as Record<string, unknown>];
  const keys = Object.keys(x);
  return (
    Array.isArray(a) === Array.isArray(b) &&
    keys.length === Object.keys(y).length &&
    keys.every((k) => k in y && same(x[k], y[k]))
  );
}

/** `now`, or `was` itself where it says the same in every field, so that nothing is drawn again for it. */
export function settled(was: SteadyStatus | undefined, now: SteadyStatus): SteadyStatus {
  return was !== undefined && same(was, now) ? was : now;
}
