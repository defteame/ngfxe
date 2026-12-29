// SPDX-License-Identifier: MPL-2.0
// A status report's two parts (`./pulse.ts`): what moves with every report out of the rest, and the rest the same object
// while it says the same, whatever fields it has.

import { describe, expect, it } from "vitest";

import { NO_PULSE, pulseApart, settled, type SteadyStatus } from "./pulse";
import { emptyStatus } from "./status";

const MOVED = { guest_ms: 61_000, steps: 1_586_000_000, speed_pct: 63, second_core_ms: 42_900, mic_level: 900 };

describe("a report's pulse", () => {
  it("is apart from the rest, which has none of it; the two are the whole report", () => {
    const report = { ...emptyStatus(), ...MOVED, powered: true };
    const [pulse, steady] = pulseApart(report);
    expect(pulse).toEqual(MOVED);
    for (const k of Object.keys(MOVED)) expect(steady).not.toHaveProperty(k);
    expect({ ...steady, ...pulse }).toEqual(report);
  });

  it("before the first report is an empty status's, with no time on a second core", () => {
    expect(pulseApart(emptyStatus())[0]).toEqual(NO_PULSE);
    expect(NO_PULSE).not.toHaveProperty("second_core_ms");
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
