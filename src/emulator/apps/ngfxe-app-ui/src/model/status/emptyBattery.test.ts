// SPDX-License-Identifier: MPL-2.0
// The phone that stays dark with its battery empty: said once it was asked to start and stays dark, never of one that
// is on, has enough in its battery or was left off; its charger in, that it charges, until its first picture. And when
// a phone that is off is on its way up.

import { describe, expect, it } from "vitest";

import type { Face, KeyFunction, PhoneStatus } from "../../core/types";
import {
  askAfter,
  ASK_MS,
  batteryNote,
  chargedEnough,
  plugCharger,
  startAsked,
  wakes,
  WAKES_MS,
  type BatteryNote,
  type StartAsk,
} from "./emptyBattery";
import { emptyStatus } from "./status";

/** A phone whose second key switches it on. */
const face: Pick<Face, "functions"> = { functions: [[], ["power"] as KeyFunction[], []] };
const POWER = [1];

/** A phone's reports one after another, each the last with `next` over it. */
function phone(from?: Parameters<typeof startAsked>[0]) {
  let was: PhoneStatus = { ...emptyStatus(), battery_cell: true, battery_permille: 4 };
  let ask: StartAsk = startAsked(from);
  return {
    says(next: Partial<PhoneStatus>): BatteryNote {
      const now = { ...was, ...next };
      ask = askAfter(face, was, now, ask);
      was = now;
      return batteryNote(now, now.guest_ms, ask);
    },
    ask: () => ask,
    now: () => was,
  };
}

describe("a phone asked to start with its battery empty", () => {
  it("is said once it has stayed dark, after a moment on or none", () => {
    const p = phone();
    expect(p.says({ guest_ms: 0 })).toBeNull();
    expect(p.says({ guest_ms: 50, powered: true })).toBeNull();
    expect(p.says({ guest_ms: 250, powered: false })).toBeNull();
    expect(p.says({ guest_ms: 1_400 })).toBeNull();
    expect(p.says({ guest_ms: 1_500 })).toBe("empty");
    expect(p.says({ guest_ms: 600_000 })).toBe("empty");
  });

  it("is said again after its power key was held, not while it is held", () => {
    const p = phone("kept");
    expect(p.says({ guest_ms: 2_000 })).toBe("empty");
    expect(p.says({ guest_ms: 3_000, keys_down: POWER })).toBeNull();
    expect(p.says({ guest_ms: 3_100, powered: true })).toBeNull();
    expect(p.says({ guest_ms: 3_300, powered: false })).toBeNull();
    expect(p.says({ guest_ms: 4_500, keys_down: [] })).toBeNull();
    expect(p.says({ guest_ms: 6_000 })).toBe("empty");
  });

  it("is not said of one left off, until its power key is held; a tap or another key asks nothing", () => {
    const p = phone("newest_snapshot");
    expect(p.says({ guest_ms: 60_000 })).toBeNull();
    p.says({ guest_ms: 61_000, keys_down: POWER });
    p.says({ guest_ms: 61_250, keys_down: [] });
    p.says({ guest_ms: 62_000, keys_down: [2] });
    p.says({ guest_ms: 64_000, keys_down: [] });
    expect(p.says({ guest_ms: 70_000 })).toBeNull();
    p.says({ guest_ms: 71_000, keys_down: POWER });
    p.says({ guest_ms: 72_500, keys_down: [] });
    expect(p.says({ guest_ms: 74_000 })).toBe("empty");
    expect(phone({ snapshot: "a.snap" }).says({ guest_ms: 60_000 })).toBeNull();
  });

  it("is not said of one that started and went off later, by itself or by its key", () => {
    const alone = phone();
    alone.says({ guest_ms: 200, powered: true });
    alone.says({ guest_ms: 2_000, drawn: true });
    alone.says({ guest_ms: 10_000 });
    expect(alone.ask()).toEqual({ held: null, asked: null, charges: false });
    expect(alone.says({ guest_ms: 90_000, powered: false, drawn: false })).toBeNull();
    const byKey = phone();
    byKey.says({ guest_ms: 200, powered: true, drawn: true });
    byKey.says({ guest_ms: 5_000, keys_down: POWER });
    byKey.says({ guest_ms: 7_000, keys_down: [], powered: false, drawn: false });
    expect(byKey.says({ guest_ms: 20_000 })).toBeNull();
  });

  it("is not said where the battery has what a phone starts at, or never drains", () => {
    expect(phone().says({ guest_ms: 5_000, battery_permille: 29 })).toBe("empty");
    expect(phone().says({ guest_ms: 5_000, battery_permille: 30 })).toBeNull();
    expect(phone().says({ guest_ms: 5_000, battery_cell: false })).toBeNull();
    const unasked = { ...emptyStatus(), battery_cell: true, battery_permille: 4, guest_ms: 5_000 };
    expect(batteryNote(unasked, unasked.guest_ms, undefined)).toBeNull();
  });

  it("keeps the same asking where a report changes nothing", () => {
    const ask = startAsked();
    const s = emptyStatus();
    expect(askAfter(face, s, { ...s, guest_ms: 250 }, ask)).toBe(ask);
  });
});

describe("a phone with its battery empty and its charger in", () => {
  it("is said to charge until its first picture, however long that takes, on or off meanwhile", () => {
    const p = phone();
    expect(p.says({ guest_ms: 5_000 })).toBe("empty");
    expect(p.says({ guest_ms: 5_250, charger: true })).toBe("charging");
    expect(p.says({ guest_ms: 5_500, powered: true })).toBe("charging");
    expect(p.says({ guest_ms: 6_000, powered: false })).toBe("charging");
    expect(p.says({ guest_ms: 6_250, powered: true })).toBe("charging");
    expect(p.says({ guest_ms: 3_600_000, battery_permille: 9 })).toBe("charging");
    expect(p.says({ guest_ms: 3_600_250, drawn: true })).toBeNull();
    // pulled out after it: the phone has shown that it charges, and that it goes off
    expect(p.says({ guest_ms: 3_700_000, charger: false })).toBeNull();
    expect(p.says({ guest_ms: 3_700_250, powered: false, drawn: false })).toBeNull();
    expect(p.says({ guest_ms: 3_800_000 })).toBeNull();
  });

  it("is said to be empty again where the charger is pulled out before that picture", () => {
    const p = phone();
    p.says({ guest_ms: 5_000 });
    p.says({ guest_ms: 5_250, charger: true, powered: true });
    expect(p.says({ guest_ms: 20_000 })).toBe("charging");
    expect(p.says({ guest_ms: 20_250, charger: false, powered: false })).toBe("empty");
    // and in again
    expect(p.says({ guest_ms: 30_000, charger: true })).toBe("charging");
  });

  it("is said to charge all the same after its power key was pressed on the dark screen", () => {
    const p = phone();
    p.says({ guest_ms: 5_000 });
    p.says({ guest_ms: 5_250, charger: true, powered: true });
    expect(p.says({ guest_ms: 8_000, keys_down: POWER })).toBe("charging");
    expect(p.says({ guest_ms: 10_000, keys_down: [] })).toBe("charging");
    expect(p.says({ guest_ms: 12_000, charger: false, powered: false })).toBe("empty");
  });

  it("is said to charge as a session goes on from a snapshot, or starts, with the charger in", () => {
    for (const from of ["newest_snapshot", "kept", undefined] as const) {
      const p = phone(from);
      expect(p.says({ guest_ms: 0, charger: true, powered: true })).toBeNull();
      expect(p.says({ guest_ms: 9_000 })).toBe("charging");
      expect(p.says({ guest_ms: 12_000, charger: false, powered: false }) ?? p.says({ guest_ms: 14_000 })).toBe(
        "empty",
      );
    }
    // one that has its picture says it itself
    const shown = phone("newest_snapshot");
    expect(shown.says({ guest_ms: 9_000, charger: true, powered: true, drawn: true })).toBeNull();
  });

  it("is not said to charge where the battery has what a phone starts at, or never drains", () => {
    const charging = { guest_ms: 5_000, charger: true, powered: true };
    expect(phone().says({ ...charging, battery_permille: 30 })).toBeNull();
    expect(phone().says({ ...charging, battery_cell: false })).toBeNull();
  });

  it("only charges from the charger's coming in until a key is pressed or the charger is out", () => {
    const p = phone();
    p.says({ guest_ms: 5_000 });
    p.says({ guest_ms: 5_250, charger: true, powered: true });
    expect(p.ask().charges).toBe(true);
    p.says({ guest_ms: 9_000_000, drawn: true, battery_permille: 700 });
    expect(p.ask().charges).toBe(true);
    p.says({ guest_ms: 9_000_250, keys_down: POWER });
    p.says({ guest_ms: 9_002_000, keys_down: [] });
    expect(p.ask().charges).toBe(false);
    const out = phone();
    out.says({ guest_ms: 5_000 });
    out.says({ guest_ms: 5_250, charger: true, powered: true });
    out.says({ guest_ms: 6_000, charger: false, powered: false });
    expect(out.ask().charges).toBe(false);
  });

  it("isn't known to only charge where it was on, had enough to start, or began its session with the charger in", () => {
    const on = phone();
    on.says({ guest_ms: 5_000, powered: true, drawn: true });
    on.says({ guest_ms: 5_250, charger: true });
    expect(on.ask().charges).toBe(false);
    const enough = phone();
    enough.says({ guest_ms: 5_000, battery_permille: 400 });
    enough.says({ guest_ms: 5_250, charger: true, powered: true });
    expect(enough.ask().charges).toBe(false);
    const began = phone("kept");
    began.says({ guest_ms: 100, charger: true, powered: true });
    began.says({ guest_ms: 9_000, drawn: true });
    expect(began.ask().charges).toBe(false);
  });

  it("only charges too where a session begins with the charger in and it stays dark", () => {
    const p = phone("kept");
    p.says({ guest_ms: 100, charger: true, powered: true });
    expect(p.ask().charges).toBe(false);
    expect(p.says({ guest_ms: 1_500 })).toBe("charging");
    expect(p.ask().charges).toBe(true);
  });

  it("can be switched on once it shows its battery with enough in it, until a key is pressed", () => {
    const p = phone();
    const can = (next: Partial<PhoneStatus>) => {
      p.says(next);
      return chargedEnough(p.now(), p.ask());
    };
    expect(can({ guest_ms: 5_000 })).toBe(false);
    expect(can({ guest_ms: 5_250, charger: true, powered: true })).toBe(false);
    expect(can({ guest_ms: 40_000, drawn: true, battery_permille: 29 })).toBe(false);
    expect(can({ guest_ms: 90_000, battery_permille: 30 })).toBe(true);
    expect(can({ guest_ms: 91_000, keys_down: POWER })).toBe(false);
    expect(can({ guest_ms: 93_000, keys_down: [] })).toBe(false);
  });

  it("has its charger's plug by the phone's own socket, none without one", () => {
    const jack = (kind: string) =>
      ({ connectors: [{ id: "socket", kind, options: [{ id: "charger" }] }] }) as unknown as Pick<Face, "connectors">;
    expect(plugCharger(jack("dc-jack"))).toEqual({ cmd: "plug", connector: "socket", accessory: "charger" });
    expect(plugCharger(jack("pop-port"))).toBeNull();
  });
});

describe("a phone that is off", () => {
  const ask = (next: Partial<StartAsk>): StartAsk => ({ held: null, asked: null, charges: false, ...next });
  it("is on its way up once its power key was held long enough, for as long as a start may take", () => {
    expect(wakes(undefined, null, 60_000)).toBe(false);
    expect(wakes(ask({}), null, 60_000)).toBe(false);
    // a key only just down is a tap yet
    expect(wakes(ask({ held: 60_000 }), null, 60_000)).toBe(false);
    expect(wakes(ask({ held: 60_000 }), null, 60_000 + ASK_MS)).toBe(true);
    expect(wakes(ask({ asked: 60_000 }), null, 60_000 + WAKES_MS - 1)).toBe(true);
    expect(wakes(ask({ asked: 60_000 }), null, 60_000 + WAKES_MS)).toBe(false);
    // switched off in the first seconds after its session's start
    expect(wakes(startAsked(), null, 2_000)).toBe(false);
  });

  it("is so from the press of the page's button on, in this run of it alone", () => {
    expect(wakes(ask({}), 60_000, 60_000)).toBe(true);
    expect(wakes(ask({}), 60_000, 60_000 + WAKES_MS)).toBe(false);
    // its time began anew
    expect(wakes(ask({}), 60_000, 3_000)).toBe(false);
  });
});
