// SPDX-License-Identifier: MPL-2.0
// A status report's two parts (`./pulse.ts`): what moves with every report out of the rest, and the rest the same object
// while it says the same, whatever fields it has.

import { describe, expect, it } from "vitest";

import { NO_PULSE, paceAfter, pulseApart, settled, type SteadyStatus } from "./pulse";
import { emptyStatus } from "./status";

const MOVED = { guest_ms: 61_000, steps: 1_586_000_000, speed_pct: 63, second_core_ms: 42_900, mic_level: 900 };

describe("a report's pulse", () => {
  it("is apart from the rest, which has none of it; the two are the whole report", () => {
    const report = { ...emptyStatus(), ...MOVED, powered: true };
    const [pulse, steady] = pulseApart(report);
    const { pace, ...moved } = pulse;
    expect(moved).toEqual(MOVED);
    expect(pace.pct).toBe(63);
    for (const k of Object.keys(MOVED)) expect(steady).not.toHaveProperty(k);
    expect({ ...steady, ...moved }).toEqual(report);
  });

  it("before the first report is an empty status's, with no time on a second core", () => {
    expect(pulseApart(emptyStatus())[0]).toEqual(NO_PULSE);
    expect(NO_PULSE).not.toHaveProperty("second_core_ms");
  });
});

describe("the speed over the last seconds", () => {
  /** The pace after reports of these figures, a quarter of a second apart, each figure told for a second. */
  const after = (seconds: readonly number[], { was = NO_PULSE.pace, from = 1000, fast = false } = {}) => {
    let [pace, now] = [was, from];
    for (const speed_pct of seconds)
      for (let i = 0; i < 4; i++) pace = paceAfter(pace, { speed_pct, paused: false, fast }, (now += 250));
    return pace;
  };

  it("weighs a second in which the phone made up for a moment against the one that lost it", () => {
    expect(after([80, 120, 80, 120]).pct).toBe(100);
    expect(after([100, 100, 100, 60]).pct).toBe(90);
    // a slow phone with a fast second is a slow phone
    expect(after([60, 60, 111, 60]).pct).toBe(73);
  });

  it("is what the last four seconds were, from the first figure on", () => {
    expect(after([0, 0]).pct).toBe(0);
    expect(after([0, 42]).pct).toBe(42);
    expect(after([10, 10, 10, 90, 90, 90, 90]).pct).toBe(90);
  });

  it("takes a figure told again at once for one", () => {
    let pace = after([50]);
    for (let i = 0; i < 40; i++) pace = paceAfter(pace, { speed_pct: 100, paused: false, fast: false }, 2001 + i);
    expect(pace.pct).toBe(50);
  });

  it("begins anew after a pause and with the speed's choice, once a report is about the time since", () => {
    const paused = paceAfter(after([100]), { speed_pct: 100, paused: true, fast: false }, 5000);
    expect(paused.pct).toBe(0);
    // the first figure after a pause is over the pause too
    const soon = after([4], { was: paused, from: 5000 });
    expect(soon.pct).toBe(0);
    expect(after([4, 100, 100], { was: paused, from: 5000 }).pct).toBe(100);
    const fast = after([100, 100, 300], { was: after([100]), from: 2000, fast: true });
    expect(fast.pct).toBeGreaterThan(200);
  });
});

describe("a report's rest", () => {
  const rest = (now: object = {}): SteadyStatus => pulseApart({ ...emptyStatus(), ...now })[1];

  it("is the object it was while it says the same, its lists and objects too", () => {
    const was = rest({ keys_down: [3], attached: [null, "charger"] });
    expect(settled(was, rest({ ...MOVED, keys_down: [3], attached: [null, "charger"] }))).toBe(was);
  });

  it("is the new one for any change: a field, a list, a link's, one that comes or goes", () => {
    const was = rest({ keys_down: [3], pose: 0 });
    const links = emptyStatus().links;
    for (const now of [
      rest({ keys_down: [3], pose: 0, display_light: 40 }),
      rest({ keys_down: [3, 4], pose: 0 }),
      rest({ keys_down: [], pose: 0 }),
      rest({ keys_down: [3], pose: 0, links: { ...links, ir: { ...links.ir, web_requests: 1 } } }),
      rest({ keys_down: [3] }),
      rest({ keys_down: [3], pose: 0, telephone: true }),
    ])
      expect(settled(was, now)).toBe(now);
    expect(settled(undefined, was)).toBe(was);
  });

  it("changes with a field nobody has named here yet", () => {
    const was = rest({ a_later_field: { level: 1 } });
    const now = rest({ a_later_field: { level: 2 } });
    expect(settled(was, rest({ a_later_field: { level: 1 } }))).toBe(was);
    expect(settled(was, now)).toBe(now);
  });
});
