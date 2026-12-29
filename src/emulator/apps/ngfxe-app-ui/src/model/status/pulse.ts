// SPDX-License-Identifier: MPL-2.0
// A status report in two parts: its pulse, what moves with every report while a phone runs (its clock, steps and speed,
// the second core's time, and the level its microphone hears), and the rest, which stands still while the phone is left
// alone. The store keeps them apart (`AppState.pulse` and `PhoneSession.status`), so what is drawn from the phone isn't
// drawn again four times a second. What shows one of the pulse's values asks the store for that value alone. A field
// the status gains later is the rest's, until it is named here.

import type { PhoneStatus } from "../../core/types";

export type Pulse = Pick<PhoneStatus, "guest_ms" | "steps" | "speed_pct" | "second_core_ms" | "mic_level">;

/** The status without its pulse: what the phone's view is drawn from. */
export type SteadyStatus = Omit<PhoneStatus, keyof Pulse>;

/** The pulse before a phone's first report. */
export const NO_PULSE: Pulse = { guest_ms: 0, steps: 0, speed_pct: 0, mic_level: 0 };

/** A report's pulse, and its rest. */
export function pulseApart(status: PhoneStatus): [Pulse, SteadyStatus] {
  const { guest_ms, steps, speed_pct, second_core_ms, mic_level, ...steady } = status;
  const pulse: Pulse = { guest_ms, steps, speed_pct, mic_level };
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
