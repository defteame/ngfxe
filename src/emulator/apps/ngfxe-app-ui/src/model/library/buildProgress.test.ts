// SPDX-License-Identifier: MPL-2.0

import { describe, expect, it } from "vitest";

import { running, type Left } from "./buildProgress";

describe("a running build", () => {
  it("names its stage as a sentence starts, and how far it is", () => {
    expect(running("first start", 120, 1000, 5_000)).toEqual({
      stage: "First start",
      percent: 12,
      time: "0:05",
      left: null,
    });
    expect(running("reading your package", 0, 4, null)).toEqual({
      stage: "Reading your package",
      percent: 0,
      time: "",
      left: null,
    });
    expect(running("the image checked", 4, 4, 9_000).percent).toBe(100);
    expect(running("", 1, 0, 0)).toEqual({ stage: "", percent: 0, time: "0:00", left: null });
  });

  it("says what is left once enough has run, from how fast it has gone", () => {
    // 20 % in 1 min: 4 min left
    expect(running("factory settings", 200, 1000, 60_000).time).toBe("1:00 · about 4 min left");
    expect(running("switching off", 950, 1000, 300_000).time).toBe("5:00 · under a minute left");
    // too early to say
    expect(running("first start", 40, 1000, 60_000).time).toBe("1:00");
    expect(running("first start", 200, 1000, 10_000).time).toBe("0:10");
    // to the nearest minute: 61 s are one, 95 s two
    expect(running("first start", 500, 1000, 61_000).time).toBe("1:01 · about 1 min left");
    expect(running("first start", 500, 1000, 95_000).time).toBe("1:35 · about 2 min left");
  });

  it("does not go back to more for a stage that goes a little slower", () => {
    // at half of it as much is left as has run: 59 s, 61 s and 95 s left, one after the other
    const said: string[] = [];
    let last: Left | null = null;
    for (const s of [59, 61, 95, 88, 91, 119]) {
      const r = running("first start", 500, 1000, s * 1000, last);
      said.push(r.time.split(" · ")[1] ?? "");
      // reckoned again from the same, it says the same: the card draws it once more
      expect(running("first start", 500, 1000, s * 1000, r.left).left).toBe(r.left);
      last = r.left;
    }
    expect(said).toEqual([
      "under a minute left",
      "under a minute left",
      "about 2 min left",
      "about 1 min left",
      "about 1 min left",
      "about 2 min left",
    ]);
  });
});
