// SPDX-License-Identifier: MPL-2.0
// The boards' lights and displays in a sentence: the ids they use named, any other said as its words.

import { describe, expect, it } from "vitest";

import { displayWords, lightWords } from "./faceWords";

describe("a phone's lights and displays in a sentence", () => {
  it("names the lights and groups the boards use, a grip group by its corner", () => {
    expect(["keypad", "display", "torch", "fun-shell", "grip.upper-left", "grip.lower-right"].map(lightWords)).toEqual([
      "keypad light",
      "screen light",
      "torch",
      "Fun Shell's lights",
      "upper-left grip light",
      "lower-right grip light",
    ]);
  });

  it("names the displays the boards use", () => {
    expect(["main", "cover"].map(displayWords)).toEqual(["main screen", "outer screen"]);
  });

  it("says an id it does not name as its words", () => {
    expect(lightWords("ring.top-left")).toBe("ring top left light");
    expect(displayWords("sub-lcd")).toBe("sub lcd screen");
  });
});
