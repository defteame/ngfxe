// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { MAX_SCALE } from "./layout";
import {
  chosen,
  keptSize,
  keptText,
  nextScale,
  optionsSize,
  realNear,
  realStep,
  realWithin,
  sameMeasure,
  sameSize,
  shownScale,
  sizeKey,
  sizeOf,
  sizeText,
  sizeWords,
} from "./size";

describe("the phone's size", () => {
  it("shows as large as fits at the fit, a ceiling at most at the fit, a scale above it as chosen", () => {
    expect(shownScale("fit", 4, null)).toBe(4);
    // chosen at or below the fit: a ceiling
    expect(chosen(3, 4)).toEqual({ n: 3, above: false });
    expect(chosen(4, 4)).toEqual({ n: 4, above: false });
    expect(shownScale(chosen(3, 4), 4, null)).toBe(3);
    expect(shownScale(chosen(3, 4), 2, null)).toBe(2);
    expect(shownScale(chosen(3, 4), 6, null)).toBe(3);
    // chosen above it: kept, the stage scrolls
    expect(chosen(6, 4)).toEqual({ n: 6, above: true });
    expect(shownScale(chosen(6, 4), 2, null)).toBe(6);
    // kept to the scales there are
    expect(chosen(0, 4)).toEqual({ n: 1, above: false });
    expect(chosen(MAX_SCALE + 3, 4)).toEqual({ n: MAX_SCALE, above: true });
  });

  it("shows the real size at its crisp step, or as large as fits where the skin has no measured size", () => {
    const r = realStep(2.6, true);
    expect(r).toEqual({ n: 3, exact: 2.6, sure: true });
    expect(shownScale("real", 5, r)).toBe(3);
    expect(shownScale("real", 5, null)).toBe(5);
    // smaller than a step: the least scale there is
    expect(realStep(0.3, true).n).toBe(1);
    expect(realStep(40, true).n).toBe(MAX_SCALE);
  });

  it("is called real within 3 % on a measured screen, else about it", () => {
    expect(realNear(realStep(3.05, true))).toBe(true);
    expect(realNear(realStep(2.85, true))).toBe(false);
    expect(realNear(realStep(3, false))).toBe(false);
    expect(sizeWords("real", 3, realStep(3.05, true))).toBe("Real");
    expect(sizeWords("real", 3, realStep(2.6, true))).toBe("≈ Real");
    expect(sizeWords("real", 3, realStep(3, false))).toBe("≈ Real");
    expect(sizeWords("real", 4, null)).toBe("Fit");
    expect(sizeWords("fit", 4, null)).toBe("Fit");
    // a scale: the one shown (a ceiling the room took down says so)
    expect(sizeWords(chosen(5, 6), 3, null)).toBe("3×");
  });

  it("is never shown larger than as large as fits where it would stand in the stage", () => {
    const r = realStep(4.02, false);
    // larger than the fit only because a key would stand under a control: kept to the fit
    expect(realWithin(r, 3, () => true)).toEqual({ ...r, n: 3 });
    // larger than the stage: as it is (the stage scrolls)
    expect(realWithin(r, 3, () => false)).toBe(r);
    // at or below the fit: as it is
    expect(realWithin(r, 4, () => true)).toBe(r);
    expect(realWithin(null, 3, () => true)).toBeNull();
  });

  it("takes a smaller scale at once, a larger one only where it may grow", () => {
    expect(nextScale(4, 3, false)).toBe(3);
    expect(nextScale(4, 5, false)).toBe(4);
    expect(nextScale(4, 5, true)).toBe(5);
    expect(nextScale(4, 4, false)).toBe(4);
  });

  it("is kept as text per phone and orientation, and read back", () => {
    expect(sizeKey("ab12", true)).toBe("ngfxe.size.ab12.tall");
    expect(sizeKey("ab12", false)).toBe("ngfxe.size.ab12.wide");
    for (const size of ["fit", "real", { n: 3, above: false }, { n: 6, above: true }] as const) {
      expect(sizeOf(sizeText(size))).toEqual(size);
    }
    expect(sizeText({ n: 6, above: true })).toBe("6+");
    for (const bad of [null, "", "0", "9", "fits", "3++", "-1", "12"]) expect(sizeOf(bad), String(bad)).toBeNull();
  });

  it("is kept per pose where each has its own, the others' as they were", () => {
    const three = { n: 3, above: true };
    const open = keptText(null, three, "open");
    expect(open).toBe("open=3+");
    const both = keptText(open, "fit", "closed");
    expect([keptSize(both, "open"), keptSize(both, "closed")]).toEqual([three, "fit"]);
    expect(keptSize(keptText(both, "real", "open"), "open")).toBe("real");
    expect(keptSize(keptText(both, "real", "open"), "closed")).toBe("fit");
    // none kept, forgotten, or one of a phone of one size: none
    for (const text of [null, "", "fit"]) expect(keptSize(text, "open"), String(text)).toBeNull();
    expect(keptText("fit", three, "open")).toBe("open=3+");
    // a phone of one size: the text is its size's
    expect([keptText("4", three), keptSize("3+")]).toEqual(["3+", three]);
  });

  it("follows the options where none is kept, and compares", () => {
    expect(optionsSize(0, 4)).toBe("fit");
    expect(optionsSize(2, 4)).toEqual({ n: 2, above: false });
    expect(optionsSize(6, 4)).toEqual({ n: 6, above: true });
    expect(sameSize("fit", "fit")).toBe(true);
    expect(sameSize("fit", { n: 1, above: false })).toBe(false);
    expect(sameSize({ n: 2, above: false }, { n: 2, above: true })).toBe(false);
    const m = { fit: 4, real: realStep(3, true), tall: true };
    expect(sameMeasure(m, { ...m, real: realStep(3, true) })).toBe(true);
    expect(sameMeasure(m, { ...m, real: null })).toBe(false);
    expect(sameMeasure(m, { ...m, tall: false })).toBe(false);
    expect(sameMeasure(m, { ...m, pose: "open" })).toBe(false);
  });
});
