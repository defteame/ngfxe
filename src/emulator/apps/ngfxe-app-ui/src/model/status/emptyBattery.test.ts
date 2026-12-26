// SPDX-License-Identifier: MPL-2.0
// The phone asked to start whose battery is empty: said only once it was asked and stays dark, never of one that is on,
// charges, has enough in its battery or was left off.

import { describe, expect, it } from "vitest";

import type { Face, KeyFunction, PhoneStatus } from "../../core/types";
import { askAfter, batteryEmpty, plugCharger, startAsked, type StartAsk } from "./emptyBattery";
import { emptyStatus } from "./status";

/** A phone whose second key switches it on. */
const face: Pick<Face, "functions"> = { functions: [[], ["power"] as KeyFunction[], []] };
const POWER = 2 ** 1;

/** A phone's reports one after another, each the last with `next` over it. */
function phone(from?: Parameters<typeof startAsked>[0]) {
  let was: PhoneStatus = { ...emptyStatus(), battery_cell: true, battery_permille: 4 };
  let ask: StartAsk = startAsked(from);
  return {
    says(next: Partial<PhoneStatus>): boolean {
      const now = { ...was, ...next };
      ask = askAfter(face, was, now, ask);
      was = now;
      return batteryEmpty(now, ask);
    },
    ask: () => ask,
  };
}

describe("a phone asked to start with its battery empty", () => {
  it("is said once it has stayed dark, after a moment on or none", () => {
    const p = phone();
    expect(p.says({ guest_ms: 0 })).toBe(false);
    expect(p.says({ guest_ms: 50, powered: true })).toBe(false);
    expect(p.says({ guest_ms: 250, powered: false })).toBe(false);
    expect(p.says({ guest_ms: 1_400 })).toBe(false);
    expect(p.says({ guest_ms: 1_500 })).toBe(true);
    expect(p.says({ guest_ms: 600_000 })).toBe(true);
    // the charger in: what the phone shows is its own; out again, nobody has asked since
    expect(p.says({ guest_ms: 600_250, charger: true })).toBe(false);
    expect(p.says({ guest_ms: 600_500, charger: false })).toBe(false);
  });

  it("is said again after its power key was held, not while it is held", () => {
    const p = phone("kept");
    expect(p.says({ guest_ms: 2_000 })).toBe(true);
    expect(p.says({ guest_ms: 3_000, keys_down: POWER })).toBe(false);
    expect(p.says({ guest_ms: 3_100, powered: true })).toBe(false);
    expect(p.says({ guest_ms: 3_300, powered: false })).toBe(false);
    expect(p.says({ guest_ms: 4_500, keys_down: 0 })).toBe(false);
    expect(p.says({ guest_ms: 6_000 })).toBe(true);
  });

  it("is not said of one left off, until its power key is held; a tap or another key asks nothing", () => {
    const p = phone("newest_snapshot");
    expect(p.says({ guest_ms: 60_000 })).toBe(false);
    p.says({ guest_ms: 61_000, keys_down: POWER });
    p.says({ guest_ms: 61_250, keys_down: 0 });
    p.says({ guest_ms: 62_000, keys_down: 2 ** 2 });
    p.says({ guest_ms: 64_000, keys_down: 0 });
    expect(p.says({ guest_ms: 70_000 })).toBe(false);
    p.says({ guest_ms: 71_000, keys_down: POWER });
    p.says({ guest_ms: 72_500, keys_down: 0 });
    expect(p.says({ guest_ms: 74_000 })).toBe(true);
    expect(phone({ snapshot: "a.snap" }).says({ guest_ms: 60_000 })).toBe(false);
  });

  it("is not said of one that started and went off later, by itself or by its key", () => {
    const alone = phone();
    alone.says({ guest_ms: 200, powered: true });
    alone.says({ guest_ms: 10_000 });
    expect(alone.ask()).toEqual({ held: null, asked: null });
    expect(alone.says({ guest_ms: 90_000, powered: false })).toBe(false);
    const byKey = phone();
    byKey.says({ guest_ms: 200, powered: true });
    byKey.says({ guest_ms: 5_000, keys_down: POWER });
    byKey.says({ guest_ms: 7_000, keys_down: 0, powered: false });
    expect(byKey.says({ guest_ms: 20_000 })).toBe(false);
  });

  it("is not said where the battery has what a phone starts at, or never drains", () => {
    expect(phone().says({ guest_ms: 5_000, battery_permille: 29 })).toBe(true);
    expect(phone().says({ guest_ms: 5_000, battery_permille: 30 })).toBe(false);
    expect(phone().says({ guest_ms: 5_000, battery_cell: false })).toBe(false);
    expect(batteryEmpty({ ...emptyStatus(), battery_cell: true, guest_ms: 5_000 }, undefined)).toBe(false);
  });

  it("keeps the same asking where a report changes nothing", () => {
    const ask = startAsked();
    const s = emptyStatus();
    expect(askAfter(face, s, { ...s, guest_ms: 250 }, ask)).toBe(ask);
  });

  it("has its charger's plug by the phone's own socket, none without one", () => {
    const jack = (kind: string) =>
      ({ connectors: [{ id: "socket", kind, options: [{ id: "charger" }] }] }) as unknown as Pick<Face, "connectors">;
    expect(plugCharger(jack("dc-jack"))).toEqual({ cmd: "plug", connector: "socket", accessory: "charger" });
    expect(plugCharger(jack("pop-port"))).toBeNull();
  });
});
