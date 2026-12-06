// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { VibraMotor } from "./motor";

describe("the vibra motor", () => {
  it("is off at first, and tells its listeners of each change alone", () => {
    const m = new VibraMotor();
    const told: boolean[] = [];
    const off = m.listen((on) => told.push(on));
    expect(m.on).toBe(false);
    m.set(false);
    m.set(true);
    m.set(true);
    m.set(false);
    expect(told).toEqual([true, false]);
    expect(m.on).toBe(false);
    off();
    m.set(true);
    expect(told).toEqual([true, false]);
    expect(m.on).toBe(true);
  });
});
