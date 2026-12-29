// SPDX-License-Identifier: MPL-2.0
// The running phone's state word: Off while it is switched off for a change of its memory card, not Starting;
// Switching off from *Switch on or off*'s press on a phone that is on until it is off, then Off; never Off before it
// was on (a start), but of a phone that stays dark with its battery empty, its charger in or not.
import { describe, expect, it } from "vitest";

import { startAsked } from "../../../model/status/emptyBattery";
import type { PhoneSession } from "../../../store/store";
import { phoneState, STATE_TONE } from "./phoneState";

const status = { paused: false } as PhoneSession["status"];

describe("the phone's state in one word", () => {
  it("is Starting while it opens, Off while it is off for its card, Paused, Running, or Stopped", () => {
    expect(phoneState({ state: "opening", status }, 0)).toBe("Starting");
    expect(phoneState({ state: "opening", status, off: true }, 0)).toBe("Off");
    // the session before closing while it is off for its card: Off all the same
    expect(phoneState({ state: "closed", status, off: true }, 0)).toBe("Off");
    expect(STATE_TONE.Off).toBe("quiet");
    expect(phoneState({ state: "running", status: { ...status, paused: true } }, 0)).toBe("Paused");
    expect(phoneState({ state: "running", status }, 0)).toBe("Running");
  });
});

const statusOf = (powered: boolean, paused = false) => ({ powered, paused }) as unknown as PhoneSession["status"];

describe("the phone's state", () => {
  it("says Switching off… from the press until the phone is off, then Off; Running otherwise", () => {
    expect(phoneState({ state: "running", status: statusOf(true), poweringOff: 2_000 }, 0)).toBe("Switching off…");
    expect(STATE_TONE["Switching off…"]).toBe("warn");
    expect(phoneState({ state: "running", status: statusOf(false), poweringOff: null, wasOn: true }, 0)).toBe("Off");
    expect(STATE_TONE.Off).toBe("quiet");
    // not yet on: still starting, never Off
    expect(phoneState({ state: "running", status: statusOf(false) }, 0)).toBe("Running");
    expect(phoneState({ state: "running", status: statusOf(true), poweringOff: null }, 0)).toBe("Running");
    expect(phoneState({ state: "running", status: statusOf(true, true) }, 0)).toBe("Paused");
  });

  it("says Off of a phone that stays dark with its battery empty, once it had its time to start", () => {
    const at = (guest_ms: number, next: Partial<PhoneSession["status"]> = {}) => {
      const dark = { drawn: false, charger: false, battery_cell: true, battery_permille: 4 };
      const status = { ...statusOf(false), ...dark, ...next };
      return phoneState({ state: "running", status, startAsk: startAsked(), wasOn: next.powered === true }, guest_ms);
    };
    expect(at(500)).toBe("Running");
    expect(at(2_000)).toBe("Off");
    // its charger in, which runs it: Off until its first picture
    expect(at(9_000, { charger: true, powered: true })).toBe("Off");
    expect(at(9_000, { charger: true, powered: true, drawn: true })).toBe("Running");
  });
});
