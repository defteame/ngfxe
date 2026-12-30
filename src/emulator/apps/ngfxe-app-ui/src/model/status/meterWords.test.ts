// SPDX-License-Identifier: MPL-2.0
// The status bar's words: the DSP, the speed in each of its states — whole, short and as wide as it ever says —, and
// the network.

import { describe, expect, it } from "vitest";

import { dspWords, networkWords, pctSaid, speedSaid, speedState, speedWords } from "./meterWords";

const at = (speed_pct: number, paused = false, fast = false) => ({ speed_pct, paused, fast });

describe("the status bar's words", () => {
  it("name the DSP that runs", () => {
    expect(dspWords("lle")).toBe("LLE");
    expect(dspWords("hle")).toBe("HLE");
  });

  it("say the speed's state, whole and short, and keep room for its widest", () => {
    expect(speedState(at(100))).toBe("real");
    expect(speedState(at(80))).toBe("slow");
    expect(speedState(at(0))).toBe("real");
    expect(speedState(at(250, false, true))).toBe("fast");
    expect(speedState(at(100, true))).toBe("paused");
    expect(speedWords(at(100))).toBe("100 %");
    expect(speedWords(at(0))).toBe("Realtime");
    expect(speedWords(at(250, false, true))).toBe("Unlimited · 250 %");
    expect(speedSaid(at(250, false, true), true)).toBe("Unlimited · 250 %");
    expect(speedSaid(at(250, false, true), false)).toBe("250 %");
    expect(speedSaid(at(100, true), false)).toBe("Paused");
    // before the first figure the sign alone, but for the choice of no limit where there is room
    expect([speedSaid(at(0), true), speedSaid(at(0), false), speedSaid(at(0, false, true), false)]).toEqual([
      "",
      "",
      "",
    ]);
    expect(speedSaid(at(0, false, true), true)).toBe("Unlimited");
  });

  it("say no more than 100 % at real time, where the phone only makes up for what it lost", () => {
    for (const pct of [9, 99, 100]) expect(pctSaid(at(pct))).toBe(pct);
    for (const pct of [101, 111]) {
      expect(speedWords(at(pct))).toBe("100 %");
      expect(speedSaid(at(pct), false)).toBe("100 %");
      expect(pctSaid(at(pct, false, true))).toBe(pct);
    }
    // a fast start runs ahead: its figure, of three digits at most
    expect([240, 1500].map((pct) => speedWords(at(pct)))).toEqual(["240 %", "999 %"]);
  });

  it("say the network: the cell's name, registered, searching, none, the phone off or dark", () => {
    const on = { powered: true, drawn: true };
    expect(networkWords({ net: "registered", net_name: "ngfxe", ...on })).toBe("ngfxe");
    expect(networkWords({ net: "registered", net_name: "", ...on })).toBe("Registered");
    expect(networkWords({ net: "searching", net_name: "", ...on })).toBe("Searching…");
    expect(networkWords({ net: "searching", net_name: "", ...on, powered: false })).toBe("—");
    // its charger powers it, and it shows nothing yet
    expect(networkWords({ net: "searching", net_name: "", ...on, drawn: false })).toBe("—");
    expect(networkWords({ net: "off", net_name: "", ...on })).toBe("No network");
    // its telephone switched off, the rest of it on: it does not search, whatever the machine's network last was
    for (const net of ["searching", "registered", "off"] as const) {
      expect(networkWords({ net, net_name: "ngfxe", ...on, telephone: false })).toBe("Telephone off");
    }
    expect(networkWords({ net: "searching", net_name: "", ...on, drawn: false, telephone: false })).toBe("—");
    expect(networkWords({ net: "registered", net_name: "ngfxe", ...on, telephone: true })).toBe("ngfxe");
  });
});
