// SPDX-License-Identifier: MPL-2.0
// The status bar's words: the DSP, the speed in each of its states — whole, short and as wide as it ever says —, and
// the network.

import { describe, expect, it } from "vitest";

import { dspWords, networkWords, speedSaid, speedState, speedWidest, speedWords, stepsShort } from "./meterWords";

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
    expect(speedWidest(at(250, false, true), true)).toBe("Unlimited · 1000 %");
    expect(speedWidest(at(250, false, true), false)).toBe("1000 %");
    expect(speedWidest(at(42), true)).toBe("100 %");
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

describe("the machine's steps", () => {
  it("say a short figure with their noun", () => {
    expect([0, 1, 950, 1000, 1234, 78_000_000, 5_858_447_359].map(stepsShort)).toEqual([
      "0 steps",
      "1 step",
      "950 steps",
      "1.0 K steps",
      "1.2 K steps",
      "78.0 M steps",
      "5.9 B steps",
    ]);
  });
});
