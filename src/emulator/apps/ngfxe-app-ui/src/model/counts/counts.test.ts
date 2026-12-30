// SPDX-License-Identifier: MPL-2.0
// The app's opt-in counts (`./counts.ts`): in the gateway's shape, numbers only, a model the gateway does not list sent
// as `other`, nothing reported when nothing was counted.

import { describe, expect, it } from "vitest";

import contract from "@ngfxe/core/counts.json" with { type: "json" };
import { COUNTS_PATH, Tally, countsUrl, modelKey, speedBand } from "./counts";

const listed = contract.models[0] ?? "";

describe("the app's opt-in counts", () => {
  it("bands the speed as the gateway does", () => {
    expect([10, 25, 49, 50, 74, 75, 96, 97, 130].map(speedBand)).toEqual([
      "lt25",
      "25to50",
      "25to50",
      "50to75",
      "50to75",
      "75to97",
      "75to97",
      "realtime",
      "realtime",
    ]);
    // every band is a key the gateway takes
    for (const b of ["lt25", "25to50", "50to75", "75to97", "realtime"]) expect(contract.speed).toContain(b);
  });

  it("names a model by its short name where the gateway lists it, else other", () => {
    expect(modelKey(`Nokia ${listed} (XX-1)`)).toBe(listed);
    expect(modelKey(`Nokia ${listed.toUpperCase()}`)).toBe(listed);
    // a word after the number is no part of it
    expect(modelKey(`Nokia ${listed} Communicator (XX-1)`)).toBe(listed);
    expect(modelKey("Nokia 0000 (XX-0)")).toBe("other");
    expect(modelKey("")).toBe("other");
  });

  it("adds up what happened and reports it once, then starts again", () => {
    const t = new Tally(0);
    expect(t.take(1_000)).toBeNull();
    t.second(100);
    t.second(100);
    t.second(40);
    t.second(0);
    t.failed("load_error");
    t.started(`Nokia ${listed} (XX-1)`, "lle");
    t.started("Nokia 0000 (XX-0)", "hle");
    const r = t.take(301_000);
    expect(r).toEqual({
      wire: contract.wire,
      period_s: 300,
      speed: { realtime: 2, "25to50": 1 },
      failures: { load_error: 1 },
      phones: { [listed]: 1, other: 1 },
      dsp: { lle: 1, hle: 1 },
    });
    // within the gateway's bound, and nothing that is not a number or a key
    expect(JSON.stringify(r).length).toBeLessThan(contract.octets_max);
    expect(t.empty()).toBe(true);
    expect(t.take(302_000)).toBeNull();
  });

  it("goes to the gateway the page's environment names, and nowhere without one", () => {
    expect(countsUrl("https://gw.example.test/api/internet/v1")).toBe(`https://gw.example.test${COUNTS_PATH}`);
    expect(countsUrl(null)).toBeNull();
    expect(countsUrl("https://elsewhere.test/x")).toBeNull();
  });
});
