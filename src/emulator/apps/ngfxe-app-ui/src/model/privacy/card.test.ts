// SPDX-License-Identifier: MPL-2.0
// Where the phone view's privacy card stands: beside the phone where the stage leaves room at its left (at most 22 rem
// wide), else above the stage; it moves beside only with a margin more, counting its own height given back to the
// stage, so a refit never sends it back and forth.

import { describe, expect, it } from "vitest";

import { CARD, cardPlace } from "./card";

/** A stage `w` wide whose phone leaves `free` px at its left, `grow` px more for each px of height given back. */
const stage =
  (free: number, grow = 0) =>
  (extra: number) =>
    free - grow * extra;

describe("the phone view's privacy card", () => {
  it("stands beside the phone on a computer's window, as wide as the room there lets it, 22 rem at most", () => {
    // 1440 × 900, the menu a rail: the phone ~330 px wide in a 1392-px stage
    expect(cardPlace(stage(530), null, 0)).toEqual({ place: "beside", width: CARD.most });
    // a phone on its side (844 × 390): ~340 px beside it
    expect(cardPlace(stage(340), null, 0)).toEqual({ place: "beside", width: 340 - CARD.inset - CARD.gap });
  });

  it("stands above the stage where the phone fills its width (a phone's window, a narrow one)", () => {
    // 390 × 844: the phone as wide as the stage
    expect(cardPlace(stage(4), null, 0)).toEqual({ place: "above", width: 0 });
    // 1024 × 768 with the menu expanded: 186 px beside the phone
    expect(cardPlace(stage(186), null, 0).place).toBe("above");
  });

  it("keeps its place as the phone is fitted again, and goes beside only with a margin more", () => {
    const least = CARD.least + CARD.inset + CARD.gap;
    // beside at the least: stays beside
    expect(cardPlace(stage(least), "beside", 0).place).toBe("beside");
    // above, the stage given its height back would leave the least: not enough to go beside
    expect(cardPlace(stage(least + 40, 0.5), "above", 80).place).toBe("above");
    // … the least and the margin: beside
    expect(cardPlace(stage(least + CARD.margin + 40, 0.5), "above", 80).place).toBe("beside");
  });
});
