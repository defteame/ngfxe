// SPDX-License-Identifier: MPL-2.0
// *Switch off and stop*'s wait (`phones.ts`'s `switchOffWaits`): in the machine's time, however slowly a loaded host
// runs it; given up when the machine stands still, and after a hang guard's page time.

import { describe, expect, it } from "vitest";

import { SWITCH_OFF_MS, SWITCH_OFF_STALL_MS, SWITCH_OFF_WALL_MS, switchOffWaits } from "./phones";

describe("Switch off and stop's wait", () => {
  it("waits for a machine far slower than real time, as long as its time moves", () => {
    // a shutdown of 5 s of the machine's time run in 86 s of the page's (a loaded host): still waited for
    expect(switchOffWaits(5_000, 250, 86_000)).toBe(true);
    expect(switchOffWaits(SWITCH_OFF_MS - 1, 0, SWITCH_OFF_WALL_MS - 1)).toBe(true);
  });

  it("gives up once the machine ran its time without switching off", () => {
    expect(switchOffWaits(SWITCH_OFF_MS, 0, 1_000)).toBe(false);
  });

  it("gives up on a machine that stands still, and after the hang guard", () => {
    expect(switchOffWaits(1_000, SWITCH_OFF_STALL_MS, 30_000)).toBe(false);
    expect(switchOffWaits(1_000, 0, SWITCH_OFF_WALL_MS)).toBe(false);
  });
});
