// SPDX-License-Identifier: MPL-2.0
// The empty glass on a card: its unlit colour for a monochrome display and none for a colour one, and the box it is
// painted in, past the cells on every side.

import { describe, expect, it } from "vitest";

import { barFace, GLASS, monoFace } from "../../test/skins";
import { cssOf, groundBox, groundUnlit } from "./glass";

describe("the empty glass on a card", () => {
  it("is the glass's unlit ground, and none for a colour display", () => {
    expect(groundUnlit(monoFace())).toBe(cssOf(GLASS.ground));
    expect(cssOf([1, 20, 255])).toBe("rgb(1 20 255 / 1)");
    expect(groundUnlit(barFace())).toBeNull();
  });

  it("goes on a tenth of the cells' longer side past them all round", () => {
    expect(groundBox([113, 253, 280, 210])).toEqual([85, 225, 336, 266]);
    expect(groundBox([10, 10, 50, 100])).toEqual([0, 0, 70, 120]);
  });
});
