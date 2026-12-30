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

  /** What is said to be left as a build goes: `[seconds run, thousandths done]`, one after the other. */
  function told(steps: readonly (readonly [number, number])[]): string[] {
    let last: Left | null = null;
    return steps.map(([s, done]) => {
      const r = running("first start", done, 1000, s * 1000, last);
      // reckoned again from the same, it says the same: the card draws it once more
      expect(running("first start", done, 1000, s * 1000, r.left).left).toBe(r.left);
      last = r.left;
      return r.time.split(" · ")[1] ?? "";
    });
  }

  it("says what is left once enough has run, from how fast it has gone, rather too much than too little", () => {
    // two fifths in 1 min: 1.5 min left, a tenth more, in whole minutes up
    expect(running("factory settings", 400, 1000, 60_000).time).toBe("1:00 · about 2 min left");
    // the same on a computer five times as slow
    expect(running("factory settings", 400, 1000, 300_000).time).toBe("5:00 · about 9 min left");
    expect(running("switching off", 950, 1000, 300_000).time).toBe("5:00 · under a minute left");
    expect(running("first start", 500, 1000, 54_000).time).toBe("0:54 · under a minute left");
    expect(running("first start", 500, 1000, 55_000).time).toBe("0:55 · about 2 min left");
  });

  it("says nothing of it before its pace is known", () => {
    expect(running("first start", 299, 1000, 60_000).time).toBe("1:00");
    expect(running("first start", 300, 1000, 60_000).time).toBe("1:00 · about 3 min left");
    expect(running("first start", 300, 1000, 19_999).time).toBe("0:19");
    // told by its stages: a few of very unlike lengths
    expect(running("the phone's store made", 2, 4, 60_000).time).toBe("1:00");
    expect(running("switching off", 1000, 1000, 60_000).time).toBe("1:00");
  });

  it("does not go back to more for a stage that goes a little slower", () => {
    // at half of it a tenth more is left than has run: 2.9, 3.1, 3.9, 1.8, 2.4 and 2.9 minutes
    const at = [160, 170, 215, 100, 130, 160];
    expect(told(at.map((s) => [s, 500]))).toEqual([
      "about 3 min left",
      "about 3 min left",
      "about 3 min left",
      "about 2 min left",
      "about 2 min left",
      "about 2 min left",
    ]);
  });

  it("goes back to more a minute at a time where the build has become much slower", () => {
    // it stands at half of it: 1.8 minutes left, then 3.1, 3.1 and 9.2, 9.3, 9.9 and 1.8 again
    const at = [100, 168, 170, 500, 510, 540, 100];
    expect(told(at.map((s) => [s, 500]))).toEqual([
      "about 2 min left",
      "about 3 min left",
      "about 3 min left",
      "about 4 min left",
      "about 4 min left",
      "about 5 min left",
      "about 2 min left",
    ]);
  });
});
