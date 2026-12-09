// SPDX-License-Identifier: MPL-2.0

import { describe, expect, it } from "vitest";

import { running } from "./buildProgress";

describe("a running build", () => {
  it("names its stage as a sentence starts, and how far it is", () => {
    expect(running("first start", 120, 1000, 5_000)).toEqual({ stage: "First start", percent: 12, time: "0:05" });
    expect(running("reading your package", 0, 4, null)).toEqual({
      stage: "Reading your package",
      percent: 0,
      time: "",
    });
    expect(running("the image checked", 4, 4, 9_000).percent).toBe(100);
    expect(running("", 1, 0, 0)).toEqual({ stage: "", percent: 0, time: "0:00" });
  });

  it("says what is left once enough has run, from how fast it has gone", () => {
    // 20 % in 1 min: 4 min left
    expect(running("factory settings", 200, 1000, 60_000).time).toBe("1:00 · about 4 min left");
    expect(running("switching off", 950, 1000, 300_000).time).toBe("5:00 · under a minute left");
    // too early to say
    expect(running("first start", 40, 1000, 60_000).time).toBe("1:00");
    expect(running("first start", 200, 1000, 10_000).time).toBe("0:10");
  });
});
